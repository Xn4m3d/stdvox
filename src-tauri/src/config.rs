//! Settings, in `%APPDATA%\lol.c4t.stdvox\config.json`. Created with default values at the first start.

use crate::say;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compute {
    Gpu,
    Cpu,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub model: PathBuf,
    pub compute: Compute,
    /// 0 lets the engine decide.
    #[serde(default)]
    pub threads: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    /// `user@address`, reached with an ssh key.
    pub target: String,
}

/// What the overlay is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    /// Also what a config that names a theme dropped since then falls back to.
    #[default]
    #[serde(alias = "dark", alias = "entropy")]
    Wave,
    Pixel,
    Soap,
    Glass,
}

impl Material {
    /// It bends the picture of what is behind it; the others are opaque and need none.
    pub fn sees_through(self) -> bool {
        matches!(self, Material::Soap | Material::Glass)
    }
}

/// How the shortcut is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Press {
    /// Held while speaking.
    #[default]
    Hold,
    /// Pressed once to start, once to finish.
    Toggle,
}

/// What the model hears, and what the user wants instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replacement {
    pub heard: String,
    pub written: String,
}

/// A single shortcut can do for both: pressed twice quickly, it dictates to this one instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Doubled {
    /// Each has its own shortcut.
    No,
    #[default]
    Claude,
    Field,
}

/// What a message for the Claude desktop app opens there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Desktop {
    #[default]
    Chat,
    Code,
    /// It is not in the list.
    Off,
}

/// What happens to the sound of this PC while the user speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sound {
    #[default]
    Same,
    Lower,
    Mute,
}

/// How long the microphone stays open after a dictation. A wireless headset takes half a second to wake up, and what
/// is said then is lost; while it is open, the next dictation starts at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Always,
    #[default]
    Minute,
    No,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub claude_shortcut: String,
    pub field_shortcut: String,
    pub press: Press,
    pub doubled: Doubled,
    /// Empty or unknown to a model: it finds the language by itself.
    pub language: String,
    /// "Euh", "um" and small words said twice are left out of the text.
    pub drop_hesitations: bool,
    /// "Comma" or "new line" are written as such.
    pub spoken_punctuation: bool,
    /// So that the next dictation does not stick to this one.
    pub space_after: bool,
    pub replacements: Vec<Replacement>,
    /// Language of the interface: "en", "fr", or "auto" to follow Windows.
    pub interface: String,
    /// A message can be sent, redirected or dropped by voice.
    pub voice_commands: bool,
    /// What the user says to send, the first one being shown.
    pub send_words: Vec<String>,
    /// What the user says to forget the message.
    pub cancel_words: Vec<String>,
    pub desk: Profile,
    pub game: Profile,
    pub remotes: Vec<Remote>,
    pub desktop: Desktop,
    /// A new version is looked for every day.
    pub updates: bool,
    pub material: Material,
    /// Id of the chosen microphone; empty to let the app pick a real one.
    pub microphone: String,
    pub keep_microphone: Keep,
    pub sound: Sound,
    /// Screen the overlay lives on, as Windows names it; empty for the main one.
    pub screen: String,
}

impl Default for Config {
    fn default() -> Self {
        let models = models();
        let language = crate::win::language();
        // Alt with a digit is taken: tmux and others change windows with it.
        let corner = crate::win::corner_key();
        let (send_words, cancel_words) = words(language == "fr");
        Self {
            claude_shortcut: format!("Alt+Shift+{corner}"),
            field_shortcut: format!("Alt+{corner}"),
            press: Press::default(),
            doubled: Doubled::default(),
            language,
            drop_hesitations: true,
            spoken_punctuation: true,
            space_after: true,
            replacements: Vec::new(),
            interface: "auto".into(),
            voice_commands: true,
            send_words,
            cancel_words,
            desk: Profile {
                model: models.join("cohere-transcribe-2.0-Q8_0.gguf"),
                compute: Compute::Gpu,
                threads: 0,
            },
            game: Profile {
                model: models.join("parakeet-ultra-Q8_0.gguf"),
                compute: Compute::Cpu,
                threads: 0,
            },
            remotes: Vec::new(),
            desktop: Desktop::default(),
            updates: true,
            material: Material::default(),
            microphone: String::new(),
            keep_microphone: Keep::default(),
            sound: Sound::default(),
            screen: String::new(),
        }
    }
}

