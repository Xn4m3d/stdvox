//! Speech to text. One worker thread owns the model; only one model is loaded at a time.

use crate::config::{Compute, Profile, local};
use serde::Serialize;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use transcribe_cpp::{
    Backend, BackendMask, DeviceType, Model, ModelOptions, RunOptions, Session, SessionOptions, devices, init_backends_default, init_backends_with,
};

type Done = Box<dyn FnOnce(Result<String, String>) + Send>;

enum Job {
    /// The language the user speaks.
    Speak(String),
    Prepare(Profile),
    Run(Profile, Vec<f32>, Done),
}

#[derive(Clone)]
pub struct Engine(Sender<Job>);

struct Loaded {
    profile: Profile,
    session: Session,
    language: Option<String>,
}

impl Engine {
    pub fn start(mut language: String) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut loaded: Option<Loaded> = None;
            for job in rx {
                match job {
                    Job::Speak(new) => {
                        language = new;
                        loaded = None;
                    }
                    Job::Prepare(profile) => {
                        if let Err(e) = ensure(&mut loaded, &profile, &language) {
                            eprintln!("model: {e}");
                        }
                    }
                    Job::Run(profile, pcm, done) => done(ensure(&mut loaded, &profile, &language).and_then(|l| l.run(&pcm))),
                }
            }
        });
        Self(tx)
    }

    pub fn speak(&self, language: &str) {
        let _ = self.0.send(Job::Speak(language.to_owned()));
    }

    /// Loads the model in advance, so that the first phrase does not wait.
    pub fn prepare(&self, profile: &Profile) {
        let _ = self.0.send(Job::Prepare(profile.clone()));
    }

    pub fn run(&self, profile: &Profile, pcm: Vec<f32>, done: impl FnOnce(Result<String, String>) + Send + 'static) {
        let _ = self.0.send(Job::Run(profile.clone(), pcm, Box::new(done)));
    }
}

#[derive(Debug, Serialize)]
pub struct Card {
    pub name: String,
    pub memory: u64,
}

/// What a model can run on here.
#[derive(Debug, Serialize)]
pub struct Computer {
    pub cpu: String,
    /// A real graphics card; the one inside a processor is slower than the processor itself.
    pub gpu: Option<Card>,
}

/// The engine looks for the devices once, and must not be asked for them at the same time.
fn ready() -> Result<(), String> {
    static READY: OnceLock<Result<(), String>> = OnceLock::new();
    READY
        .get_or_init(|| {
            let allowed = if graphics() {
                BackendMask::ALL
            } else {
                eprintln!("the graphics card is left alone, its driver does not work here");
                BackendMask::for_backend(Backend::Cpu)
            };
            init_backends_with(None::<&Path>, allowed).map_err(|e| e.to_string())
        })
        .clone()
}

pub const PROBE_FLAG: &str = "--graphics";
const PROBED: &str = "ok";
const VULKAN: &str = "vulkan-1.dll";

/// Whether the driver of the graphics card can be loaded. A broken one ends the program that loads it, without a word:
/// another process tries it first. Without it, the driver is never touched.
fn graphics() -> bool {
    // From the system folder only.
    if !crate::win::has_library(VULKAN) {
        return false;
    }
    // Still there: the program died while the card was at work. This time without it, the next time it is tried again.
    if std::fs::remove_file(trying()).is_ok() {
        return false;
    }
    crate::delivery::helper(PROBE_FLAG, &[], "").is_some_and(|said| said.trim() == PROBED)
}

/// There while a model is being tried on the graphics card.
fn trying() -> PathBuf {
    local().join("graphics.trying")
}

/// The app is about to end by itself: a model being loaded says nothing of the driver.
pub fn leave() {
    let _ = std::fs::remove_file(trying());
}

/// Body of the process that tries the driver.
pub fn probe_main() {
    crate::win::die_quietly();
    // Loaded from the system folder first, so that the engine does not look for it elsewhere.
    if crate::win::has_library(VULKAN) && init_backends_default().is_ok() {
        devices();
        // Drivers go on with their own work for a moment.
        std::thread::sleep(Duration::from_millis(200));
        println!("{PROBED}");
    }
}

