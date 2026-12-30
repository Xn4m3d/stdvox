//! The options window: everything the page can ask for. Each change is checked, applied at once, then saved.

use crate::config::{self, Compute, Config, Material, Profile};
use crate::core::{Event, Target};
use crate::models::{self, CATALOG, Model, Plan, Progress};
use crate::say;
use crate::{delivery, desktop, engine, lang, listen, microphones, sessions, updates, win};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

/// The two shortcuts the user holds to speak.
pub type Shortcuts = Arc<Mutex<Vec<(Shortcut, Target)>>>;

pub struct Settings {
    pub config: Mutex<Config>,
    pub events: Mutex<Sender<Event>>,
    pub shortcuts: Shortcuts,
}

impl Settings {
    pub fn config(&self) -> MutexGuard<'_, Config> {
        self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn send(&self, event: Event) {
        let _ = self.events.lock().unwrap_or_else(|e| e.into_inner()).send(event);
    }
}

/// Same for both windows, as WebView2 requires. The first part is what Tauri gives by itself; the rest keeps the browser
/// engine from going online on its own.
pub const BROWSER: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-networking --disable-component-update --disable-domain-reliability --no-pings";

/// The entry of the tray menu, which follows the language.
pub struct Quit(pub tauri::menu::MenuItem<tauri::Wry>);

pub fn quit_text() -> &'static str {
    lang::pick("Quit Saywhere", "Quitter Saywhere")
}

/// What the overlay needs to know to draw itself.
#[derive(Default)]
pub struct Look(pub Mutex<(Material, String)>);

/// The pages never leave the app: what they know could leave with them.
pub fn stays(url: &tauri::Url) -> bool {
    url.host_str() == Some("tauri.localhost") || tauri::is_dev() && url.host_str() == Some("127.0.0.1")
}

/// The page to show first, for the window that is about to open or to come back.
#[derive(Default)]
pub struct Page(Mutex<Option<&'static str>>);

pub fn open_at(app: &AppHandle, page: &'static str) {
    *app.state::<Page>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some(page);
    open(app);
}

/// Asked by the page when it gets the focus.
#[tauri::command(async)]
pub fn wanted_page(page: State<Page>) -> Option<&'static str> {
    page.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// From any thread but the main one, which has to be free to create the window.
pub fn open(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = show(&app) {
            eprintln!("options: {e}");
        }
    });
}

fn show(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("options") {
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    let window = WebviewWindowBuilder::new(app, "options", WebviewUrl::App("options.html".into()))
        .title("Saywhere")
        .inner_size(980.0, 680.0)
        .min_inner_size(420.0, 480.0)
        .center()
        // Shown once drawn: no white flash.
        .visible(false)
        .additional_browser_args(BROWSER)
        .on_navigation(stays)
        .on_page_load(|window, _| {
            let _ = window.show();
            let _ = window.set_focus();
        })
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        // Closed while it was waiting for a new shortcut: the old ones come back.
        if matches!(event, WindowEvent::Destroyed) {
            let settings = handle.state::<Settings>();
            let config = settings.config().clone();
            if let Err(e) = listen_to(&handle, &settings.shortcuts, &config) {
                eprintln!("shortcuts: {e}");
            }
        }
    });
    Ok(())
}

/// Replaces the shortcuts in use by those of the settings.
pub fn listen_to(app: &AppHandle, shortcuts: &Shortcuts, config: &Config) -> Result<(), String> {
    let mut wanted = vec![
        (parse_shortcut(&config.claude_shortcut)?, Target::Claude),
        (parse_shortcut(&config.field_shortcut)?, Target::Field),
    ];
    if let Some(doubled) = Target::doubled(config) {
        wanted.retain(|(_, target)| *target != doubled);
    } else if wanted[0].0 == wanted[1].0 {
        return Err(say!(
            "The two shortcuts must be different.",
            "Les deux raccourcis doivent être différents."
        ));
    }
    release(app, shortcuts);
    // The handler looks in this list: not held while Windows is being asked.
    *shortcuts.lock().unwrap_or_else(|e| e.into_inner()) = wanted.clone();
    for (shortcut, _) in wanted {
        app.global_shortcut().register(shortcut).map_err(|_| {
            say!(
                "Another app already uses this shortcut.",
                "Ce raccourci est déjà pris par une autre appli."
            )
        })?;
    }
    Ok(())
}

