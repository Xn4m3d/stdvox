#![windows_subsystem = "windows"]
//! stdvox: local dictation into the active field, or into the right Claude Code session.

mod config;
mod core;
mod delivery;
mod desktop;
mod engine;
mod focus;
mod lang;
mod listen;
mod microphones;
mod models;
mod options;
mod placement;
mod prompt;
mod routing;
mod sessions;
mod sound;
mod text;
mod updates;
mod win;

use crate::config::Material;
use crate::core::{Core, Event, Key, Phase, Shell, View};
use crate::options::{Look, Settings, Shortcuts};
use placement::{Rect, Side, layout, place};
use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};
use win::Foreground;

/// One transparent window; the page draws the theme in it. Room for the rail, the bubble and their shadow.
const WINDOW: (f64, f64) = (740.0, 560.0);
const BUBBLE: f64 = 384.0;
const SETTLES: Duration = Duration::from_millis(700);

type Place = Option<(Rect, Side)>;
/// Where the mouse opens the rail or, once open, keeps it open.
type Zone = Arc<Mutex<Option<Sensitive>>>;

#[derive(Clone, Copy)]
struct Sensitive {
    screen: Rect,
    rail: Rect,
    open: bool,
    window: Rect,
    side: Side,
    scale: f64,
    /// Between the list and the texts.
    gap: f64,
}

impl Sensitive {
    /// Never beyond its own screen: a game on the other side of the edge keeps its whole surface.
    fn holds(&self, cursor: (i32, i32), around: i32, texts: u32) -> bool {
        self.screen.contains(cursor, 0) && (self.rail.contains(cursor, around) || self.texts(texts).is_some_and(|t| t.contains(cursor, around)))
    }

    /// Where the last texts are, next to the open rail. Must match `bubbleBox` in `App.vue`.
    fn texts(&self, height: u32) -> Option<Rect> {
        let px = |size: f64| (size * self.scale).round() as i32;
        let (w, h) = (px(BUBBLE), px(f64::from(height)));
        let x = match self.side {
            Side::Left => self.rail.x + self.rail.w + px(self.gap),
            Side::Right => self.rail.x - px(self.gap) - w,
        };
        let y = self.rail.y.min(self.window.y + self.window.h - h - px(24.0));
        (self.open && height > 0).then_some(Rect { x, y, w, h })
    }
}

/// Height of the last texts as the page has drawn them, 0 when they are not shown.
#[derive(Default)]
struct Texts(AtomicU32);

const OPENS_AFTER: Duration = Duration::from_millis(150);
const CLOSES_AFTER: Duration = Duration::from_millis(400);

/// The edge lies between two screens: the mouse only counts once it rests there, not when it crosses.
fn watch_mouse(window: WebviewWindow, zone: Zone, events: Sender<Event>) {
    std::thread::spawn(move || {
        let mut since: Option<Instant> = None;
        let mut catches = false;
        loop {
            std::thread::sleep(Duration::from_millis(40));
            let zone = zone.lock().ok().and_then(|z| *z);
            let cursor = win::free_cursor();
            let texts = window.state::<Texts>().0.load(Ordering::Relaxed);
            // Only the open list takes the clicks: the rest of the window is empty and must let them through.
            if cursor.is_some() || zone.is_none() {
                let wanted = zone.zip(cursor).is_some_and(|(z, at)| z.open && z.holds(at, 0, texts));
                if wanted != catches && window.set_ignore_cursor_events(!wanted).is_ok() {
                    catches = wanted;
                }
            }
            let Some(zone) = zone else {
                since = None;
                continue;
            };
            let Some(cursor) = cursor else { continue };
            if zone.holds(cursor, if zone.open { 14 } else { 6 }, texts) == zone.open {
                since = None;
            } else if since.get_or_insert_with(Instant::now).elapsed() >= if zone.open { CLOSES_AFTER } else { OPENS_AFTER } {
                since = None;
                if events.send(Event::Hover(!zone.open)).is_err() {
                    return;
                }
            }
        }
    });
}

