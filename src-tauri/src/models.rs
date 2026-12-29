//! The speech models the app proposes, which ones suit this PC, and their download. It is the only thing the app ever
//! fetches from the Internet, and only when the user asks for it.

use crate::config::{Compute, Profile, models};
use crate::engine::Computer;
use crate::lang::pick;
use crate::say;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// Sizes and errors (FLEURS) come from the model cards of transcribe.cpp, 7 December 2026. Pairs are in English, then in
/// French.
#[derive(Serialize)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub about: [&'static str; 2],
    pub languages: [&'static str; 2],
    pub licence: &'static str,
    /// Wrong words out of 100, in the language spoken.
    pub errors: [f32; 2],
    pub size: u64,
    #[serde(skip)]
    file: &'static str,
    /// Repository and exact version, so that the file can never change under the same address.
    #[serde(skip)]
    source: &'static str,
    #[serde(skip)]
    sha256: &'static str,
}

pub const CATALOG: [Model; 5] = [
    Model {
        id: "cohere",
        name: "Cohere Transcribe 2",
        about: ["The most accurate.", "Le plus juste."],
        languages: ["14 languages", "14 langues"],
        licence: "Cohere Labs, Apache 2.0",
        errors: [3.27, 3.68],
        size: 2_352_361_856,
        file: "cohere-transcribe-2.0-Q8_0.gguf",
        source: "cohere-transcribe-2.0-gguf/resolve/c5ee570b152bafdede71a08da15a10526d889209",
        sha256: "5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca",
    },
    Model {
        id: "parakeet",
        name: "Parakeet Ultra",
        about: ["Very fast, even on the processor.", "Très rapide, même sur le processeur."],
        languages: ["25 European languages", "25 langues d'Europe"],
        licence: "Moondream, CC BY 4.0",
        errors: [4.26, 4.66],
        size: 740_363_168,
        file: "parakeet-ultra-Q8_0.gguf",
        source: "parakeet-ultra-gguf/resolve/a1539be1b849ea7463b88343e5277b373d0c4ea9",
        sha256: "007a59761e9258779f189df396b50d12b83bb5b79e66df4b955c230d2f2a0a59",
    },
    Model {
        id: "nano",
        name: "Cohere Transcribe 2 Nano",
        about: [
            "The lightest, about as accurate as Parakeet.",
            "Le plus léger, à peu près aussi juste que Parakeet.",
        ],
        languages: ["14 languages", "14 langues"],
        licence: "Cohere Labs, Apache 2.0",
        errors: [4.05, 4.86],
        size: 527_797_280,
        file: "cohere-transcribe-2.0-nano-Q8_0.gguf",
        source: "cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11",
        sha256: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
    },
    Model {
        id: "gigaam",
        name: "GigaAM Multilingual",
        about: ["Accurate, but slower on the processor.", "Juste, mais plus lent sur le processeur."],
        languages: ["21 languages", "21 langues"],
        licence: "Sber, MIT",
        errors: [4.52, 4.36],
        size: 827_548_800,
        file: "gigaam-multilingual-v2-e2e-rnnt-Q8_0.gguf",
        source: "gigaam-multilingual-v2-e2e-rnnt-gguf/resolve/900498822f139362454a97a487a9e9778ca57b01",
        sha256: "7918692c4479aef98a73df426df7d0487919676880f5ce667d8c484413cfaf03",
    },
    Model {
        id: "whisper",
        name: "Whisper Turbo",
        about: [
            "For a language the others do not know. Slow without a graphics card.",
            "Pour une langue que les autres n'ont pas. Lent sans carte graphique.",
        ],
        languages: ["100 languages", "100 langues"],
        licence: "OpenAI, MIT",
        errors: [4.38, 5.51],
        size: 886_381_728,
        file: "whisper-large-v3-turbo-Q8_0.gguf",
        source: "whisper-large-v3-turbo-gguf/resolve/18ada752005f5fddef499256f9a458d0b37a203a",
        sha256: "257aa7ec9121c22c167d5e2c49e3e76b4ba0e6e27ebc13074eba0a80f8190220",
    },
];