fn release(app: &AppHandle, shortcuts: &Shortcuts) {
    let old: Vec<_> = shortcuts.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for (shortcut, _) in old {
        if app.global_shortcut().is_registered(shortcut) {
            let _ = app.global_shortcut().unregister(shortcut);
        }
    }
}

/// A key alone would be taken from every program: only the function keys can be.
fn parse_shortcut(name: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = name
        .parse()
        .map_err(|_| say!("Shortcut “{name}” not understood.", "Raccourci « {name} » incompris."))?;
    let key = shortcut.key.to_string();
    let function = key.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    if shortcut.mods.is_empty() && !function {
        return Err(say!("Add Ctrl, Alt or Shift to this key.", "Ajoute Ctrl, Alt ou Maj à cette touche."));
    }
    Ok(shortcut)
}

#[derive(Serialize)]
struct Known {
    #[serde(flatten)]
    model: &'static Model,
    installed: bool,
    path: String,
    /// Milliseconds for the reference phrase on this PC, once measured.
    gpu: Option<u32>,
    cpu: Option<u32>,
}

#[derive(Serialize)]
struct Mic {
    id: String,
    name: String,
    fake: bool,
}

#[derive(Serialize)]
struct Place {
    id: String,
    name: String,
}

#[derive(Serialize)]
pub struct Options {
    version: String,
    config: Config,
    startup: bool,
    computer: &'static engine::Computer,
    plans: [Plan; 2],
    models: Vec<Known>,
    microphones: Vec<Mic>,
    automatic: Option<String>,
    screens: Vec<Place>,
    /// The Claude desktop app is installed.
    claude_app: bool,
    french: bool,
    /// The commands are said in French.
    speaks_french: bool,
    /// What this keyboard has on the keys that change with it.
    printed: BTreeMap<&'static str, String>,
    /// Nothing can be dictated yet: the first steps are shown.
    first: bool,
}

#[tauri::command(async)]
pub fn options(app: AppHandle, settings: State<Settings>) -> Options {
    let config = settings.config().clone();
    let computer = engine::computer();
    let speeds = engine::speeds();
    let speed = |m: &Model, compute| speeds.get(&engine::speed_key(&m.path(), compute)).copied();
    let all = microphones::list();
    Options {
        version: app.package_info().version.to_string(),
        startup: win::startup(),
        plans: models::plans(computer),
        models: CATALOG
            .iter()
            .map(|model| Known {
                installed: model.installed(),
                path: model.path().display().to_string(),
                gpu: speed(model, Compute::Gpu),
                cpu: speed(model, Compute::Cpu),
                model,
            })
            .collect(),
        automatic: microphones::pick("", &all).map(|m| m.name.clone()),
        microphones: all
            .into_iter()
            .map(|m| Mic {
                id: m.id,
                name: m.name,
                fake: m.fake,
            })
            .collect(),
        screens: screens(&app),
        claude_app: desktop::installed(),
        first: !config.desk.model.is_file(),
        french: lang::french(),
        speaks_french: config.speaks_french(),
        printed: crate::win::printed().into_iter().collect(),
        computer,
        config,
    }
}

/// From left to right, as the user sees them; the numbers Windows gives are not always the ones it displays.
fn screens(app: &AppHandle) -> Vec<Place> {
    let mut all = app.available_monitors().unwrap_or_default();
    all.sort_by_key(|m| (m.position().x, m.position().y));
    let count = all.len();
    let name = |i: usize| match (count, i) {
        (2, 0) => say!("Left", "Gauche"),
        (2, _) => say!("Right", "Droite"),
        _ => say!("Screen {}", "Écran {}", i + 1),
    };
    all.iter()
        .enumerate()
        .filter_map(|(i, m)| {
            Some(Place {
                id: m.name()?.clone(),
                name: name(i),
            })
        })
        .collect()
}