#[tauri::command]
fn show_session(sid: String, settings: State<Settings>) {
    if let Ok(events) = settings.events.lock() {
        let _ = events.send(Event::Show(sid));
    }
}

#[tauri::command]
fn copy_text(index: usize, settings: State<Settings>) {
    if let Ok(events) = settings.events.lock() {
        let _ = events.send(Event::Copy(index));
    }
}

/// Only the page knows how tall its texts are; the window takes the clicks there.
#[tauri::command]
fn texts_height(height: u32, texts: State<Texts>) {
    texts.0.store(height.min(WINDOW.1 as u32), Ordering::Relaxed);
}

/// Room above the rows, and gap between the list and the texts. Must match `THEMES` in `App.vue`.
fn spacing(material: Material) -> (f64, f64) {
    match material {
        Material::Wave => (8.0, 8.0),
        Material::Pixel => (12.0, 30.0),
        Material::Soap | Material::Glass => (6.0, 12.0),
    }
}

/// Must match `App.vue`. At rest the rail is a thin line against the edge; the mouse or the voice opens it.
fn rail_size(view: &View, material: Material) -> (f64, f64) {
    if view.open {
        (282.0, 2.0 * spacing(material).0 + view.rows.len().max(1) as f64 * 54.0)
    } else {
        (4.0, 96.0)
    }
}

/// The view, plus where it is drawn.
#[derive(Clone, PartialEq, Serialize)]
struct Screen {
    #[serde(flatten)]
    view: View,
    side: &'static str,
    material: Material,
}

/// How loud the user speaks. Only a number leaves the microphone code.
#[tauri::command]
fn voice() -> f32 {
    listen::level()
}

#[derive(Default)]
struct Latest(Mutex<Option<Screen>>);

/// A page that has just loaded asks for what it missed.
#[tauri::command]
fn latest(state: State<Latest>) -> Option<Screen> {
    state.0.lock().ok()?.clone()
}

/// Where the window is, while a picture can be taken without the window in it.
#[derive(Default)]
struct Behind(Mutex<Option<Rect>>);

/// What the glass lets through. The picture stays in this process and its page.
#[tauri::command(async)]
fn behind(state: State<Behind>) -> Result<tauri::ipc::Response, ()> {
    // Held during the capture: the window never becomes visible to it halfway.
    let area = state.0.lock().map_err(drop)?;
    win::behind(area.ok_or(())?).map(tauri::ipc::Response::new).ok_or(())
}

fn overlay(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("index.html".into()))
        .title("stdvox")
        .inner_size(WINDOW.0, WINDOW.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .additional_browser_args(options::BROWSER)
        .on_navigation(options::stays)
        .build()?;
    window.set_ignore_cursor_events(true)?;
    Ok(window)
}

struct Windows {
    app: AppHandle,
    window: WebviewWindow,
    hidden: bool,
    keys: Vec<Shortcut>,
    keys_taken: bool,
    /// Escape and what comes with it, while a dictation can be cancelled.
    escapes: Vec<Shortcut>,
    volume: (config::Sound, Sender<config::Sound>),
    shown: Option<(View, Rect, Side, Material)>,
    /// Current place, and whether one was ever chosen.
    place: (Place, bool),
    moving: Option<(Place, Instant)>,
    zone: Zone,
}

impl Windows {
    /// The live picture needs the window to stay out of captures, and so do the last texts, whatever the theme. Two cases must not: a proposal, which someone who
    /// controls this PC remotely has to see before pressing Enter, and a game, whose anti-cheat may dislike it. The
    /// page then keeps the last picture, or takes one just before it opens.
    fn let_through(&mut self, view: &View, material: Material, window: Rect) -> tauri::Result<()> {
        let hide = view.phase != Phase::Rest && view.phase != Phase::Proposal || view.peek;
        let hide = hide && !view.playing;
        let state = self.app.state::<Behind>();
        let mut behind = state.0.lock().unwrap_or_else(|e| e.into_inner());
        if hide != self.hidden {
            let done = win::hide_from_captures(self.window.hwnd()?.0 as isize, hide);
            self.hidden = if done { hide } else { self.hidden };
        }
        let safe = hide && self.hidden || view.playing && view.phase != Phase::Proposal;
        *behind = (material.sees_through() && safe).then_some(window);
        Ok(())
    }

