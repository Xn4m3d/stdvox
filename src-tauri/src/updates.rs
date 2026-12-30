//! Looks for a new version of Saywhere, and installs it only when the user says so. The installer is signed: one that was
//! not made with the key of the project is refused, wherever it comes from.

use crate::core::Event;
use crate::options::Settings;
use crate::{lang, say, sound};
use serde::Serialize;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::task::Poll;
use std::time::Duration;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Not at once: the PC may be starting.
const FIRST: Duration = Duration::from_secs(120);
const EVERY: Duration = Duration::from_secs(24 * 3600);
const LONGEST_DOWNLOAD: Duration = Duration::from_secs(20 * 60);
/// The installer weighs about 10 MB. It is held in memory until its signature is checked.
const HEAVIEST: u64 = 200_000_000;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Status {
    #[default]
    Unknown,
    Checking,
    /// This is the last version.
    Latest,
    Available {
        version: String,
        notes: String,
    },
    Downloading {
        percent: u8,
    },
    Failed {
        error: String,
    },
}

#[derive(Default)]
pub struct Updates(Mutex<(Status, Option<Update>)>);

impl Updates {
    fn lock(&self) -> MutexGuard<'_, (Status, Option<Update>)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The entry of the tray menu that opens the options once there is something to install.
pub struct Entry(pub MenuItem<tauri::Wry>);

pub fn entry_text(status: &Status) -> String {
    match status {
        Status::Available { version, .. } => say!("Install version {version}…", "Installer la version {version}…"),
        _ => lang::pick("Updates…", "Mises à jour…").into(),
    }
}

fn set(app: &AppHandle, status: Status) {
    let _ = app.state::<Entry>().0.set_text(entry_text(&status));
    app.state::<Updates>().lock().0 = status;
}

/// For the page, and for the menu when the language changes.
pub fn status(app: &AppHandle) -> Status {
    app.state::<Updates>().lock().0.clone()
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            if app.state::<Settings>().config().updates {
                tauri::async_runtime::block_on(look(&app, true));
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Nothing is said about a look the user did not ask for: a PC is often offline.
async fn look(app: &AppHandle, quietly: bool) {
    let before = {
        let state = app.state::<Updates>();
        let mut state = state.lock();
        if matches!(state.0, Status::Checking | Status::Downloading { .. }) {
            return;
        }
        std::mem::replace(&mut state.0, Status::Checking)
    };
    let found = match app.updater_builder().timeout(Duration::from_secs(30)).build() {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    match found {
        Ok(Some(update)) => {
            let status = Status::Available {
                version: update.version.clone(),
                notes: update.body.clone().unwrap_or_default(),
            };
            app.state::<Updates>().lock().1 = Some(update);
            if quietly && status != before {
                let Status::Available { version, .. } = &status else { return };
                app.state::<Settings>().send(Event::Notice(say!(
                    "Saywhere {version} is out. To install it: options, App.",
                    "Saywhere {version} est sorti. Pour l'installer : options, Application."
                )));
            }
            set(app, status);
        }
        Ok(None) => set(app, Status::Latest),
        Err(e) => {
            eprintln!("updates: {e}");
            set(
                app,
                if quietly {
                    before
                } else {
                    Status::Failed {
                        error: say!(
                            "The new versions could not be looked up.",
                            "Impossible de chercher les nouvelles versions."
                        ),
                    }
                },
            );
        }
    }
}

#[tauri::command(async)]
pub fn updates(app: AppHandle) -> Status {
    status(&app)
}

#[tauri::command]
pub async fn check_updates(app: AppHandle) -> Status {
    look(&app, false).await;
    status(&app)
}

/// Downloads, checks the signature, then lets the installer replace the app and start it again.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Status {
    let mut update = {
        let state = app.state::<Updates>();
        let mut state = state.lock();
        let ready = matches!(state.0, Status::Available { .. } | Status::Failed { .. });
        let Some(update) = state.1.clone().filter(|_| ready) else {
            return state.0.clone();
        };
        state.0 = Status::Downloading { percent: 0 };
        update
    };
    update.timeout = Some(LONGEST_DOWNLOAD);
    let done = AtomicU64::new(0);
    let progress = |size: usize, total: Option<u64>| {
        let done = done.fetch_add(size as u64, Relaxed) + size as u64;
        let percent = total.filter(|t| *t > 0).map_or(0, |t| (done * 100 / t).min(100) as u8);
        app.state::<Updates>().lock().0 = Status::Downloading { percent };
    };
    let mut download = std::pin::pin!(update.download(progress, || {}));
    let installer = std::future::poll_fn(|cx| {
        if done.load(Relaxed) > HEAVIEST {
            return Poll::Ready(Err("too heavy to be the installer".to_owned()));
        }
        download.as_mut().poll(cx).map_err(|e| e.to_string())
    })
    .await;
    let result = installer.and_then(|installer| {
        // The app ends in the next call: what it changed must be put back before.
        sound::restore();
        crate::models::pause_all();
        crate::engine::leave();
        update.install(installer).map_err(|e| e.to_string())
    });
    if let Err(e) = result {
        eprintln!("update: {e}");
        set(
            &app,
            Status::Failed {
                error: say!(
                    "The new version could not be installed. This one still works.",
                    "La nouvelle version n'a pas pu être installée. Celle-ci marche toujours."
                ),
            },
        );
    }
    status(&app)
}