#[tauri::command(async)]
pub fn set_options(app: AppHandle, settings: State<Settings>, changes: Map<String, Value>) -> Result<(), String> {
    change(&app, &settings, changes)
}

/// The models, the computers and the languages are kept.
#[tauri::command(async)]
pub fn reset_options(app: AppHandle, settings: State<Settings>) -> Result<(), String> {
    let mut all = config::to_map(&Config::default())?;
    all.retain(|name, _| !["desk", "game", "remotes", "language", "interface", "replacements"].contains(&name.as_str()));
    let (send, cancel) = config::words(settings.config().speaks_french());
    all.insert("send_words".into(), send.into());
    all.insert("cancel_words".into(), cancel.into());
    change(&app, &settings, all)
}

fn change(app: &AppHandle, settings: &Settings, mut changes: Map<String, Value>) -> Result<(), String> {
    let mut config = settings.config();
    if changes.contains_key("language") || changes.contains_key("interface") {
        config.translate_words(&mut changes)?;
    }
    let new = config.with(&changes)?;
    let known = |p: &Profile| [&config.desk, &config.game].contains(&p) || CATALOG.iter().any(|m| m.path() == p.model);
    if !known(&new.desk) || !known(&new.game) {
        return Err(say!("Unknown model.", "Modèle inconnu."));
    }
    let keys = |c: &Config| (c.claude_shortcut.clone(), c.field_shortcut.clone(), c.doubled);
    let new_keys = keys(&new) != keys(&config);
    if new_keys && let Err(e) = listen_to(app, &settings.shortcuts, &new) {
        let _ = listen_to(app, &settings.shortcuts, &config);
        return Err(e);
    }
    if let Err(e) = config::save(&changes) {
        if new_keys {
            let _ = listen_to(app, &settings.shortcuts, &config);
        }
        return Err(say!("The setting could not be saved: {e}", "Le réglage n'a pas pu être enregistré : {e}"));
    }
    *config = new.clone();
    drop(config);
    lang::set(&new.interface);
    let _ = app.state::<Quit>().0.set_text(quit_text());
    let _ = app.state::<updates::Entry>().0.set_text(updates::entry_text(&updates::status(app)));
    *app.state::<Look>().0.lock().unwrap_or_else(|e| e.into_inner()) = (new.material, new.screen.clone());
    settings.send(Event::Config(Box::new(new)));
    Ok(())
}

/// While the user types a new shortcut, the current ones must reach the page instead of starting a dictation.
#[tauri::command(async)]
pub fn pause_shortcuts(app: AppHandle, settings: State<Settings>, pause: bool) -> Result<(), String> {
    if pause {
        release(&app, &settings.shortcuts);
        return Ok(());
    }
    let config = settings.config().clone();
    listen_to(&app, &settings.shortcuts, &config)
}

#[tauri::command(async)]
pub fn set_startup(on: bool) -> Result<(), String> {
    win::set_startup(on).ok_or_else(|| say!("Windows refused this setting.", "Windows a refusé ce réglage."))
}

#[tauri::command(async)]
pub fn download(settings: State<Settings>, id: String) -> Result<(), String> {
    let model = models::find(&id).ok_or_else(|| say!("Unknown model.", "Modèle inconnu."))?;
    let events = settings.events.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let compute = if engine::computer().gpu.is_some() { Compute::Gpu } else { Compute::Cpu };
    models::download(model, move || drop(events.send(Event::Installed(model.profile(compute)))))
}

#[tauri::command(async)]
pub fn stop_download(id: String) {
    models::stop(&id);
}

#[tauri::command(async)]
pub fn downloads() -> BTreeMap<&'static str, Progress> {
    models::progress()
}