pub fn find(id: &str) -> Option<&'static Model> {
    CATALOG.iter().find(|m| m.id == id)
}

impl Model {
    pub fn path(&self) -> PathBuf {
        models().join(self.file)
    }

    fn part(&self) -> PathBuf {
        models().join(format!("{}.part", self.file))
    }

    pub fn installed(&self) -> bool {
        size_of(&self.path()) == self.size
    }

    pub fn profile(&self, compute: Compute) -> Profile {
        Profile {
            model: self.path(),
            compute,
            threads: 0,
        }
    }

    pub fn remove(&self) -> Result<(), String> {
        std::fs::remove_file(self.path()).map_err(|e| say!("{} could not be removed: {e}", "{} n'a pas pu être retiré : {e}", self.name))
    }
}

fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

/// A choice of models that suits this PC.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    pub models: Vec<&'static str>,
    pub desk: Profile,
    pub game: Profile,
    pub why: &'static str,
}

/// The best plan first, then a lighter or a faster one.
pub fn plans(computer: &Computer) -> [Plan; 2] {
    // The biggest model takes 2.4 GB on the card, next to the screens and the other programs.
    const ROOM: u64 = 5_500_000_000;
    const LITTLE: u64 = 2_500_000_000;
    let plan = |desk: (&str, Compute), game: (&str, Compute), why| {
        let (a, b) = (
            find(desk.0).expect("a model of the catalog"),
            find(game.0).expect("a model of the catalog"),
        );
        Plan {
            models: if a.id == b.id { vec![a.id] } else { vec![a.id, b.id] },
            desk: a.profile(desk.1),
            game: b.profile(game.1),
            why,
        }
    };
    use Compute::{Cpu, Gpu};
    match computer.gpu.as_ref().map_or(0, |g| g.memory) {
        ROOM.. => [
            plan(
                ("cohere", Gpu),
                ("parakeet", Cpu),
                pick(
                    "Your graphics card runs the most accurate one. When an app is in full screen, Parakeet takes over on the processor and leaves it the graphics card.",
                    "Ta carte graphique fait tourner le plus juste. Quand une appli est en plein écran, Parakeet prend le relais sur le processeur et lui laisse la carte graphique.",
                ),
            ),
            plan(
                ("nano", Gpu),
                ("nano", Cpu),
                pick(
                    "A single model, much lighter, a little less accurate.",
                    "Un seul modèle, bien plus léger, un peu moins juste.",
                ),
            ),
        ],
        LITTLE.. => [
            plan(
                ("parakeet", Gpu),
                ("parakeet", Cpu),
                pick(
                    "Parakeet fits easily on your graphics card. When an app is in full screen, it moves to the processor.",
                    "Parakeet tient à l'aise sur ta carte graphique. Quand une appli est en plein écran, il passe sur le processeur.",
                ),
            ),
            plan(
                ("nano", Gpu),
                ("nano", Cpu),
                pick("Lighter, about as accurate.", "Plus léger, à peu près aussi juste."),
            ),
        ],
        _ => [
            plan(
                ("nano", Cpu),
                ("nano", Cpu),
                pick(
                    "Without a dedicated graphics card, Nano is the fastest, and about as accurate as Parakeet.",
                    "Sans carte graphique dédiée, le Nano est le plus rapide, et à peu près aussi juste que Parakeet.",
                ),
            ),
            plan(
                ("parakeet", Cpu),
                ("parakeet", Cpu),
                pick("A little slower, 25 European languages.", "Un peu plus lent, 25 langues d'Europe."),
            ),
        ],
    }
}

#[derive(Default)]
struct Download {
    child: Option<Child>,
    checking: bool,
    /// The user gave up.
    stopped: bool,
    error: Option<String>,
}

static DOWNLOADS: Mutex<BTreeMap<&'static str, Download>> = Mutex::new(BTreeMap::new());

fn downloads() -> MutexGuard<'static, BTreeMap<&'static str, Download>> {
    DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize)]