/// What the user says to send and to cancel, unless they choose otherwise.
pub fn words(french: bool) -> (Vec<String>, Vec<String>) {
    let list = |all: &[&str]| all.iter().map(|w| w.to_string()).collect();
    if french {
        // With some noise, the models write "au revoir" for "envoie", and never miss "envoyer".
        (list(&["envoyer", "envoie"]), list(&["annuler", "cancel", "stop"]))
    } else {
        (list(&["send", "send it"]), list(&["cancel", "stop"]))
    }
}

impl Config {
    /// The language of the spoken commands: English for whoever does not speak French.
    pub fn speaks_french(&self) -> bool {
        self.language == "fr" || self.language == "auto" && crate::lang::is_french(&self.interface)
    }

    /// Someone who changes the language they speak also changes the words they did not choose.
    pub fn translate_words(&self, changes: &mut Map<String, Value>) -> Result<(), String> {
        let new = self.with(changes)?;
        let (old_words, new_words) = (words(self.speaks_french()), words(new.speaks_french()));
        if new.send_words == old_words.0 {
            changes.insert("send_words".into(), new_words.0.into());
        }
        if new.cancel_words == old_words.1 {
            changes.insert("cancel_words".into(), new_words.1.into());
        }
        Ok(())
    }

    /// The same settings with these changes, checked like the file.
    pub fn with(&self, changes: &Map<String, Value>) -> Result<Self, String> {
        let mut all = to_map(self)?;
        for (name, value) in changes {
            *all.get_mut(name)
                .ok_or_else(|| say!("unknown setting: {name}", "réglage inconnu : {name}"))? = value.clone();
        }
        check(serde_json::from_value(Value::Object(all)).map_err(|e| e.to_string())?)
    }
}