pub fn computer() -> &'static Computer {
    static COMPUTER: OnceLock<Computer> = OnceLock::new();
    COMPUTER.get_or_init(|| {
        if let Err(e) = ready() {
            eprintln!("devices: {e}");
        }
        let all = devices();
        let find = |kind| all.iter().find(|d| d.device_type == kind);
        Computer {
            cpu: find(DeviceType::Cpu).map_or_else(|| crate::say!("Processor", "Processeur"), |d| d.description.trim().to_owned()),
            gpu: find(DeviceType::Gpu).map(|d| Card {
                name: d.description.trim().to_owned(),
                memory: d.memory_total,
            }),
        }
    })
}

/// Milliseconds each model took for the reference phrase, on each part of this PC.
pub fn speeds() -> BTreeMap<String, u32> {
    let read = std::fs::read(local().join("speeds.json")).ok();
    read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Another graphics card or processor makes the old measures useless.
pub fn speed_key(model: &Path, compute: Compute) -> String {
    let device = match (compute, &computer().gpu) {
        (Compute::Gpu, Some(card)) => &card.name,
        _ => &computer().cpu,
    };
    format!("{} / {device}", model.file_name().unwrap_or_default().to_string_lossy())
}

fn ensure<'a>(loaded: &'a mut Option<Loaded>, profile: &Profile, language: &str) -> Result<&'a mut Loaded, String> {
    if loaded.as_ref().is_none_or(|l| l.profile != *profile) {
        // Frees the memory of the previous model first: a game may need it.
        *loaded = None;
        *loaded = Some(Loaded::new(profile, language)?);
    }
    loaded.as_mut().ok_or_else(|| "no model".into())
}

/// Leaves its file behind only when the program dies.
struct Trying;

impl Trying {
    fn start() -> Self {
        let _ = std::fs::write(trying(), "");
        Self
    }
}

impl Drop for Trying {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(trying());
    }
}

impl Loaded {
    fn new(profile: &Profile, language: &str) -> Result<Self, String> {
        if !profile.model.is_file() {
            return Err(crate::say!(
                "no speech model is installed, choose one in the options",
                "aucun modèle vocal installé, choisis-en un dans les options"
            ));
        }
        let started = Instant::now();
        ready()?;
        let all = devices();
        let cpu = || all.iter().find(|d| d.device_type == DeviceType::Cpu);
        let device = match profile.compute {
            Compute::Gpu => all.iter().find(|d| d.device_type == DeviceType::Gpu).or_else(cpu),
            Compute::Cpu => cpu(),
        };
        let on_card = device.is_some_and(|d| d.device_type == DeviceType::Gpu);
        let _trying = on_card.then(Trying::start);
        let options = ModelOptions {
            device: device.cloned(),
            ..Default::default()
        };
        let model = Model::load_with(&profile.model, &options).map_err(|e| format!("{} : {e}", profile.model.display()))?;
        let known = model.capabilities().map_err(|e| e.to_string())?.languages;
        let session = model
            .session_with(&SessionOptions {
                n_threads: profile.threads,
                ..Default::default()
            })
            .map_err(|e| e.to_string())?;
        let mut new = Self {
            profile: profile.clone(),
            session,
            language: known.iter().any(|l| l == language).then(|| language.to_owned()),
        };
        eprintln!("model loaded in {} ms", started.elapsed().as_millis());
        // The first run on real speech also prepares the graphics card: silence leaves half of it for the first phrase.
        let phrase = crate::listen::read_wav(include_bytes!("warmup.wav")).ok_or("warmup.wav")?;
        new.run(&phrase)?;
        eprintln!(
            "model ready on {} in {} ms",
            device.map_or("?", |d| d.description.as_str()),
            started.elapsed().as_millis()
        );
        let mut speeds = speeds();
        if let Entry::Vacant(speed) = speeds.entry(speed_key(&profile.model, profile.compute)) {
            let started = Instant::now();
            new.run(&phrase)?;
            speed.insert(started.elapsed().as_millis() as u32);
            let saved = serde_json::to_vec_pretty(&speeds).map_err(|e| e.to_string())?;
            if let Err(e) = std::fs::write(local().join("speeds.json"), saved) {
                eprintln!("speeds: {e}");
            }
        }
        Ok(new)
    }

    fn run(&mut self, pcm: &[f32]) -> Result<String, String> {
        let options = RunOptions {
            language: self.language.clone(),
            ..Default::default()
        };
        self.session
            .run(pcm, &options)
            .map(|r| r.text.trim().to_owned())
            .map_err(|e| e.to_string())
    }
}