    /// The screens, their scales, and the one the overlay lives on.
    fn screens(&self, chosen: &str) -> tauri::Result<(Vec<Rect>, Vec<f64>, usize)> {
        let monitors = self.window.available_monitors()?;
        let screens = monitors.iter().map(|m| Rect {
            x: m.position().x,
            y: m.position().y,
            w: m.size().width as i32,
            h: m.size().height as i32,
        });
        let screens: Vec<Rect> = screens.collect();
        // The main screen is the one at the origin.
        let main = || screens.iter().position(|s| (s.x, s.y) == (0, 0));
        let chosen = monitors.iter().position(|m| m.name().is_some_and(|n| n == chosen));
        let home = chosen.or_else(main).unwrap_or(0);
        Ok((screens, monitors.iter().map(|m| m.scale_factor()).collect(), home))
    }

    fn draw(&mut self, view: &View) -> tauri::Result<bool> {
        let (material, chosen) = self.app.state::<Look>().0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (screens, scales, home) = self.screens(&chosen)?;
        let target = place(&screens, home, &win::taken(&screens));
        // Windows come and go: only a lasting change moves the overlay.
        let before = self.place;
        if target != before.0 && self.moving.is_none_or(|(to, _)| to != target) {
            self.moving = Some((target, Instant::now()));
        }
        if target == before.0 {
            self.moving = None;
        } else if !before.1 || self.moving.is_some_and(|(_, since)| since.elapsed() >= SETTLES) {
            self.place = (target, true);
            self.moving = None;
        }
        let Some((screen, side)) = self.place.0 else {
            self.shown = None;
            *self.app.state::<Behind>().0.lock().unwrap_or_else(|e| e.into_inner()) = None;
            if let Ok(mut zone) = self.zone.lock() {
                *zone = None;
            }
            self.window.hide()?;
            return Ok(false);
        };
        let now = (view.clone(), screen, side, material);
        if self.shown.as_ref() == Some(&now) {
            return Ok(true);
        }
        let scale = screens.iter().position(|s| *s == screen).map_or(1.0, |i| scales[i]);
        let px = |(w, h): (f64, f64)| ((w * scale).round() as i32, (h * scale).round() as i32);
        let against_edge = |size: (i32, i32)| {
            let (x, y) = layout(screen, side, size);
            Rect { x, y, w: size.0, h: size.1 }
        };
        let window = against_edge(px(WINDOW));
        if self.shown.as_ref().map(|(_, s, d, _)| (*s, *d)) != Some((screen, side)) {
            self.window.set_position(PhysicalPosition::new(window.x, window.y))?;
            self.window.set_size(PhysicalSize::new(window.w as u32, window.h as u32))?;
        }
        let state = Screen {
            view: view.clone(),
            side: side.name(),
            material,
        };
        if let Ok(mut latest) = self.app.state::<Latest>().0.lock() {
            *latest = Some(state.clone());
        }
        self.let_through(view, material, window)?;
        self.app.emit("view", state)?;
        let empty = view.rows.is_empty() && view.recent.is_empty();
        if empty && view.phase == Phase::Rest {
            self.window.hide()?
        } else {
            self.window.show()?
        }
        if let Ok(mut zone) = self.zone.lock() {
            let rail = against_edge(px(rail_size(view, material)));
            *zone = (matches!(view.phase, Phase::Rest | Phase::Message) && !empty).then_some(Sensitive {
                screen,
                rail,
                open: view.peek,
                window,
                side,
                scale,
                gap: spacing(material).1,
            });
        }
        self.shown = Some(now);
        Ok(true)
    }
}

impl Shell for Windows {
    fn foreground(&self) -> Option<Foreground> {
        win::foreground()
    }

    fn playing(&self) -> bool {
        self.screens("").is_ok_and(|(screens, ..)| win::taken(&screens).contains(&true))
    }