pub struct Progress {
    percent: u64,
    checking: bool,
    error: Option<String>,
}

pub fn progress() -> BTreeMap<&'static str, Progress> {
    let percent = |id| find(id).map_or(0, |m| size_of(&m.part()) * 100 / m.size);
    let make = |(id, d): (&&'static str, &Download)| {
        let progress = Progress {
            percent: percent(id),
            checking: d.checking,
            error: d.error.clone(),
        };
        (*id, progress)
    };
    downloads().iter().map(make).collect()
}

/// Starts in the background, or goes on from where it stopped. `done` is called once the model can be used.
pub fn download(model: &'static Model, done: impl FnOnce() + Send + 'static) -> Result<(), String> {
    std::fs::create_dir_all(models()).map_err(|e| e.to_string())?;
    let missing = model.size.saturating_sub(size_of(&model.part()));
    // Windows needs some room of its own.
    if crate::win::free_space(&models()).is_some_and(|free| free < missing + 1_000_000_000) {
        return Err(say!(
            "Not enough room on the disk for {}.",
            "Pas assez de place sur le disque pour {}.",
            model.name
        ));
    }
    let mut all = downloads();
    if model.installed() || all.get(model.id).is_some_and(|d| d.error.is_none()) {
        return Ok(());
    }
    all.insert(model.id, Download::default());
    drop(all);
    std::thread::spawn(move || {
        let result = fetch(model);
        let mut all = downloads();
        let stopped = all.get(model.id).is_some_and(|d| d.stopped);
        if stopped {
            let _ = std::fs::remove_file(model.part());
        }
        match result {
            Err(e) if !stopped => {
                eprintln!("download of {}: {e}", model.id);
                all.insert(
                    model.id,
                    Download {
                        error: Some(e),
                        ..Default::default()
                    },
                );
            }
            result => {
                all.remove(model.id);
                drop(all);
                if result.is_ok() {
                    done();
                }
            }
        }
    });
    Ok(())
}

pub fn stop(id: &str) {
    let mut all = downloads();
    if all.get(id).is_some_and(|d| d.error.is_some()) {
        all.remove(id);
        if let Some(model) = find(id) {
            let _ = std::fs::remove_file(model.part());
        }
    } else if let Some(download) = all.get_mut(id) {
        download.stopped = true;
        if let Some(child) = &mut download.child {
            let _ = child.kill();
        }
    }
}

/// The app closes: what is already there is kept for the next time.
pub fn pause_all() {
    for download in downloads().values_mut() {
        if let Some(child) = &mut download.child {
            let _ = child.kill();
        }
    }
}

fn fetch(model: &'static Model) -> Result<(), String> {
    let part = model.part();
    if size_of(&part) > model.size {
        std::fs::remove_file(&part).map_err(|e| e.to_string())?;
    }
    if size_of(&part) < model.size {
        curl(model, &part)?;
    }
    if let Some(download) = downloads().get_mut(model.id) {
        if download.stopped {
            return Err("stopped".into());
        }
        download.checking = true;
    }
    let right = size_of(&part) == model.size && hash(&part).map_err(|e| e.to_string())? == model.sha256;
    if downloads().get(model.id).is_none_or(|d| d.stopped) {
        return Err("stopped".into());
    }
    if !right {
        let _ = std::fs::remove_file(&part);
        return Err(say!(
            "The file received is not the right one, it was deleted.",
            "Le fichier reçu n'est pas le bon, il a été effacé."
        ));
    }
    std::fs::rename(&part, model.path()).map_err(|e| e.to_string())
}