pub fn to_map(config: &Config) -> Result<Map<String, Value>, String> {
    match serde_json::to_value(config) {
        Ok(Value::Object(all)) => Ok(all),
        Ok(_) => Err("not an object".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Named after the identifier of the app, like the folder of the settings: its uninstaller offers to remove both.
const FOLDER: &str = "lol.c4t.stdvox";

/// What only makes sense on this PC: models, speeds, log.
pub fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join(FOLDER)
}

pub fn models() -> PathBuf {
    local().join("models")
}

fn path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(FOLDER)
        .join("config.json")
}

/// A broken file is reported and left untouched, never replaced.
pub fn load() -> Result<Config, String> {
    let path = path();
    match std::fs::read(&path) {
        Ok(bytes) => parse(&bytes).map_err(|e| format!("{} : {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            let text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(path.parent().unwrap_or(&path))
                .and_then(|()| std::fs::write(&path, text))
                .map_err(|e| e.to_string())?;
            Ok(config)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Changes these settings only, and leaves the rest of the file as the user wrote it.
pub fn save(changes: &Map<String, Value>) -> Result<(), String> {
    let path = path();
    let text = merge(&std::fs::read(&path).map_err(|e| e.to_string())?, changes)?;
    let new = path.with_extension("json.new");
    std::fs::write(&new, text)
        .and_then(|()| std::fs::rename(&new, &path))
        .map_err(|e| e.to_string())
}

fn merge(bytes: &[u8], changes: &Map<String, Value>) -> Result<String, String> {
    let mut all: Map<String, Value> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    all.extend(changes.clone());
    serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
}

fn parse(bytes: &[u8]) -> Result<Config, String> {
    let given: Map<String, Value> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut config: Config = serde_json::from_value(Value::Object(given.clone())).map_err(|e| e.to_string())?;
    let (send, cancel) = words(config.speaks_french());
    if !given.contains_key("send_words") {
        config.send_words = send;
    }
    if !given.contains_key("cancel_words") {
        config.cancel_words = cancel;
    }
    // A word that a newer version keeps for itself must not cost the user all their other settings.
    if crate::routing::check_words(&config.send_words, &config.cancel_words).is_err() {
        eprintln!("the words that send and cancel are refused, the original ones are used");
        (config.send_words, config.cancel_words) = words(config.speaks_french());
    }
    check(config)
}

fn check(config: Config) -> Result<Config, String> {
    // The engine makes as many as it is told, without asking whether that is sensible.
    if [&config.desk, &config.game].iter().any(|p| !(0..=256).contains(&p.threads)) {
        return Err(say!("impossible number of threads", "nombre de fils de calcul impossible"));
    }
    crate::routing::check_words(&config.send_words, &config.cancel_words)?;
    if config.replacements.len() > 300 || config.replacements.iter().any(|r| r.heard.len() > 200 || r.written.len() > 2000) {
        return Err(say!("This list of words is too long.", "Cette liste de mots est trop longue."));
    }
    let name = |i: usize| config.remotes[i].name.trim();
    if (0..config.remotes.len()).any(|i| name(i).is_empty() || (0..i).any(|j| name(i) == name(j))) {
        return Err(say!("Each computer needs its own name.", "Chaque ordinateur doit avoir son propre nom."));
    }
    // ssh would read a target that starts with a dash as an option.
    match config
        .remotes
        .iter()
        .find(|r| r.target.is_empty() || r.target.starts_with('-') || r.target.contains(char::is_whitespace))
    {
        Some(bad) => Err(say!("The address of {} is refused.", "L'adresse de {} est refusée.", bad.name)),
        None => Ok(config),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_follow_the_language_unless_they_were_chosen() {
        let french = parse(br#"{"language":"fr"}"#).unwrap();
        assert_eq!(french.send_words[0], "envoyer");
        let mut changes = Map::from_iter([("language".into(), "en".into())]);
        french.translate_words(&mut changes).unwrap();
        let english = french.with(&changes).unwrap();
        assert!(english.send_words[0] == "send" && english.cancel_words[0] == "cancel");
        let mine = parse(r#"{"language":"fr","send_words":["exécution"]}"#.as_bytes()).unwrap();
        let mut changes = Map::from_iter([("language".into(), "en".into())]);
        mine.translate_words(&mut changes).unwrap();
        assert!(!changes.contains_key("send_words") && changes.contains_key("cancel_words"));
        // Without a spoken language, the commands follow the interface.
        let auto = parse(br#"{"language":"auto","interface":"fr"}"#).unwrap();
        assert_eq!(auto.send_words[0], "envoyer");
        let mut changes = Map::from_iter([("interface".into(), "en".into())]);
        auto.translate_words(&mut changes).unwrap();
        assert_eq!(auto.with(&changes).unwrap().send_words[0], "send");
        let refused = parse(br#"{"language":"en","send_words":["next"],"voice_commands":false}"#).unwrap();
        assert!(refused.send_words[0] == "send" && !refused.voice_commands);
    }

    #[test]
    fn missing_settings_take_their_default_and_a_bad_target_is_refused() {
        assert_eq!(parse(br#"{"language":"en"}"#).unwrap().press, Press::Hold);
        assert!(parse(br#"{"remotes":[{"name":"x","target":"-oProxyCommand=calc"}]}"#).is_err());
        assert!(parse(br#"{"remotes":[{"name":"x","target":"u@h"}]}"#).is_ok());
    }

    #[test]
    fn changing_a_setting_keeps_the_other_settings() {
        let changes = |text: &str| serde_json::from_str::<Map<String, Value>>(text).unwrap();
        let glass = changes(r#"{"material":"glass"}"#);
        let text = merge(br#"{"language":"en","mine":1}"#, &glass).unwrap();
        let config = parse(text.as_bytes()).unwrap();
        assert!(config.material == Material::Glass && config.language == "en" && text.contains("mine"));
        assert!(parse(br#"{"material":"entropy"}"#).unwrap().material == Material::Wave);
        assert!(merge(b"{broken", &glass).is_err());
        let changed = config.with(&changes(r#"{"press":"toggle"}"#)).unwrap();
        assert!(changed.press == Press::Toggle && changed.material == Material::Glass);
        for bad in [
            r#"{"unknown":1}"#,
            r#"{"send_words":["cancel"]}"#,
            r#"{"desk":{"model":"x","compute":"cpu","threads":2000000000}}"#,
            r#"{"material":"wood"}"#,
            r#"{"remotes":[{"name":"x","target":"-oProxyCommand=calc"}]}"#,
            r#"{"remotes":[{"name":"x","target":"a@b"},{"name":"x ","target":"c@d"}]}"#,
        ] {
            assert!(config.with(&changes(bad)).is_err(), "{bad}");
        }
    }
}