    fn show(&mut self, view: &View) -> bool {
        self.draw(view).unwrap_or_else(|e| {
            eprintln!("overlay: {e}");
            self.shown = None;
            false
        })
    }

    fn take_keys(&mut self, take: bool) -> bool {
        if take == self.keys_taken {
            return true;
        }
        let shortcuts = self.app.global_shortcut();
        let result = if take {
            shortcuts.register_multiple(self.keys.clone())
        } else {
            shortcuts.unregister_multiple(self.keys.clone())
        };
        if let Err(e) = &result {
            eprintln!("keys: {e}");
            for key in &self.keys {
                let _ = shortcuts.unregister(*key);
            }
        }
        self.keys_taken = take && result.is_ok();
        result.is_ok() || !take
    }

    fn take_escape(&mut self, with: Option<&str>, alone: bool) -> bool {
        let shortcuts = self.app.global_shortcut();
        for old in self.escapes.drain(..) {
            let _ = shortcuts.unregister(old);
        }
        let Some(mods) = with.and_then(|w| w.parse::<Shortcut>().ok()).map(|s| s.mods) else {
            return false;
        };
        let mut wanted = vec![Shortcut::new(Some(mods), Code::Escape)];
        if alone && !mods.is_empty() {
            wanted.push(Shortcut::new(None, Code::Escape));
        }
        // Windows keeps some of them, such as Ctrl + Escape: the dictation simply cannot be cancelled that way.
        self.escapes = wanted.into_iter().filter(|s| shortcuts.register(*s).is_ok()).collect();
        !self.escapes.is_empty()
    }

    fn sound(&mut self, how: config::Sound) {
        if how != self.volume.0 {
            self.volume.0 = how;
            let _ = self.volume.1.send(how);
        }
    }

    fn is_above(&self, window: isize) -> bool {
        win::is_above(win::process_of(window))
    }

    fn is_claude(&self, window: isize) -> bool {
        desktop::in_front(window)
    }

    fn has_claude(&self) -> bool {
        desktop::installed()
    }

    fn copy(&mut self, text: &str) -> bool {
        self.window.hwnd().is_ok_and(|w| win::copy(w.0 as isize, text))
    }
}