/// The curl of Windows: it goes through the certificates and the updates of the system.
fn curl(model: &'static Model, part: &Path) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot")?;
    let child = Command::new(Path::new(&system).join("System32").join("curl.exe"))
        // First of all: ignores the settings file a user or a program may have left for curl.
        .arg("--disable")
        .args(["--fail", "--silent", "--location", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60"])
        .args(["--max-filesize", &model.size.to_string(), "--continue-at", "-", "--output"])
        .arg(part)
        .arg("--")
        .arg(format!("https://huggingface.co/handy-computer/{}/{}", model.source, model.file))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("curl : {e}"))?;
    if let Some(download) = downloads().get_mut(model.id) {
        download.child = Some(child);
    }
    let code = loop {
        std::thread::sleep(Duration::from_millis(200));
        let mut all = downloads();
        let download = all.get_mut(model.id).ok_or("stopped")?;
        if download.stopped
            && let Some(child) = &mut download.child
        {
            let _ = child.kill();
        }
        let status = download.child.as_mut().ok_or("stopped")?.try_wait().map_err(|e| e.to_string())?;
        if let Some(status) = status {
            download.child = None;
            break status.code().unwrap_or(-1);
        }
    };
    match code {
        0 => Ok(()),
        5..=7 => Err(say!("The site of the models cannot be reached.", "Pas de connexion au site des modèles.")),
        22 => Err(say!(
            "The site of the models refused the download.",
            "Le site des modèles a refusé le téléchargement."
        )),
        23 => Err(say!(
            "The file could not be written on the disk.",
            "Le fichier n'a pas pu être écrit sur le disque."
        )),
        code => Err(say!(
            "The download stopped (curl {code}).",
            "Le téléchargement s'est arrêté (curl {code})."
        )),
    }
}

fn hash(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0; 1 << 20];
    let mut hash = Sha256::new();
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect());
        }
        hash.update(&buffer[..read]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Card;

    #[test]
    fn the_advice_follows_the_graphics_card() {
        let best = |memory: Option<u64>| {
            let gpu = memory.map(|memory| Card { name: "x".into(), memory });
            let plan = plans(&Computer { cpu: "y".into(), gpu })[0].clone();
            (plan.models, plan.desk.compute, plan.game.compute)
        };
        assert_eq!(best(Some(16_000_000_000)), (vec!["cohere", "parakeet"], Compute::Gpu, Compute::Cpu));
        assert_eq!(best(Some(4_000_000_000)), (vec!["parakeet"], Compute::Gpu, Compute::Cpu));
        assert_eq!(best(Some(1_000_000_000)), (vec!["nano"], Compute::Cpu, Compute::Cpu));
        assert_eq!(best(None), (vec!["nano"], Compute::Cpu, Compute::Cpu));
    }

    #[test]
    fn every_source_is_an_exact_version_with_a_fingerprint() {
        for m in &CATALOG {
            let version = m.source.rsplit('/').next().unwrap();
            assert!(version.len() == 40 && m.sha256.len() == 64 && m.file.ends_with("-Q8_0.gguf"), "{}", m.id);
        }
    }

    /// Half a gigabyte: `LOCALAPPDATA=<empty folder> cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn a_download_that_was_cut_goes_on_and_is_checked() {
        let model = find("nano").unwrap();
        assert!(!model.installed(), "give an empty folder");
        let wait = |until: &dyn Fn() -> bool| {
            let started = std::time::Instant::now();
            while !until() {
                assert!(started.elapsed().as_secs() < 100, "too long");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let failed = || progress().get(model.id).is_some_and(|d| d.error.is_some());
        download(model, || ()).unwrap();
        wait(&|| size_of(&model.part()) > 20_000_000);
        pause_all();
        wait(&failed);
        let kept = size_of(&model.part());
        assert!(kept > 20_000_000 && kept < model.size, "{kept}");
        let (done, finished) = std::sync::mpsc::channel();
        download(model, move || done.send(()).unwrap()).unwrap();
        wait(&|| model.installed() || failed());
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!model.part().exists() && progress().is_empty());
        // The user gives up: nothing is left on the disk.
        let other = find("parakeet").unwrap();
        download(other, || ()).unwrap();
        wait(&|| size_of(&other.part()) > 1_000_000);
        stop(other.id);
        wait(&|| progress().is_empty());
        assert!(!other.part().exists() && !other.installed());
    }

    #[test]
    fn a_file_is_known_by_its_fingerprint() {
        let path = std::env::temp_dir().join(format!("saywhere-hash-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let found = hash(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(found, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