#[tauri::command(async)]
pub fn remove_model(settings: State<Settings>, id: String) -> Result<(), String> {
    let model = models::find(&id).ok_or_else(|| say!("Unknown model.", "Modèle inconnu."))?;
    let config = settings.config();
    if [&config.desk, &config.game].iter().any(|p| p.model == model.path()) {
        return Err(say!("{} is in use.", "{} est utilisé en ce moment.", model.name));
    }
    model.remove()
}

/// What the microphone gave in four seconds. Only numbers leave this function.
#[derive(Serialize)]
pub struct Heard {
    silent: bool,
    /// Percentage of exact silence once the sound has started: what a filter cuts.
    cut: usize,
}

#[tauri::command(async)]
pub fn try_microphone(settings: State<Settings>) -> Result<Heard, String> {
    let choice = settings.config().microphone.clone();
    let mic = listen::open(&choice, |e| eprintln!("microphone: {e}"))?;
    listen::start(&mic, listen::Ear::Hold(Vec::new(), None))?;
    std::thread::sleep(Duration::from_secs(4));
    let listen::Ear::Hold(pcm, _) = mic.stop().map_err(|e| e.to_string())?.sink else {
        return Err(say!("The microphone gave nothing.", "Le micro n'a rien donné."));
    };
    let started = pcm.iter().position(|s| *s != 0.0).unwrap_or(pcm.len());
    let (volume, _, cut) = listen::levels(&pcm[started..]);
    Ok(Heard {
        silent: volume < listen::MUTED,
        cut,
    })
}

#[derive(Serialize)]
pub struct Host {
    name: String,
    target: String,
    /// `None` when it does not answer.
    sessions: Option<usize>,
}

/// This PC first.
#[tauri::command(async)]
pub fn hosts(settings: State<Settings>) -> Vec<Host> {
    let remotes = settings.config().remotes.clone();
    let asked: Vec<_> = remotes
        .into_iter()
        .map(|r| {
            std::thread::spawn(move || Host {
                sessions: delivery::list_remote(&r).map(|l| l.len()),
                name: r.name,
                target: r.target,
            })
        })
        .collect();
    let here = Host {
        name: String::new(),
        target: String::new(),
        sessions: Some(sessions::list_local().len()),
    };
    std::iter::once(here).chain(asked.into_iter().filter_map(|h| h.join().ok())).collect()
}

#[tauri::command(async)]
pub fn open_folder() -> Result<(), String> {
    explore(&config::local())
}

#[tauri::command(async)]
pub fn open_licences(app: AppHandle) -> Result<(), String> {
    let folder = app.path().resource_dir().map_err(|e| e.to_string())?;
    explore(&plain(&folder.join("THIRD-PARTY-NOTICES.txt")))
}

/// Without the prefix of long paths, which the Explorer does not understand.
fn plain(path: &std::path::Path) -> std::path::PathBuf {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).into()
}

/// In the Explorer for a folder, in its usual app for a file.
fn explore(path: &std::path::Path) -> Result<(), String> {
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot")?;
    std::process::Command::new(std::path::Path::new(&system).join("explorer.exe"))
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_cannot_go_elsewhere() {
        let stays = |url: &str| super::stays(&url.parse().unwrap());
        assert!(stays("http://tauri.localhost/options.html"));
        for bad in [
            "https://example.com/?d=x",
            "http://tauri.localhost.example.com/",
            "file:///C:/x",
            "data:text/html,x",
        ] {
            assert!(!stays(bad), "{bad}");
        }
    }

    #[test]
    fn a_shortcut_never_takes_a_plain_key_from_the_other_programs() {
        assert!(parse_shortcut("Alt+Digit1").is_ok());
        assert!(parse_shortcut("Ctrl+Shift+KeyM").is_ok());
        assert!(parse_shortcut("F9").is_ok());
        for bad in ["KeyA", "Enter", "Space", "nothing"] {
            assert!(parse_shortcut(bad).is_err(), "{bad}");
        }
    }
}
