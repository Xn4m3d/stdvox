//! The one loop that owns the state. Every other thread only sends it events.

use crate::config::{Config, Desktop, Doubled, Keep, Press, Profile, Remote, Sound};
use crate::delivery::{self, Outcome};
use crate::desktop;
use crate::engine::Engine;
use crate::focus::{self, Refusal};
use crate::listen::{self, Ear, MUTED, RATE, Segmenter};
use crate::routing::{self, Command};
use crate::say;
use crate::sessions::{Session, can_receive, list_local};
use crate::text;
use crate::win::{self, Foreground};
use handy_recorder::Recorder;
use serde::Serialize;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const TAP: Duration = Duration::from_millis(300);
/// Between the two presses of a shortcut that serves for both.
const DOUBLE: Duration = Duration::from_millis(400);
const MAX_PHRASE: Duration = Duration::from_secs(180);
const DESK_WAIT: Duration = Duration::from_secs(30);
const GAME_WAIT: Duration = Duration::from_secs(15);
/// Reading without hurry, in characters per second: a long text stays longer.
const READ_PER_SECOND: usize = 15;
/// How many of the last dictated texts can be found again. In memory only.
const RECENT: usize = 4;
const TOO_LATE: Duration = Duration::from_secs(5);
/// An Enter meant for another program must not validate a proposal that has just appeared.
const READING: Duration = Duration::from_millis(700);
const KEEP_MIC: Duration = Duration::from_secs(60);
/// Between two attempts to open a microphone that must stay open.
const MIC_RETRY: Duration = Duration::from_secs(20);
const MESSAGE: Duration = Duration::from_secs(4);
const REMOTE_REFRESH: Duration = Duration::from_secs(120);
const HOVER_REFRESH: Duration = Duration::from_secs(10);
const MODE_SETTLES: Duration = Duration::from_secs(4);
pub const MAX_ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Claude,
    Field,
}