fn start(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // Not before: a second start of the app ends without reaching this point.
    let log = config::local().join("stdvox.log");
    let _ = std::fs::create_dir_all(config::local());
    let _ = std::fs::rename(&log, log.with_extension("old.log"));
    if let Ok(file) = std::fs::File::create(&log) {
        win::log_to(file);
    }
    let handle = app.handle().clone();
    let (config, mut warning) = match config::load() {
        Ok(config) => (config, None),
        Err(e) => (
            config::Config::default(),
            Some(say!(
                "The settings cannot be read, the original ones are used. {e}",
                "Réglages illisibles, valeurs d'origine utilisées. {e}"
            )),
        ),
    };
    lang::set(&config.interface);
    let (events, inbox) = channel();
    tray(app)?;
    app.manage(Look(Mutex::new((config.material, config.screen.clone()))));
    let keys = [
        ("Enter", Key::Enter),
        ("Escape", Key::Escape),
        ("ArrowUp", Key::Up),
        ("ArrowDown", Key::Down),
    ];
    let keys = keys
        .into_iter()
        .map(|(name, key)| Ok((name.parse::<Shortcut>()?, key)))
        .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
    let shortcuts = Shortcuts::default();
    handle.plugin(shortcut_plugin(shortcuts.clone(), keys.clone(), events.clone()))?;
    if let Err(e) = options::listen_to(&handle, &shortcuts, &config) {
        warning = Some(say!("{e} Change it in the options.", "{e} Change-le dans les options."));
    }
    let window = overlay(&handle)?;
    let zone = Zone::default();
    watch_mouse(window.clone(), zone.clone(), events.clone());
    app.manage(Settings {
        config: Mutex::new(config.clone()),
        events: Mutex::new(events.clone()),
        shortcuts,
    });
    if !config.desk.model.is_file() {
        options::open(&handle);
    }
    let windows = Windows {
        window,
        hidden: false,
        app: handle,
        keys: keys.iter().map(|(k, _)| *k).collect(),
        keys_taken: false,
        escapes: Vec::new(),
        volume: (config::Sound::Same, sound::start()),
        shown: None,
        place: (None, false),
        moving: None,
        zone: zone.clone(),
    };
    updates::start(&windows.app);
    let engine = engine::Engine::start(config.language.clone());
    std::thread::spawn(move || Core::new(config, engine, events, windows).run(inbox, warning));
    Ok(())
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let options = MenuItem::with_id(app, "options", "Options", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", options::quit_text(), true, None::<&str>)?;
    let updates = MenuItem::with_id(app, "updates", updates::entry_text(&updates::Status::Unknown), true, None::<&str>)?;
    app.manage(options::Quit(quit.clone()));
    app.manage(updates::Entry(updates.clone()));
    TrayIconBuilder::new()
        .icon(tauri::include_image!("icons/tray.png"))
        .tooltip("stdvox")
        .menu(&Menu::with_items(app, &[&options, &updates, &quit])?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                options::open(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "options" => options::open(app),
            "updates" => options::open_at(app, "app"),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn shortcut_plugin(main: Shortcuts, keys: Vec<(Shortcut, Key)>, events: Sender<Event>) -> tauri::plugin::TauriPlugin<tauri::Wry> {
    let events = Mutex::new(events);
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(move |_, shortcut, event| {
            let pressed = event.state() == ShortcutState::Pressed;
            let main = main.lock().unwrap_or_else(|e| e.into_inner());
            let event = if let Some((_, target)) = main.iter().find(|(s, _)| s == shortcut) {
                if pressed { Event::Press(*target) } else { Event::Release(*target) }
            } else if let Some((_, key)) = keys.iter().find(|(s, _)| s == shortcut).filter(|_| pressed) {
                Event::Key(*key)
            } else if pressed && shortcut.key == Code::Escape {
                Event::Key(Key::Escape)
            } else {
                return;
            };
            if let Ok(events) = events.lock() {
                let _ = events.send(event);
            }
        })
        .build()
}

/// Why this PC cannot run the speech engine, which would otherwise end the program without a word.
fn unsuitable() -> Option<String> {
    // Same list as in `.cargo/config.toml`.
    let processor =
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2");
    if !processor {
        return Some(say!(
            "stdvox needs a processor with AVX2 (most PCs since 2013). This one does not have it.",
            "stdvox a besoin d'un processeur avec AVX2 (la plupart des PC depuis 2013). Celui-ci ne l'a pas."
        ));
    }
    None
}

/// `--transcribe desk|game <16 kHz mono wav>`, `--sessions` and `--microphones`: checks without microphone nor window.
fn check(args: &[String]) -> Result<String, String> {
    let config = config::load()?;
    if args[1] == "--sessions" {
        let mut all = sessions::list_local();
        all.extend(config.remotes.iter().filter_map(delivery::list_remote).flatten());
        routing::sort_by_activity(&mut all);
        // With the number of a window: which session its active tab shows.
        let window = args.get(2).and_then(|w| w.parse().ok()).unwrap_or(0);
        let title = win::title(window);
        let front = focus::local_in(window, &title, &all).or_else(|| focus::remote_titled(&title, &all).map(|s| s.sid.clone()));
        let mark = |s: &sessions::Session| if front.as_ref() == Some(&s.sid) { ">" } else { " " };
        let list: String = all
            .iter()
            .map(|s| format!("{} {:>7} min  {:8} {:10} {}\n", mark(s), s.age_ms / 60_000, s.status, s.host, s.name))
            .collect();
        let started = Instant::now();
        let typed = match focus::check(window, win::is_terminal(window), &config.remotes) {
            Ok(None) => "yes, no session runs inside".to_owned(),
            Ok(Some(_)) => "yes".to_owned(),
            Err(why) => format!("{why:?}"),
        };
        return Ok(format!(
            "{list}may be typed in: {typed}, known after {} ms",
            started.elapsed().as_millis()
        ));
    }
    if args[1] == "--microphones" {
        let started = Instant::now();
        let all = microphones::list();
        let time = started.elapsed().as_millis();
        let used = microphones::pick(&config.microphone, &all);
        let line = |m: &microphones::Microphone| {
            format!(
                "{} default={:5} fake={:5} {}\n",
                if used == Some(m) { ">" } else { " " },
                m.default,
                m.fake,
                m.name
            )
        };
        return Ok(all.iter().map(line).chain([format!("{time} ms\n")]).collect());
    }
    if let Some(reason) = unsuitable() {
        return Err(reason);
    }
    let profile = if args.get(2).is_some_and(|m| m == "game") {
        config.game.clone()
    } else {
        config.desk.clone()
    };
    let wav = std::fs::read(args.get(3).ok_or("missing file")?).map_err(|e| e.to_string())?;
    let pcm = listen::read_wav(&wav).ok_or("not a wav file")?;
    let engine = engine::Engine::start(config.language.clone());
    engine.prepare(&profile);
    let (mut out, mut written) = (String::new(), String::new());
    for _ in 0..3 {
        let (tx, rx) = channel();
        let started = std::time::Instant::now();
        engine.run(&profile, pcm.clone(), move |r| drop(tx.send(r)));
        let heard = rx.recv().map_err(|e| e.to_string())??;
        out += &format!("{heard}\n{} ms\n", started.elapsed().as_millis());
        written = text::polish(&heard, &config);
    }
    out += &format!("written: {written:?}\n");
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some(delivery::HELPER_FLAG) => return delivery::helper_main(),
        Some(engine::PROBE_FLAG) => return engine::probe_main(),
        Some(focus::HELPER_FLAG) => return focus::helper_main(args.get(2)),
        Some("--transcribe" | "--sessions" | "--microphones") => {
            let result = check(&args);
            println!("{}", result.as_ref().unwrap_or_else(|e| e));
            std::process::exit(i32::from(result.is_err()));
        }
        _ => {}
    }
    lang::set("auto");
    if let Some(reason) = unsuitable() {
        return win::message(&reason);
    }
    tauri::Builder::default()
        // Started a second time, from the Start menu for example: the user is looking for it.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| options::open(app)))
        .manage(Latest::default())
        .manage(Behind::default())
        .manage(Texts::default())
        .manage(updates::Updates::default())
        .manage(options::Page::default())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            latest,
            behind,
            voice,
            show_session,
            copy_text,
            texts_height,
            options::options,
            options::set_options,
            options::reset_options,
            options::pause_shortcuts,
            options::set_startup,
            options::download,
            options::stop_download,
            options::downloads,
            options::remove_model,
            options::try_microphone,
            options::hosts,
            options::open_folder,
            options::wanted_page,
            updates::updates,
            updates::check_updates,
            updates::install_update,
            options::open_licences
        ])
        .setup(start)
        .build(tauri::generate_context!())
        .expect("failed to start stdvox")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                models::pause_all();
                sound::restore();
                engine::leave();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clicks_are_taken_where_the_page_draws_the_last_texts() {
        // Same numbers as in the page, for three sessions and the wave theme.
        let window = Rect { x: 0, y: 0, w: 740, h: 560 };
        let zone = |side, x| Sensitive {
            screen: window,
            rail: Rect { x, y: 191, w: 282, h: 178 },
            open: true,
            window,
            side,
            scale: 1.0,
            gap: 8.0,
        };
        let right = zone(Side::Right, 458);
        assert_eq!(
            right.texts(228),
            Some(Rect {
                x: 66,
                y: 191,
                w: 384,
                h: 228
            })
        );
        assert_eq!(
            zone(Side::Left, 0).texts(438),
            Some(Rect {
                x: 290,
                y: 98,
                w: 384,
                h: 438
            })
        );
        assert!(right.holds((80, 300), 0, 228) && !right.holds((80, 300), 0, 0) && !right.holds((80, 500), 0, 228));
        assert!(Sensitive { open: false, ..right }.texts(228).is_none());
    }
}