impl Target {
    /// The one reached by pressing the shortcut of the other twice.
    pub fn doubled(config: &Config) -> Option<Self> {
        match config.doubled {
            Doubled::No => None,
            Doubled::Claude => Some(Self::Claude),
            Doubled::Field => Some(Self::Field),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Escape,
    Up,
    Down,
}

pub enum Event {
    Press(Target),
    Release(Target),
    Key(Key),
    /// The number is the dictation it belongs to; late answers of an older one are ignored.
    Heard(u64, Result<String, String>),
    /// With the time the user started to speak.
    Phrase(u64, Vec<f32>, Instant),
    Spoken(u64, Result<String, String>, Instant),
    /// The number is the one of the microphone.
    MicFailed(u64, String),
    Sessions(Remote, Vec<Session>),
    Sent(u64, Outcome),
    Typed(u64, Typing),
    /// The local session in front when the shortcut was pressed.
    Front(u64, String),
    /// The user changed something in the options.
    Config(Box<Config>),
    /// A model has just been downloaded.
    Installed(Profile),
    /// Sound comes in from the microphone.
    Ready(u64),
    /// The mouse rests on the edge, or has left the list.
    Hover(bool),
    /// A session was clicked.
    Show(String),
    Shown(u64, Result<(), &'static str>),
    /// One of the last texts was clicked.
    Copy(usize),
    /// Something the user did not ask for: said when they are free.
    Notice(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Typing {
    Done,
    Failed,
    Refused(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Rest,
    Listening,
    Thinking,
    Proposal,
    Sending,
    Message,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub sid: String,
    pub name: String,
    pub host: String,
    pub state: &'static str,
    pub selected: bool,
    pub hint: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub phase: Phase,
    /// The rail shows the names.
    pub open: bool,
    /// The names can be clicked.
    pub peek: bool,
    /// The picture behind the glass is taken once instead of being followed.
    pub playing: bool,
    pub game: bool,
    pub rows: Vec<Row>,
    pub text: String,
    pub message: String,
    pub trouble: bool,
    pub ready: bool,
    /// The dictation ends when the shortcut is let go, not when it is pressed again.
    pub hold: bool,
    /// Escape forgets the dictation.
    pub can_cancel: bool,
    /// The spoken commands are listened to.
    pub voice: bool,
    pub send_word: String,
    pub cancel_word: String,
    pub next_word: &'static str,
    /// Language of the interface.
    pub french: bool,
    pub unheard: String,
    /// The last dictated texts, newest first, while nothing else is going on.
    pub recent: Vec<String>,
    /// The one that has just been copied.
    pub copied: Option<usize>,
}

/// What the loop needs from the windows and the keyboard.
pub trait Shell {
    fn foreground(&self) -> Option<Foreground>;
    /// A full-screen program is visible on one of the screens, active or not.
    fn playing(&self) -> bool;
    /// Returns whether the user can really see this view.
    fn show(&mut self, view: &View) -> bool;
    /// Enter, Escape and the arrows belong to the app only while a proposal waits at the desk.
    fn take_keys(&mut self, take: bool) -> bool;
    /// Escape cancels a dictation. With the shortcut that is held, whose keys come with it, or alone too.
    /// Returns whether it works.
    fn take_escape(&mut self, with: Option<&str>, alone: bool) -> bool;
    fn sound(&mut self, how: Sound);
    fn copy(&mut self, text: &str) -> bool;
    /// Windows protects this window from the app, because it runs as administrator.
    fn is_above(&self, window: isize) -> bool;
    /// The Claude desktop app, not a terminal.
    fn is_claude(&self, window: isize) -> bool;
    fn has_claude(&self) -> bool;
}

pub struct Core<S: Shell> {
    config: Config,
    engine: Engine,
    events: Sender<Event>,
    shell: S,
    phase: Phase,
    deadline: Option<Instant>,
    id: u64,
    target: Target,
    /// The one the shortcut stands for, when it is not doubled.
    key: Target,
    pressed: Instant,
    /// Let go at once: a second press may follow.
    tapped: Option<Instant>,
    /// The shortcut that is down.
    held: Option<Target>,
    can_cancel: bool,
    /// The window in front runs as administrator. Windows hides the keyboard from the app there: nobody can tell when the
    /// shortcut is let go, so a second press ends the dictation.
    above: bool,
    notice: Option<String>,
    mic: Option<Recorder<Ear>>,
    /// Changes each time a microphone is opened.
    mic_id: u64,
    /// Since when it is open for nothing, or when it last failed to open.
    mic_idle: Option<Instant>,
    window: Option<isize>,
    /// Mode of the current dictation, fixed when the shortcut is pressed.
    game: bool,
    /// A full-screen program is on a screen: the graphics card is left to it.
    playing: bool,
    /// The same, once stable: decides which model stays loaded.
    ready_for_game: bool,
    mode_since: Option<Instant>,
    lists: Vec<(String, Vec<Session>)>,
    sessions: Vec<Session>,
    selected: usize,
    hint: Option<usize>,
    text: String,
    message: String,
    trouble: bool,
    remotes_asked: Option<Instant>,
    /// Since when the proposal is on screen, and since when with this selection.
    proposed: Option<Instant>,
    shown: Option<(usize, Instant)>,
    peek: bool,
    /// Title of the terminal that was in front when the shortcut was pressed, and its session on this PC.
    front: Option<String>,
    front_local: Option<String>,
    /// The microphone gives sound.
    ready: bool,
    /// What to say about the last spoken words that did nothing.
    unheard: String,
    /// What has just been written in the active field.
    written: String,
    /// Volume of the last dictation.
    voice: f32,
    recent: Vec<String>,
    copied: Option<usize>,
}

impl<S: Shell> Core<S> {
    pub fn new(config: Config, engine: Engine, events: Sender<Event>, shell: S) -> Self {
        Self {
            config,
            engine,
            events,
            shell,
            phase: Phase::Rest,
            deadline: None,
            id: 0,
            target: Target::Claude,
            key: Target::Claude,
            pressed: Instant::now(),
            tapped: None,
            can_cancel: false,
            above: false,
            notice: None,
            held: None,
            mic: None,
            mic_id: 0,
            mic_idle: None,
            window: None,
            game: false,
            playing: false,
            ready_for_game: false,
            mode_since: None,
            lists: Vec::new(),
            sessions: Vec::new(),
            selected: 0,
            hint: None,
            text: String::new(),
            message: String::new(),
            trouble: false,
            remotes_asked: None,
            proposed: None,
            shown: None,
            peek: false,
            front: None,
            front_local: None,
            ready: false,
            unheard: String::new(),
            written: String::new(),
            voice: 1.0,
            recent: Vec::new(),
            copied: None,
        }
    }

    pub fn run(mut self, events: Receiver<Event>, warning: Option<String>) {
        self.playing = self.shell.playing();
        self.ready_for_game = self.playing;
        self.engine.prepare(&self.profile(self.playing).clone());
        if let Some(text) = warning {
            self.say(text, true);
        }
        loop {
            match events.recv_timeout(Duration::from_millis(400)) {
                Ok(event) => self.on(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.tick();
        }
    }

    fn profile(&self, game: bool) -> &Profile {
        if game { &self.config.game } else { &self.config.desk }
    }

    /// The word to say, as the user knows it.
    fn send_word(&self) -> &str {
        self.config.send_words.first().map_or("", String::as_str)
    }

    fn set(&mut self, phase: Phase, wait: Option<Duration>) {
        self.phase = phase;
        self.deadline = wait.map(|w| Instant::now() + w);
        self.proposed = None;
        self.shown = None;
        self.tapped = None;
        self.peek = false;
        self.copied = None;
        self.unheard.clear();
        self.written.clear();
        if phase == Phase::Rest {
            self.front = None;
            self.front_local = None;
        }
        if !self.listens() {
            self.rest_mic();
        }
        let listening = phase == Phase::Listening;
        self.shell.sound(if listening { self.config.sound } else { Sound::Same });
        if !listening {
            self.can_cancel = false;
            self.shell.take_escape(None, false);
        }
        if !self.shell.take_keys(phase == Phase::Proposal && !self.game) {
            self.phase = Phase::Message;
            self.message = say!(
                "Another app has taken Enter and Escape. Nothing was sent.",
                "Entrée et Échap sont prises par une autre appli. Rien n'a été envoyé."
            );
            self.trouble = true;
            self.deadline = Some(Instant::now() + MESSAGE);
        }
        if listening {
            let shortcut = match self.key {
                Target::Claude => &self.config.claude_shortcut,
                Target::Field => &self.config.field_shortcut,
            };
            // Escape alone stays with a full-screen app, which often needs it.
            self.can_cancel = self.shell.take_escape(Some(shortcut), !self.holds() && !self.game);
        }
    }

    /// What the microphone gives is used right now.
    fn listens(&self) -> bool {
        self.phase == Phase::Listening || (self.phase == Phase::Proposal && self.config.voice_commands)
    }

    /// Nothing is recorded any more. The microphone closes, or stays open for the next dictation.
    fn rest_mic(&mut self) {
        if let Some(mic) = &self.mic {
            // Refused when nothing was being recorded, which is what is wanted.
            if let Ok(stopped) = mic.stop()
                && let Ear::Phrases(heard, _) = stopped.sink
            {
                eprintln!("commands: {}", heard.report());
            }
            self.mic_idle.get_or_insert_with(Instant::now);
        }
        if self.config.keep_microphone == Keep::No {
            self.mic = None;
        }
    }

    /// Closes the microphone in time, or opens it again if it must always be open.
    fn tend_mic(&mut self) {
        let waited = |time| self.mic_idle.is_none_or(|t| t.elapsed() >= time);
        match self.config.keep_microphone {
            Keep::Minute if self.mic.is_some() && !self.listens() && waited(KEEP_MIC) && self.phase != Phase::Thinking => self.mic = None,
            Keep::Always if self.mic.is_none() && self.phase == Phase::Rest && waited(MIC_RETRY) => {
                if let Err(e) = self.open_mic() {
                    eprintln!("microphone: {e}");
                }
                self.mic_idle = Some(Instant::now());
            }
            _ => {}
        }
    }

    fn open_mic(&mut self) -> Result<(), String> {
        // The old one first: a device may refuse to be opened twice.
        self.mic = None;
        self.mic_id += 1;
        let (events, id) = (self.events.clone(), self.mic_id);
        self.mic = Some(listen::open(&self.config.microphone, move |e| {
            drop(events.send(Event::MicFailed(id, e)))
        })?);
        Ok(())
    }

    fn say(&mut self, message: String, trouble: bool) {
        self.message = message;
        self.trouble = trouble;
        self.set(Phase::Message, Some(if trouble { MESSAGE * 2 } else { MESSAGE }));
    }

    pub fn on(&mut self, event: Event) {
        match event {
            Event::Press(target) => self.press(target),
            Event::Release(target) => {
                self.held = None;
                if self.holds() && self.phase == Phase::Listening && target == self.key {
                    if self.pressed.elapsed() < DOUBLE && self.can_double() {
                        self.tapped = Some(Instant::now());
                        self.deadline = Some(Instant::now() + DOUBLE);
                    } else {
                        self.release();
                    }
                }
            }
            Event::Key(key) if self.phase == Phase::Proposal => self.key(key),
            Event::Key(Key::Escape) if self.phase == Phase::Listening => {
                eprintln!("dictation cancelled");
                self.say(say!("Dictation cancelled", "Dictée annulée"), false);
            }
            Event::Heard(id, result) if id == self.id && self.phase == Phase::Thinking => self.heard(result),
            Event::Phrase(id, pcm, started) if id == self.id && self.phase == Phase::Proposal => {
                let events = self.events.clone();
                self.engine
                    .run(self.profile(self.playing), pcm, move |r| drop(events.send(Event::Spoken(id, r, started))));
            }
            Event::Spoken(id, Ok(text), started) if id == self.id && self.phase == Phase::Proposal => self.spoken(&text, started),
            Event::MicFailed(id, error) if id == self.mic_id => {
                eprintln!("microphone lost: {error}");
                let needed = self.listens();
                self.mic = None;
                self.mic_idle = Some(Instant::now());
                if needed && self.phase == Phase::Proposal && !self.game {
                    self.unheard = say!("The microphone stopped: use Enter", "Le micro s'est arrêté : valide avec Entrée");
                } else if needed {
                    self.say(say!("The microphone stopped: {error}", "Le micro s'est arrêté : {error}"), true);
                }
            }
            // An answer may come after the user has removed this computer: it must not come back.
            Event::Sessions(remote, list) if self.config.remotes.contains(&remote) => {
                let host = remote.name;
                self.lists.retain(|(h, _)| *h != host);
                self.lists.push((host, list));
            }
            Event::Sent(id, outcome) if id == self.id && self.phase == Phase::Sending => self.sent(outcome),
            Event::Hover(on) if matches!(self.phase, Phase::Rest | Phase::Message) && on != self.peek => {
                self.set(Phase::Rest, None);
                self.peek = on;
                // The names on screen come from the last answer; this one serves the next look.
                if on && self.remotes_asked.is_none_or(|t| t.elapsed() >= HOVER_REFRESH) {
                    self.ask_sessions();
                }
            }
            Event::Show(sid) if self.phase == Phase::Rest => {
                if let Some(session) = self.sessions.iter().find(|s| s.sid == sid).cloned() {
                    self.id += 1;
                    self.set(Phase::Rest, None);
                    let (events, id, desktop) = (self.events.clone(), self.id, self.config.desktop);
                    std::thread::spawn(move || events.send(Event::Shown(id, crate::focus::show(&session, desktop))));
                }
            }
            Event::Notice(message) => self.notice = Some(message),
            Event::Copy(index) if self.peek => {
                if let Some(text) = self.recent.get(index) {
                    if self.shell.copy(text) {
                        self.copied = Some(index);
                    } else {
                        self.say(
                            say!(
                                "Another app is using the clipboard. Try again.",
                                "Une autre appli occupe le presse-papiers. Réessaie."
                            ),
                            true,
                        );
                    }
                }
            }
            Event::Shown(id, Err(why)) if id == self.id && self.phase == Phase::Rest => self.say(why.into(), true),
            Event::Front(id, sid) if id == self.id => self.front_local = Some(sid),
            Event::Config(config) => self.change(*config),
            Event::Installed(profile) => {
                // Loaded once, to know how fast it is here; a game would slow it down and be slowed down.
                if !self.playing {
                    self.engine.prepare(&profile);
                }
                self.engine.prepare(&self.profile(self.playing).clone());
            }
            Event::Ready(id) if id == self.id => self.ready = true,
            Event::Typed(id, outcome) if id == self.id && self.phase == Phase::Sending => match outcome {
                Typing::Done => {
                    let text = std::mem::take(&mut self.text);
                    self.say(say!("Written in the active field", "Écrit dans le champ actif"), false);
                    self.deadline = Some(Instant::now() + MESSAGE + reading(&text));
                    self.written = text;
                }
                Typing::Failed => self.say(
                    say!("The text could not be written. {}", "Le texte n'a pas pu être écrit. {}", self.retry()),
                    true,
                ),
                Typing::Refused(Refusal::Permission) => self.say(
                    say!(
                        "Claude is waiting for a permission: nothing was written. {}",
                        "Claude attend une autorisation : rien n'a été écrit. {}",
                        self.retry()
                    ),
                    true,
                ),
                Typing::Refused(Refusal::NoAnswer(host)) => self.say(
                    say!(
                        "{host} does not answer: nothing was written in this terminal. {}",
                        "{host} ne répond pas : rien n'a été écrit dans ce terminal. {}",
                        self.retry()
                    ),
                    true,
                ),
            },
            _ => {}
        }
    }

    fn change(&mut self, config: Config) {
        let old = std::mem::replace(&mut self.config, config);
        let mic = |c: &Config| (c.microphone.clone(), c.keep_microphone);
        // The next one opens with the new settings.
        if mic(&old) != mic(&self.config) && !self.listens() && self.phase != Phase::Thinking {
            self.mic = None;
            self.mic_idle = None;
        }
        if old.language != self.config.language {
            self.engine.speak(&self.config.language);
        }
        if old.remotes != self.config.remotes {
            self.lists.clear();
            self.ask_sessions();
        }
        self.engine.prepare(&self.profile(self.playing).clone());
    }

    fn press(&mut self, target: Target) {
        let repeated = self.held.replace(target) == Some(target);
        // Windows never repeats a shortcut, and may tell that the key is up only a tenth of a second later: this is
        // the second press of someone fast.
        if repeated && self.phase == Phase::Listening && target == self.key && self.pressed.elapsed() < DOUBLE && self.can_double() {
            return self.double();
        }
        if !self.holds() {
            if repeated {
                return;
            }
            if self.phase == Phase::Listening && target == self.key {
                return if self.pressed.elapsed() < DOUBLE && self.can_double() {
                    self.double()
                } else {
                    self.release()
                };
            }
        }
        if let Some(tapped) = self.tapped.take() {
            if tapped.elapsed() < DOUBLE {
                return self.double();
            }
            self.set(Phase::Rest, None);
        }
        // A message being sent cannot be taken back.
        if matches!(self.phase, Phase::Listening | Phase::Sending) {
            return;
        }
        self.id += 1;
        let front = self.shell.foreground();
        self.game = front.is_some_and(|f| f.fullscreen);
        self.playing = self.game || self.shell.playing();
        self.window = front.map(|f| f.window);
        self.above = self.window.is_some_and(|w| self.shell.is_above(w));
        self.target = self.aim(target);
        self.key = target;
        self.pressed = Instant::now();
        self.ready = false;
        self.rest_mic();
        self.mic_idle = None;
        // One that broke while it was waiting refuses to start: a new one is opened.
        let mut started = self.start_mic();
        if started.is_err() {
            started = self.open_mic().and_then(|()| self.start_mic());
        }
        match started {
            Ok(()) => {
                self.set(Phase::Listening, Some(MAX_PHRASE));
                self.engine.prepare(&self.profile(self.playing).clone());
                if self.target == Target::Claude {
                    self.ask_sessions();
                    self.look_in_front(front);
                }
            }
            Err(e) => self.say(say!("Microphone unavailable: {e}", "Micro indisponible : {e}"), true),
        }
    }

    /// The shortcut is held while speaking.
    fn holds(&self) -> bool {
        self.config.press == Press::Hold && !self.above
    }

    /// With the Claude app in front, a message for Claude goes into the conversation on screen, for the user to send.
    fn aim(&self, target: Target) -> Target {
        if self.window.is_some_and(|w| self.shell.is_claude(w)) {
            Target::Field
        } else {
            target
        }
    }

    fn can_double(&self) -> bool {
        self.target == self.key && Target::doubled(&self.config).is_some_and(|t| t != self.key)
    }

    /// The second press: same dictation, for the other one. The microphone has been open since the first.
    fn double(&mut self) {
        self.target = self.aim(Target::doubled(&self.config).unwrap_or(self.key));
        self.pressed = Instant::now();
        self.deadline = Some(Instant::now() + MAX_PHRASE);
        if self.target == Target::Claude {
            self.ask_sessions();
            self.look_in_front(self.shell.foreground());
        }
    }

    fn start_mic(&self) -> Result<(), String> {
        let mic = self.mic.as_ref().ok_or("no open microphone")?;
        let (events, id, pressed) = (self.events.clone(), self.id, self.pressed);
        let on_sound = move || {
            eprintln!("microphone: sound after {} ms", pressed.elapsed().as_millis());
            let _ = events.send(Event::Ready(id));
        };
        listen::start(mic, Ear::Hold(Vec::new(), Some(Box::new(on_sound))))
    }

    fn release(&mut self) {
        let short = self.tapped.take().is_some() || self.pressed.elapsed() < TAP;
        let pcm = match self.mic.as_ref().map(Recorder::stop) {
            Some(Ok(stopped)) => match stopped.sink {
                Ear::Hold(pcm, _) => pcm,
                Ear::Phrases(..) => Vec::new(),
            },
            _ => return self.say(say!("The microphone gave nothing.", "Le micro n'a rien donné."), true),
        };
        // A short press brings back the last text that was not delivered.
        if short {
            if self.text.is_empty() {
                return self.set(Phase::Rest, None);
            }
            return self.deliver_or_propose();
        }
        // Never the words, only what helps to tune the microphone. Exact silence comes from a noise filter, or from a
        // wireless headset that wakes up.
        let (volume, null, muted) = listen::levels(&pcm);
        eprintln!(
            "dictation for {:?}: {:.1} s, volume {volume:.4}, exactly silent for the first {null} ms and {muted} % of the time",
            self.target,
            pcm.len() as f32 / RATE as f32
        );
        if pcm.len() < RATE / 4 {
            return self.say(say!("The microphone picked up nothing.", "Le micro n'a rien capté."), true);
        }
        // The model would make words up out of silence.
        if volume < MUTED {
            return self.say(
                say!(
                    "The microphone is open but hears nothing. Is it muted?",
                    "Le micro est ouvert mais n'entend rien. Est-il coupé ?"
                ),
                true,
            );
        }
        self.voice = volume;
        self.phase = Phase::Thinking;
        self.deadline = None;
        let (events, id) = (self.events.clone(), self.id);
        self.engine
            .run(self.profile(self.playing), pcm, move |r| drop(events.send(Event::Heard(id, r))));
    }

    fn heard(&mut self, result: Result<String, String>) {
        match result {
            Ok(text) => {
                let text = text::polish(&text, &self.config);
                if text.is_empty() {
                    return self.say(say!("I did not catch that.", "Je n'ai rien compris."), true);
                }
                self.recent.insert(0, text.clone());
                self.recent.truncate(RECENT);
                self.text = text;
                self.deliver_or_propose();
            }
            Err(e) => self.say(say!("The dictation failed: {e}", "La dictée a échoué : {e}"), true),
        }
    }

    fn deliver_or_propose(&mut self) {
        if self.target == Target::Field {
            let front = self.shell.foreground();
            let Some(window) = front.map(|f| f.window).filter(|w| Some(*w) == self.window) else {
                eprintln!("field: not written, the window has changed");
                return self.say(
                    say!(
                        "The window has changed, nothing was written. {}",
                        "La fenêtre a changé, rien n'a été écrit. {}",
                        self.retry()
                    ),
                    true,
                );
            };
            let terminal = front.is_some_and(|f| f.terminal);
            if self.shell.is_above(window) {
                eprintln!("field: copied, the window runs as administrator");
                // On one line: pasted into a terminal, each line would be run at once, as administrator.
                let text = text::one_line(&self.text);
                return self.hand_over(
                    &text,
                    say!(
                        "Your text is copied: press Ctrl + V. Windows lets only you write in this window, which runs as administrator.",
                        "Ton texte est copié : fais Ctrl + V. Windows ne laisse que toi écrire dans cette fenêtre, ouverte en administrateur."
                    ),
                );
            }
            self.set(Phase::Sending, None);
            let (events, id, text, remotes) = (self.events.clone(), self.id, self.text.clone(), self.config.remotes.clone());
            let text = if self.config.space_after { text + " " } else { text };
            std::thread::spawn(move || events.send(Event::Typed(id, write(window, terminal, &text, &remotes))));
            return;
        }
        self.refresh();
        if self.sessions.is_empty() {
            return self.say(
                say!("No Claude session is open. {}", "Aucune session Claude ouverte. {}", self.retry()),
                true,
            );
        }
        self.selected = routing::named(&self.text, &self.sessions).unwrap_or(0);
        self.hint = routing::hint(&self.text, &self.sessions, self.selected);
        if self.game && !self.config.voice_commands {
            return self.say(
                say!(
                    "Leave the full-screen app to send this message. {}",
                    "Pour envoyer ce message, quitte d'abord le plein écran. {}",
                    self.retry()
                ),
                true,
            );
        }
        if self.config.voice_commands {
            self.listen_for_commands();
        }
        self.set(Phase::Proposal, Some(self.wait()));
    }

    /// The user pastes what the app cannot write.
    fn hand_over(&mut self, text: &str, message: String) {
        if !self.shell.copy(text) {
            return self.say(
                say!("The text could not be copied. {}", "Le texte n'a pas pu être copié. {}", self.retry()),
                true,
            );
        }
        let text = std::mem::take(&mut self.text);
        self.say(message, false);
        self.deadline = Some(Instant::now() + MESSAGE * 2 + reading(&text));
        self.written = text;
    }

    /// How long a proposal waits for an answer.
    fn wait(&self) -> Duration {
        (reading(&self.text) + Duration::from_secs(10)).max(if self.game { GAME_WAIT } else { DESK_WAIT })
    }

    fn listen_for_commands(&mut self) {
        let (events, id) = (self.events.clone(), self.id);
        let ear = Ear::Phrases(
            Segmenter::new(self.voice),
            Box::new(move |pcm, started| drop(events.send(Event::Phrase(id, pcm, started)))),
        );
        if let Some(mic) = &self.mic
            && let Err(e) = listen::start(mic, ear)
        {
            eprintln!("microphone: {e}");
        }
    }

    fn key(&mut self, key: Key) {
        match key {
            Key::Enter => {
                let in_game = self.shell.foreground().is_some_and(|f| f.fullscreen);
                if !in_game && self.proposed.is_some_and(|t| t.elapsed() >= READING) {
                    self.send();
                }
            }
            Key::Escape => self.cancel(),
            Key::Down => self.select((self.selected + 1) % self.sessions.len()),
            Key::Up => self.select((self.selected + self.sessions.len() - 1) % self.sessions.len()),
        }
    }

    fn spoken(&mut self, text: &str, started: Instant) {
        self.unheard.clear();
        let command = routing::command(text, &self.config.send_words, &self.config.cancel_words);
        eprintln!("command: {}", if command.is_some() { "understood" } else { "not understood" });
        match command {
            // Said before this selection was on screen, it was meant for another one.
            Some(Command::Send) if self.shown.is_none_or(|(_, since)| started < since) => {
                self.unheard = say!("Too early, say “{}” again", "Trop tôt, redis « {} »", self.send_word());
            }
            Some(Command::Send) => self.send(),
            Some(Command::Cancel) => self.cancel(),
            Some(Command::Next) => self.select_by_voice((self.selected + 1) % self.sessions.len()),
            None => {
                if let Some(i) = routing::named(text, &self.sessions) {
                    self.select_by_voice(i);
                } else if text.split_whitespace().count() <= 4 {
                    let heard = routing::clean(text);
                    self.unheard = if heard.is_empty() {
                        say!("Not understood, say “{}” again", "Pas compris, redis « {} »", self.send_word())
                    } else {
                        say!("I heard “{}”", "J'ai compris « {} »", shorten(&heard))
                    };
                }
            }
        }
    }

    /// An Enter already on its way was meant for the previous session.
    fn select_by_voice(&mut self, index: usize) {
        if index != self.selected {
            self.proposed = Some(Instant::now());
        }
        self.select(index);
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.hint = self.hint.filter(|h| *h != index);
        self.deadline = Some(Instant::now() + self.wait());
    }

    fn cancel(&mut self) {
        self.text.clear();
        self.set(Phase::Rest, None);
    }

    /// Only sends to the session the user can see selected.
    fn send(&mut self) {
        if self.shown.is_none_or(|(index, _)| index != self.selected) {
            return;
        }
        let session = self.sessions[self.selected].clone();
        self.set(Phase::Sending, None);
        let (events, id, text) = (self.events.clone(), self.id, text::one_line(&self.text));
        let kind = self.config.desktop;
        if desktop::is_app(&session) {
            // Copied first: the app that opens takes the front.
            if desktop::too_long(kind, &text) && !self.shell.copy(&text) {
                return self.sent(Outcome::Failed);
            }
            std::thread::spawn(move || events.send(Event::Sent(id, desktop::open(kind, &text))));
            return;
        }
        std::thread::spawn(move || events.send(Event::Sent(id, delivery::send(&session, &text))));
    }

    fn sent(&mut self, outcome: Outcome) {
        let name = self.sessions[self.selected].name.clone();
        let retry = self.retry();
        if outcome == Outcome::Above {
            let text = text::one_line(&self.text);
            return self.hand_over(
                &text,
                say!(
                    "Your text is copied: press Ctrl + V in “{name}”. Windows lets only you write there, it runs as administrator.",
                    "Ton texte est copié : fais Ctrl + V dans « {name} ». Windows ne laisse que toi y écrire, elle est ouverte en administrateur."
                ),
            );
        }
        let (message, trouble) = match outcome {
            Outcome::Above => return,
            Outcome::Opened => (
                say!("In the Claude app: read it, then send it", "Dans l'appli Claude : relis, puis envoie"),
                false,
            ),
            Outcome::Pasted => (
                say!(
                    "Too long for the Claude app. It is copied: Ctrl + V in the new conversation",
                    "Trop long pour l'appli Claude. Il est copié : Ctrl + V dans la nouvelle conversation"
                ),
                false,
            ),
            Outcome::Sent => (say!("Sent to “{name}”", "Envoyé à « {name} »"), false),
            Outcome::Queued => (
                say!(
                    "Sent to “{name}”, which will read it after its current work",
                    "Envoyé à « {name} », qui le lira après son travail en cours"
                ),
                false,
            ),
            Outcome::Unconfirmed => (
                say!(
                    "Sent to “{name}”, but Claude did not confirm",
                    "Envoyé à « {name} », mais Claude n'a pas confirmé"
                ),
                true,
            ),
            Outcome::Typed => (
                say!(
                    "Written in “{name}” but not sent: have a look at this session",
                    "Écrit dans « {name} », mais pas envoyé : va voir cette session"
                ),
                true,
            ),
            Outcome::Blocked => (
                say!(
                    "“{name}” is waiting for something other than a message, nothing was written. {retry}",
                    "« {name} » attend autre chose qu'un message, rien n'a été écrit. {retry}"
                ),
                true,
            ),
            Outcome::Draft => (
                say!(
                    "“{name}” already holds a draft, nothing was written. {retry}",
                    "« {name} » contient déjà un brouillon, rien n'a été écrit. {retry}"
                ),
                true,
            ),
            Outcome::Unknown => (
                say!(
                    "Connection lost: the message may have left. Check “{name}” before sending it again.",
                    "Liaison coupée : le message est peut-être parti. Vérifie « {name} » avant de le reprendre."
                ),
                true,
            ),
            Outcome::Gone => (
                say!("“{name}” is no longer open. {retry}", "« {name} » n'est plus ouverte. {retry}"),
                true,
            ),
            Outcome::Failed => (
                say!("Sending to “{name}” failed. {retry}", "L'envoi à « {name} » a échoué. {retry}"),
                true,
            ),
        };
        // Once written, the text must not be sent twice.
        if !matches!(
            outcome,
            Outcome::Blocked | Outcome::Draft | Outcome::Gone | Outcome::Failed | Outcome::Unknown
        ) {
            self.text.clear();
        }
        self.say(message, trouble);
    }

    fn retry(&self) -> String {
        match self.config.press {
            Press::Hold if self.target != self.key => {
                say!("A quick double press brings your text back.", "Un double appui rapide reprend ton texte.")
            }
            Press::Toggle if self.config.doubled != Doubled::No => say!(
                "Rest the mouse on the edge of the screen to find your text.",
                "Pose la souris sur le bord de l'écran pour retrouver ton texte."
            ),
            Press::Hold => say!(
                "A short press on the shortcut brings your text back.",
                "Un appui bref sur le raccourci reprend ton texte."
            ),
            Press::Toggle => say!(
                "Two quick presses on the shortcut bring your text back.",
                "Deux appuis rapides sur le raccourci reprennent ton texte."
            ),
        }
    }

    /// The order never changes while a proposal is on screen: Enter must send where the user is looking.
    fn refresh(&mut self) {
        self.lists.retain(|(host, _)| !host.is_empty());
        self.lists.push((String::new(), list_local()));
        self.sessions = self.lists.iter().flat_map(|(_, list)| list.iter().cloned()).collect();
        routing::sort_by_activity(&mut self.sessions);
        let local = self.front_local.as_deref();
        let remote = || crate::focus::remote_titled(self.front.as_deref()?, &self.sessions).map(|s| s.sid.as_str());
        if let Some(i) = local.or_else(remote).and_then(|sid| self.sessions.iter().position(|s| s.sid == sid)) {
            self.sessions[..=i].rotate_right(1);
        }
        // Last: the terminals come first. It would open over a full-screen app.
        if self.config.desktop != Desktop::Off && !self.game && self.shell.has_claude() {
            self.sessions.push(desktop::row());
        }
    }

    /// The user already has a session in front of them: the message is most likely for it.
    fn look_in_front(&mut self, front: Option<Foreground>) {
        self.front_local = None;
        self.front = front.filter(|f| f.terminal).map(|f| win::title(f.window));
        if let (Some(title), Some(front)) = (self.front.clone(), front) {
            let (events, id, sessions) = (self.events.clone(), self.id, self.sessions.clone());
            std::thread::spawn(move || {
                if let Some(sid) = crate::focus::local_in(front.window, &title, &sessions) {
                    let _ = events.send(Event::Front(id, sid));
                }
            });
        }
    }

    fn ask_sessions(&mut self) {
        self.remotes_asked = Some(Instant::now());
        for remote in self.config.remotes.clone() {
            let events = self.events.clone();
            // A host that does not answer has no session to offer.
            std::thread::spawn(move || {
                let list = delivery::list_remote(&remote).unwrap_or_default();
                events.send(Event::Sessions(remote, list))
            });
        }
    }

    fn tick(&mut self) {
        let front = self.shell.foreground();
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            match self.phase {
                Phase::Listening => self.release(),
                Phase::Proposal => self.say(say!("Not sent. {}", "Pas envoyé. {}", self.retry()), true),
                _ => self.set(Phase::Rest, None),
            }
        }
        // The list must not move under the mouse.
        if !self.peek && matches!(self.phase, Phase::Rest | Phase::Listening | Phase::Thinking) {
            self.refresh();
            self.selected = 0;
            self.hint = None;
        }
        if self.phase == Phase::Rest {
            if self.remotes_asked.is_none_or(|t| t.elapsed() >= REMOTE_REFRESH) {
                self.ask_sessions();
            }
            self.playing = self.shell.playing();
            self.follow_mode(self.playing);
            let free = !self.peek && !self.playing && !front.is_some_and(|f| f.fullscreen);
            if let Some(message) = self.notice.take_if(|_| free) {
                self.say(message, false);
            }
        }
        self.tend_mic();
        // A game has just taken the screen: its Enter key must not validate anything.
        if self.phase == Phase::Proposal && !self.game && front.is_some_and(|f| f.fullscreen) {
            if self.playing && self.shell.take_keys(false) {
                // Back to a game that was already there: the voice still works, only the keys return to it.
                self.game = true;
                self.deadline = Some(Instant::now() + self.wait());
            } else {
                self.set(Phase::Rest, None);
            }
        }
        let view = self.view();
        let visible = self.shell.show(&view);
        self.peek &= visible;
        if self.phase != Phase::Proposal {
            return;
        }
        if !visible {
            // Nothing can be accepted unseen. The text can be taken back later.
            return self.set(Phase::Rest, None);
        }
        self.proposed.get_or_insert_with(Instant::now);
        if self.shown.is_none_or(|(index, _)| index != self.selected) {
            self.shown = Some((self.selected, Instant::now()));
        }
    }

    /// Frees the graphics card soon after a game starts, and takes it back when it ends.
    fn follow_mode(&mut self, game: bool) {
        if game == self.ready_for_game {
            self.mode_since = None;
        } else if self.mode_since.get_or_insert_with(Instant::now).elapsed() >= MODE_SETTLES {
            self.ready_for_game = game;
            self.mode_since = None;
            self.engine.prepare(&self.profile(game).clone());
        }
    }

    pub fn view(&self) -> View {
        let choosing = matches!(self.phase, Phase::Proposal | Phase::Sending) && self.target == Target::Claude;
        let mut shown: Vec<usize> = (0..self.sessions.len().min(MAX_ROWS)).collect();
        if choosing && self.selected >= MAX_ROWS {
            shown[MAX_ROWS - 1] = self.selected;
        }
        let row = |i: usize| {
            let s = &self.sessions[i];
            let state = match s.status.as_str() {
                "idle" | "app" => {
                    if desktop::is_app(s) {
                        "app"
                    } else {
                        "idle"
                    }
                }
                _ if can_receive(&s.status) => "busy",
                _ => "waiting",
            };
            Row {
                sid: s.sid.clone(),
                name: s.name.clone(),
                host: s.host.clone(),
                state,
                selected: choosing && i == self.selected,
                hint: choosing && self.hint == Some(i),
            }
        };
        View {
            phase: self.phase,
            open: self.peek || choosing || (self.phase == Phase::Listening && self.target == Target::Claude),
            peek: self.peek,
            playing: self.playing,
            game: self.game,
            rows: shown.into_iter().map(row).collect(),
            text: if choosing { shorten(&self.text) } else { shorten(&self.written) },
            message: if self.phase == Phase::Message {
                self.message.clone()
            } else {
                String::new()
            },
            trouble: self.trouble,
            ready: self.ready,
            hold: self.holds(),
            can_cancel: self.can_cancel,
            voice: self.config.voice_commands,
            send_word: self.send_word().to_owned(),
            cancel_word: self.config.cancel_words.first().cloned().unwrap_or_default(),
            next_word: routing::next_word(self.config.speaks_french()),
            french: crate::lang::french(),
            unheard: self.unheard.clone(),
            recent: if matches!(self.phase, Phase::Rest | Phase::Message) {
                self.recent.iter().map(|t| shorten(t)).collect()
            } else {
                Vec::new()
            },
            copied: self.copied,
        }
    }
}

/// Types the text where the cursor is. What a terminal shows is looked at just before, and again between two pieces.
fn write(window: isize, terminal: bool, text: &str, remotes: &[Remote]) -> Typing {
    let started = Instant::now();
    if !win::keys_let_go() {
        return Typing::Failed;
    }
    let checked = match focus::check(window, terminal, remotes) {
        Ok(checked) => checked,
        Err(why) => {
            eprintln!(
                "field: refused, {}",
                if why == Refusal::Permission {
                    "a permission is asked"
                } else {
                    "no answer"
                }
            );
            return Typing::Refused(why);
        }
    };
    let terminal = terminal || checked.is_some() || win::is_other_terminal(window);
    let looked = started.elapsed().as_millis();
    // The user has moved on: the text must not land in the middle of something else.
    if looked > TOO_LATE.as_millis() {
        eprintln!("field: not written, the terminal took {looked} ms to know");
        return Typing::Failed;
    }
    // A line break is Enter there: it would send what the user has not read yet.
    let flat = text.replace('\n', " ");
    let text = if terminal { &flat } else { text };
    let ok = win::type_in_window(window, text, || checked.as_ref().is_none_or(focus::Checked::holds));
    // Windows does not say whether the program in front did something with them.
    eprintln!(
        "field: {} characters {} to a {}, after {looked} ms",
        text.chars().count(),
        if ok { "given" } else { "not all given" },
        if terminal { "terminal" } else { "window" }
    );
    if ok { Typing::Done } else { Typing::Failed }
}

/// Only what `shorten` lets through has to be read.
fn reading(text: &str) -> Duration {
    Duration::from_millis((text.chars().count().min(540) * 1000 / READ_PER_SECOND) as u64)
}

/// Keeps both ends of a very long phrase, and says how much is hidden between them.
fn shorten(text: &str) -> String {
    let text = text::one_line(text);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 540 {
        return text;
    }
    let part = |c: &[char]| c.iter().collect::<String>();
    format!("{} […{}…] {}", part(&chars[..300]), chars.len() - 480, part(&chars[chars.len() - 180..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    struct FakeShell {
        keys: bool,
        visible: bool,
        fullscreen: bool,
        copied: String,
        escape: Option<(String, bool)>,
        sound: Sound,
        above: bool,
        claude: bool,
    }

    impl Shell for FakeShell {
        fn is_above(&self, _: isize) -> bool {
            self.above
        }
        fn is_claude(&self, _: isize) -> bool {
            self.claude
        }
        fn has_claude(&self) -> bool {
            self.claude
        }
        fn foreground(&self) -> Option<Foreground> {
            Some(Foreground {
                window: 1,
                fullscreen: self.fullscreen,
                terminal: false,
            })
        }
        fn playing(&self) -> bool {
            self.fullscreen
        }
        fn show(&mut self, _: &View) -> bool {
            self.visible
        }
        fn take_keys(&mut self, take: bool) -> bool {
            self.keys = take;
            true
        }
        fn take_escape(&mut self, with: Option<&str>, alone: bool) -> bool {
            self.escape = with.map(|w| (w.to_owned(), alone));
            with.is_some()
        }
        fn sound(&mut self, how: Sound) {
            self.sound = how;
        }
        fn copy(&mut self, text: &str) -> bool {
            self.copied = text.into();
            true
        }
    }

    fn proposal(game: bool) -> (Core<FakeShell>, Receiver<Event>) {
        let (tx, rx) = channel();
        let (send_words, cancel_words) = crate::config::words(true);
        let config = Config {
            language: "fr".into(),
            send_words,
            cancel_words,
            ..Config::default()
        };
        let mut core = Core::new(
            config,
            Engine::start("fr".into()),
            tx,
            FakeShell {
                keys: false,
                visible: true,
                fullscreen: game,
                copied: String::new(),
                escape: None,
                sound: Sound::Same,
                above: false,
                claude: false,
            },
        );
        let session = |i: u32, name: &str| Session {
            host: String::new(),
            target: None,
            pid: 0,
            sid: i.to_string(),
            name: name.into(),
            status: "idle".into(),
            title: String::new(),
            shown: false,
            age_ms: u64::from(i),
        };
        core.sessions = vec![session(0, "Dictée"), session(1, "Blog"), session(2, "Cuisine")];
        core.text = "Relance les tests.".into();
        core.game = game;
        core.id = 7;
        core.set(Phase::Proposal, Some(DESK_WAIT));
        core.tick();
        (core, rx)
    }

    fn say(core: &mut Core<FakeShell>, id: u64, text: &str) {
        core.on(Event::Spoken(id, Ok(text.into()), Instant::now()));
    }

    fn wait_reading(core: &mut Core<FakeShell>) {
        core.proposed = Instant::now().checked_sub(READING);
    }

    #[test]
    fn nothing_leaves_without_an_explicit_yes() {
        let (mut core, _rx) = proposal(true);
        for heard in ["Envoie-moi le fichier.", "On y va ?", "", "Pour le blog."] {
            say(&mut core, 7, heard);
            assert_eq!(core.phase, Phase::Proposal, "{heard}");
        }
        assert_eq!(core.selected, 1, "a named session is selected, not sent to");
        say(&mut core, 6, "Envoie.");
        assert_eq!(core.phase, Phase::Proposal, "an answer to an older phrase is ignored");
        core.deadline = Some(Instant::now());
        core.tick();
        assert_eq!(core.phase, Phase::Message, "no answer means no");
        assert!(!core.text.is_empty(), "the text can still be taken back");
        say(&mut core, 7, "Envoie.");
        core.on(Event::Key(Key::Enter));
        assert_eq!(core.phase, Phase::Message, "too late to send");
    }

    #[test]
    fn yes_sends_and_no_forgets() {
        let (mut core, rx) = proposal(true);
        say(&mut core, 7, "Envoie.");
        assert_eq!(core.phase, Phase::Sending);
        // Process 0 is never a Claude session.
        let sent = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(5)).ok()).find(|e| matches!(e, Event::Sent(..)));
        core.on(sent.expect("an answer"));
        assert!(core.phase == Phase::Message && core.trouble && !core.text.is_empty());
        let (mut core, _rx) = proposal(false);
        core.on(Event::Key(Key::Escape));
        assert!(core.phase == Phase::Rest && core.text.is_empty());
    }

    #[test]
    fn keys_are_taken_only_for_a_proposal_at_the_desk() {
        let (mut core, _rx) = proposal(false);
        assert!(core.shell.keys);
        core.on(Event::Key(Key::Down));
        core.on(Event::Key(Key::Down));
        core.on(Event::Key(Key::Down));
        core.on(Event::Key(Key::Up));
        assert_eq!(core.selected, 2);
        core.tick();
        core.on(Event::Key(Key::Enter));
        assert_eq!(core.phase, Phase::Proposal, "an Enter typed too early is ignored");
        wait_reading(&mut core);
        core.on(Event::Key(Key::Enter));
        assert!(core.phase == Phase::Sending && !core.shell.keys);
        let (core, _rx) = proposal(true);
        assert!(!core.shell.keys, "the game keeps its keys");
    }

    #[test]
    fn a_text_already_written_is_not_offered_again() {
        for (outcome, kept) in [
            (Outcome::Sent, false),
            (Outcome::Queued, false),
            (Outcome::Typed, false),
            (Outcome::Blocked, true),
            (Outcome::Draft, true),
            (Outcome::Failed, true),
        ] {
            let (mut core, _rx) = proposal(false);
            core.set(Phase::Sending, None);
            core.on(Event::Sent(7, outcome));
            assert_eq!(!core.text.is_empty(), kept, "{outcome:?}");
        }
    }

    #[test]
    fn nothing_is_accepted_unseen() {
        let (mut core, _rx) = proposal(true);
        let before = Instant::now();
        core.on(Event::Spoken(7, Ok("Pour la cuisine.".into()), before));
        core.on(Event::Spoken(7, Ok("Envoie.".into()), before));
        assert!(
            core.phase == Phase::Proposal && core.selected == 2,
            "the new selection was not on screen yet"
        );
        core.tick();
        core.on(Event::Spoken(7, Ok("Envoie.".into()), before));
        assert_eq!(core.phase, Phase::Proposal, "said before the selection was on screen");
        core.shell.visible = false;
        core.tick();
        assert!(core.phase == Phase::Rest && !core.text.is_empty());
    }

    #[test]
    fn a_game_that_starts_withdraws_the_proposal() {
        let (mut core, _rx) = proposal(false);
        wait_reading(&mut core);
        core.shell.fullscreen = true;
        core.on(Event::Key(Key::Enter));
        assert_eq!(core.phase, Phase::Proposal, "this Enter was for the game");
        core.tick();
        assert!(core.phase == Phase::Rest && !core.shell.keys);
    }

    #[test]
    fn a_very_long_phrase_shows_both_ends() {
        assert_eq!(shorten("court"), "court");
        let shown = shorten(&("début ".to_owned() + &"é".repeat(1000) + " fin"));
        assert!(shown.starts_with("début") && shown.ends_with("fin") && shown.contains("[…") && shown.chars().count() < 576);
    }

    #[test]
    fn the_list_opens_under_the_mouse_only_at_rest() {
        let (mut core, _rx) = proposal(false);
        core.on(Event::Hover(true));
        assert!(!core.peek, "a proposal is on screen");
        core.set(Phase::Rest, None);
        core.on(Event::Hover(true));
        core.tick();
        assert!(core.view().open && core.view().peek && core.view().rows.len() == 3);
        core.on(Event::Show("unknown".into()));
        assert!(core.peek && core.id == 7, "nothing to show");
        core.on(Event::Hover(false));
        assert!(!core.view().open);
    }

    #[test]
    fn a_visible_game_keeps_the_graphics_card_even_when_another_window_is_active() {
        let (mut core, _rx) = proposal(false);
        core.set(Phase::Rest, None);
        core.shell.fullscreen = true;
        core.tick();
        core.mode_since = Instant::now().checked_sub(MODE_SETTLES);
        core.tick();
        assert!(core.playing && core.ready_for_game && !core.game);
    }

    #[test]
    fn back_in_the_game_the_voice_still_sends_but_the_keys_do_not() {
        let (mut core, _rx) = proposal(false);
        core.playing = true;
        core.shell.fullscreen = true;
        core.tick();
        assert!(core.phase == Phase::Proposal && core.game && !core.shell.keys);
        say(&mut core, 7, "On voit.");
        assert!(core.phase == Phase::Proposal && core.view().unheard.contains("On voit"));
    }

    #[test]
    fn the_session_in_front_comes_first_until_the_app_rests() {
        let (mut core, _rx) = proposal(false);
        let remote = |sid: &str, age_ms| Session {
            host: "L".into(),
            target: Some("u@h".into()),
            pid: 1,
            sid: sid.into(),
            name: sid.into(),
            status: "idle".into(),
            age_ms,
            title: format!("L:{sid}"),
            shown: true,
        };
        core.lists = vec![("L".into(), vec![remote("recent", 0), remote("old", u64::MAX)])];
        core.front = Some("L:old".into());
        core.refresh();
        assert_eq!(core.sessions[0].sid, "old");
        core.set(Phase::Rest, None);
        core.refresh();
        assert_ne!(core.sessions[0].sid, "old");
    }

    #[test]
    fn an_open_microphone_hears_nothing_between_two_dictations_and_closes_in_time() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let fake = handy_recorder::testing::FakeMic::new(16_000, 1);
        let open = || fake.open(handy_recorder::RecorderConfig::speech(), None, Duration::from_secs(2)).unwrap();
        // Like a real one, it gives sound all the time: here, thousandths of a constant level. 0 ends the test.
        let level = AtomicU32::new(500);
        let play = |thousandths| {
            level.store(thousandths, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(80));
        };
        std::thread::scope(|scope| {
            scope.spawn(|| {
                loop {
                    let now = level.load(Ordering::Relaxed);
                    if now == 0 {
                        return;
                    }
                    fake.push(&[now as f32 / 1000.0; 160]);
                    std::thread::sleep(Duration::from_millis(2));
                }
            });
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (mut core, _rx) = proposal(false);
                core.mic = Some(open());
                core.set(Phase::Listening, None);
                core.start_mic().unwrap();
                play(500);
                // Waiting for the next dictation: open, but what comes in goes nowhere.
                core.set(Phase::Rest, None);
                assert!(fake.is_streaming());
                play(900);
                core.tend_mic();
                assert!(core.mic.is_some());
                play(100);
                core.start_mic().unwrap();
                play(100);
                let stopped = core.mic.as_ref().unwrap().stop().unwrap();
                let Ear::Hold(pcm, _) = stopped.sink else { panic!() };
                assert!(!pcm.is_empty() && pcm.iter().all(|s| *s < 0.2), "sound from before the dictation");
                core.mic_idle = Instant::now().checked_sub(KEEP_MIC);
                core.tend_mic();
                assert!(core.mic.is_none() && !fake.is_streaming());
                // With "closed after each dictation", it does not wait.
                core.config.keep_microphone = Keep::No;
                core.mic = Some(open());
                core.set(Phase::Rest, None);
                assert!(!fake.is_streaming());
            }));
            level.store(0, Ordering::Relaxed);
            if let Err(e) = result {
                std::panic::resume_unwind(e);
            }
        });
    }

    #[test]
    fn a_soft_word_reaches_the_loop_through_the_microphone_of_the_dictation() {
        let fake = handy_recorder::testing::FakeMic::new(16_000, 1);
        let (mut core, rx) = proposal(false);
        core.mic = Some(fake.open(handy_recorder::RecorderConfig::speech(), None, Duration::from_secs(2)).unwrap());
        core.voice = 0.018;
        core.listen_for_commands();
        for i in 0..200 {
            let volume = if (50..90).contains(&i) { 0.016 } else { 0.001 };
            let chunk: Vec<f32> = (0..160).map(|n| (n as f32 * 0.17).sin() * volume).collect();
            fake.push(&chunk);
            std::thread::sleep(Duration::from_millis(2));
        }
        let heard = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(2)).ok()).find(|e| matches!(e, Event::Phrase(..)));
        assert!(matches!(heard, Some(Event::Phrase(7, pcm, _)) if pcm.len() > RATE / 2));
    }

    #[test]
    fn one_press_starts_and_another_one_stops_when_the_user_prefers_it() {
        let (mut core, _rx) = proposal(false);
        core.config.press = Press::Toggle;
        core.set(Phase::Listening, None);
        core.pressed = Instant::now().checked_sub(DOUBLE).unwrap();
        core.held = Some(Target::Claude);
        core.on(Event::Press(Target::Claude));
        assert_eq!(core.phase, Phase::Listening, "the key only repeats");
        core.on(Event::Release(Target::Claude));
        assert_eq!(core.phase, Phase::Listening, "letting go does not stop");
        core.on(Event::Press(Target::Claude));
        assert_ne!(core.phase, Phase::Listening);
        let phase = core.phase;
        core.on(Event::Press(Target::Claude));
        assert_eq!(core.phase, phase, "still the same press");
    }

    #[test]
    fn escape_forgets_a_dictation_and_the_sound_comes_back() {
        let (mut core, _rx) = proposal(false);
        core.config.sound = Sound::Mute;
        core.key = Target::Field;
        core.set(Phase::Listening, Some(MAX_PHRASE));
        let view = core.view();
        assert!(core.shell.sound == Sound::Mute && view.can_cancel && view.hold && !core.shell.keys);
        assert_eq!(core.shell.escape, Some((core.config.field_shortcut.clone(), false)));
        core.held = Some(Target::Field);
        core.on(Event::Key(Key::Escape));
        assert!(core.phase == Phase::Message && !core.trouble && core.shell.escape.is_none());
        assert!(core.shell.sound == Sound::Same && !core.view().can_cancel);
        // The shortcut let go afterwards does nothing more.
        core.on(Event::Release(Target::Field));
        assert!(core.phase == Phase::Message && core.recent.is_empty());
        // Without holding, Escape alone does it, except over a full-screen app.
        core.config.press = Press::Toggle;
        for game in [false, true] {
            core.game = game;
            core.set(Phase::Listening, Some(MAX_PHRASE));
            assert_eq!(core.shell.escape.as_ref().map(|e| e.1), Some(!game));
        }
    }

    #[test]
    fn one_shortcut_does_for_both_when_it_is_pressed_twice() {
        let (mut core, _rx) = proposal(false);
        core.config.doubled = Doubled::Claude;
        let start = |core: &mut Core<FakeShell>| {
            core.set(Phase::Listening, Some(MAX_PHRASE));
            (core.key, core.target, core.pressed) = (Target::Field, Target::Field, Instant::now());
            core.held = Some(Target::Field);
        };
        start(&mut core);
        core.on(Event::Release(Target::Field));
        core.tick();
        assert!(core.phase == Phase::Listening && core.tapped.is_some(), "a second press may follow");
        core.on(Event::Press(Target::Field));
        assert!(core.phase == Phase::Listening && core.target == Target::Claude && core.view().open);
        core.pressed = Instant::now().checked_sub(TAP).unwrap();
        core.on(Event::Release(Target::Field));
        assert_ne!(core.phase, Phase::Listening, "the second one ends the dictation");
        // Alone, a short press still does what it did.
        core.text.clear();
        start(&mut core);
        core.on(Event::Release(Target::Field));
        core.deadline = Some(Instant::now());
        core.tick();
        assert!(core.phase != Phase::Listening && core.target == Target::Field && core.tapped.is_none());
        // So fast that the first release is not known yet.
        start(&mut core);
        core.on(Event::Press(Target::Field));
        assert!(core.phase == Phase::Listening && core.target == Target::Claude);
        // Held at once, it is a dictation into the field.
        start(&mut core);
        core.pressed = Instant::now().checked_sub(DOUBLE).unwrap();
        core.on(Event::Release(Target::Field));
        assert!(core.tapped.is_none() && core.target == Target::Field);
        // Without holding: the second press changes the target, the third one ends.
        core.config.press = Press::Toggle;
        start(&mut core);
        core.on(Event::Release(Target::Field));
        core.on(Event::Press(Target::Field));
        assert!(core.phase == Phase::Listening && core.target == Target::Claude);
        core.on(Event::Release(Target::Field));
        core.on(Event::Press(Target::Field));
        assert_ne!(core.phase, Phase::Listening);
        // With two shortcuts, nothing waits.
        core.config = Config {
            doubled: Doubled::No,
            ..Config::default()
        };
        start(&mut core);
        core.on(Event::Release(Target::Field));
        assert!(core.phase != Phase::Listening && core.tapped.is_none());
    }

    #[test]
    fn over_a_window_of_the_administrator_the_text_is_copied() {
        let (mut core, _rx) = proposal(false);
        // Set by a press, which would open the real microphone here.
        (core.shell.above, core.above) = (true, true);
        core.set(Phase::Listening, None);
        assert!(!core.view().hold);
        core.on(Event::Release(Target::Field));
        assert_eq!(core.phase, Phase::Listening, "Windows cannot tell when the key is up");
        (core.phase, core.target, core.window) = (Phase::Thinking, Target::Field, Some(1));
        core.heard(Ok("Relance les tests.".into()));
        assert!(core.phase == Phase::Message && !core.trouble && core.shell.copied == "Relance les tests.");
        assert!(core.text.is_empty() && core.view().text == "Relance les tests.");
        // Same for a session in such a terminal.
        let (mut core, _rx) = proposal(false);
        core.set(Phase::Sending, None);
        core.on(Event::Sent(7, Outcome::Above));
        assert!(core.shell.copied == "Relance les tests." && core.text.is_empty() && !core.trouble);
    }

    #[test]
    fn the_claude_app_comes_last_and_receives_what_is_dictated_in_front_of_it() {
        let (mut core, _rx) = proposal(false);
        core.refresh();
        assert!(!core.sessions.iter().any(desktop::is_app), "not installed");
        core.shell.claude = true;
        core.refresh();
        assert!(core.sessions.last().is_some_and(desktop::is_app));
        let row = core.sessions.len() - 1;
        assert!(row >= MAX_ROWS || core.view().rows[row].state == "app", "it never waits for the user");
        core.config.desktop = Desktop::Off;
        core.refresh();
        assert!(!core.sessions.iter().any(desktop::is_app));
        core.config.desktop = Desktop::Chat;
        core.game = true;
        core.refresh();
        assert!(!core.sessions.iter().any(desktop::is_app), "it would open over the full-screen app");
        core.window = Some(1);
        assert_eq!(core.aim(Target::Claude), Target::Field);
        core.shell.claude = false;
        assert_eq!(core.aim(Target::Claude), Target::Claude);
        // Its row alone is enough: this PC may have no session open.
        (core.shell.claude, core.game) = (true, false);
        core.refresh();
        core.set(Phase::Sending, None);
        core.on(Event::Sent(7, Outcome::Opened));
        assert!(core.text.is_empty() && !core.trouble);
    }

    #[test]
    fn a_new_version_is_announced_when_the_user_is_free() {
        let (mut core, _rx) = proposal(false);
        core.on(Event::Notice("0.2".into()));
        core.tick();
        assert_eq!(core.phase, Phase::Proposal);
        core.set(Phase::Rest, None);
        core.shell.fullscreen = true;
        core.tick();
        assert_eq!(core.phase, Phase::Rest);
        core.shell.fullscreen = false;
        core.tick();
        assert!(core.phase == Phase::Message && core.message == "0.2");
        core.set(Phase::Rest, None);
        core.tick();
        assert_eq!(core.phase, Phase::Rest, "once");
    }

    #[test]
    fn without_spoken_commands_a_message_waits_for_the_end_of_the_game() {
        let (mut core, _rx) = proposal(true);
        core.config.voice_commands = false;
        core.deliver_or_propose();
        assert!(core.phase == Phase::Message && !core.text.is_empty() && !core.listens());
    }

    #[test]
    fn the_voice_also_sends_at_the_desk_with_the_word_of_the_user() {
        let (mut core, _rx) = proposal(false);
        core.config.send_words = vec!["exécution".into()];
        assert!(core.listens() && core.shell.keys && core.view().send_word == "exécution");
        say(&mut core, 7, "Envoie.");
        assert_eq!(core.phase, Phase::Proposal, "no longer the word");
        wait_reading(&mut core);
        say(&mut core, 7, "Pour le blog.");
        core.tick();
        core.on(Event::Key(Key::Enter));
        assert_eq!(core.phase, Phase::Proposal, "this Enter was for the session before");
        say(&mut core, 7, "Exécution.");
        assert_eq!(core.phase, Phase::Sending);
    }

    #[test]
    fn what_was_written_in_a_field_is_shown_then_forgotten() {
        let (mut core, _rx) = proposal(false);
        core.target = Target::Field;
        core.set(Phase::Sending, None);
        for refused in [Refusal::Permission, Refusal::NoAnswer("laptop".into())] {
            core.on(Event::Typed(7, Typing::Refused(refused)));
            assert!(core.trouble && core.text == "Relance les tests.", "kept for another try");
            core.set(Phase::Sending, None);
        }
        core.on(Event::Typed(7, Typing::Done));
        let view = core.view();
        assert!(view.text == "Relance les tests." && !view.trouble && core.text.is_empty());
        core.set(Phase::Rest, None);
        assert!(core.view().text.is_empty());
    }

    #[test]
    fn a_long_text_stays_longer_and_the_last_ones_can_be_copied() {
        let (mut core, _rx) = proposal(false);
        let long = "mot ".repeat(400);
        for text in ["un", "deux", "trois", "quatre", long.trim()] {
            core.phase = Phase::Thinking;
            core.target = Target::Claude;
            core.heard(Ok(text.into()));
        }
        // No list of sessions to rely on here: this PC may have none.
        core.target = Target::Field;
        core.set(Phase::Sending, None);
        core.on(Event::Typed(7, Typing::Done));
        assert!(core.deadline.unwrap() > Instant::now() + Duration::from_secs(35));
        core.on(Event::Copy(0));
        assert!(core.shell.copied.is_empty(), "the list is not open");
        core.on(Event::Hover(true));
        let view = core.view();
        assert!(view.phase == Phase::Rest && view.peek && view.recent.len() == RECENT && view.recent[3] == "deux");
        core.on(Event::Copy(0));
        assert!(
            core.shell.copied == long.trim() && core.view().copied == Some(0),
            "the whole text, not what is shown"
        );
        core.on(Event::Copy(9));
        core.on(Event::Hover(false));
        assert!(core.view().copied.is_none() && !core.view().peek);
    }

    #[test]
    fn new_settings_apply_at_once() {
        let (mut core, _rx) = proposal(false);
        let gone = Remote {
            name: "gone".into(),
            target: "u@h".into(),
        };
        core.config.remotes = vec![gone.clone()];
        core.on(Event::Sessions(gone.clone(), Vec::new()));
        assert_eq!(core.lists.last().unwrap().0, "gone");
        core.on(Event::Config(Box::new(Config {
            press: Press::Toggle,
            ..Config::default()
        })));
        core.on(Event::Sessions(gone, Vec::new()));
        assert!(core.config.press == Press::Toggle && core.lists.iter().all(|(host, _)| host != "gone"));
        assert_eq!(core.phase, Phase::Proposal, "what is on screen stays");
    }

    #[test]
    fn a_microphone_that_breaks_while_waiting_says_nothing() {
        let (mut core, _rx) = proposal(false);
        core.on(Event::MicFailed(core.mic_id, "débranché".into()));
        assert!(core.phase == Phase::Proposal && core.view().unheard.contains("Enter"));
        core.set(Phase::Listening, None);
        core.on(Event::MicFailed(core.mic_id + 1, "ancien".into()));
        assert!(core.phase == Phase::Listening);
        core.on(Event::MicFailed(core.mic_id, "débranché".into()));
        assert!(core.phase == Phase::Message && core.trouble);
    }
}
