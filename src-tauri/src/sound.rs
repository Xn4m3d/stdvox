//! Lowers what this PC plays while the user speaks, and puts it back exactly as it was.

use crate::config::{Sound, local};
use crate::microphones::{bus, is_fake};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::core::HSTRING;

/// What is left of the volume when it is only lowered.
const LOWERED: f32 = 0.2;

/// One output of this PC that was changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Changed {
    id: String,
    /// The volume before and the one that was set; none when it was muted.
    level: Option<(f32, f32)>,
}

/// Windows answers in a few milliseconds, but a dictation must not wait for a slow driver: this has its own thread.
pub fn start() -> Sender<Sound> {
    let (tx, rx) = channel::<Sound>();
    std::thread::spawn(move || {
        // The app may have been stopped in the middle of a dictation.
        restore();
        while let Ok(mut wanted) = rx.recv() {
            // Only the last wish matters.
            while let Ok(newer) = rx.try_recv() {
                wanted = newer;
            }
            restore();
            if wanted != Sound::Same
                && let Err(e) = lower(wanted)
            {
                eprintln!("sound: {e}");
            }
        }
    });
    tx
}

/// Kept on the disk: whatever happens to the app, the sound comes back when it starts again.
fn memory() -> PathBuf {
    local().join("sound.json")
}

fn outputs() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: COM calls without pointers of ours.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
    }
}

fn volume(all: &IMMDeviceEnumerator, id: &str) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: an unknown device makes the calls return an error.
    unsafe { all.GetDevice(&HSTRING::from(id))?.Activate(CLSCTX_ALL, None) }
}

/// A mixer such as Sonar adds outputs that all end in a real one: lowering both would lower twice.
fn chosen(all: Vec<(String, bool)>) -> Vec<String> {
    let real = all.iter().any(|(_, fake)| !fake);
    all.into_iter().filter(|(_, fake)| !(real && *fake)).map(|(id, _)| id).collect()
}

fn active(all: &IMMDeviceEnumerator) -> windows::core::Result<Vec<(String, bool)>> {
    // SAFETY: the names are copied before the memory Windows gave for them is freed.
    unsafe {
        let list = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?)
            .map(|i| {
                let name = list.Item(i)?.GetId()?;
                let id = name.to_string();
                CoTaskMemFree(Some(name.0 as *const _));
                let id = id?;
                let fake = bus(&id).is_some_and(|bus| is_fake(&bus));
                Ok((id, fake))
            })
            .collect()
    }
}

fn lower(how: Sound) -> Result<(), String> {
    let all = outputs().map_err(|e| e.to_string())?;
    let mut todo = Vec::new();
    for id in chosen(active(&all).map_err(|e| e.to_string())?) {
        let Ok(volume) = volume(&all, &id) else { continue };
        // SAFETY: COM calls on an object owned here.
        let state = unsafe { (volume.GetMute(), volume.GetMasterVolumeLevelScalar()) };
        let (Ok(muted), Ok(level)) = state else { continue };
        if muted.as_bool() || level <= 0.0 {
            continue;
        }
        let level = (how == Sound::Lower).then_some((level, level * LOWERED));
        todo.push((volume, Changed { id, level }));
    }
    if todo.is_empty() {
        return Ok(());
    }
    // Written first: nothing is touched that could not be put back.
    let changed: Vec<_> = todo.iter().map(|(_, c)| c).collect();
    let bytes = serde_json::to_vec(&changed).map_err(|e| e.to_string())?;
    std::fs::write(memory(), bytes).map_err(|e| e.to_string())?;
    for (volume, changed) in &todo {
        // SAFETY: as above.
        let done = unsafe {
            match changed.level {
                Some((_, low)) => volume.SetMasterVolumeLevelScalar(low, std::ptr::null()),
                None => volume.SetMute(true, std::ptr::null()),
            }
        };
        if let Err(e) = done {
            eprintln!("sound: {e}");
        }
    }
    Ok(())
}

/// Leaves alone what the user has changed in the meantime.
pub fn restore() {
    let Ok(bytes) = std::fs::read(memory()) else { return };
    let changed: Vec<Changed> = serde_json::from_slice(&bytes).unwrap_or_default();
    let all = match outputs() {
        Ok(all) => all,
        Err(e) => return eprintln!("sound: {e}"),
    };
    let mut missing = Vec::new();
    for output in changed {
        let Ok(volume) = volume(&all, &output.id) else {
            missing.push(output);
            continue;
        };
        // SAFETY: COM calls on an object owned here.
        let done = unsafe {
            match output.level {
                Some((before, low)) => match volume.GetMasterVolumeLevelScalar() {
                    Ok(now) if (now - low).abs() < 0.02 => volume.SetMasterVolumeLevelScalar(before, std::ptr::null()),
                    other => other.map(drop),
                },
                None => volume.SetMute(false, std::ptr::null()),
            }
        };
        if let Err(e) = done {
            eprintln!("sound: {e}");
            missing.push(output);
        }
    }
    // A headset that was switched off meanwhile gets its sound back next time.
    let kept = if missing.is_empty() {
        std::fs::remove_file(memory())
    } else {
        std::fs::write(memory(), serde_json::to_vec(&missing).unwrap_or_default())
    };
    if let Err(e) = kept {
        eprintln!("sound: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_made_by_programs_are_left_alone_unless_there_is_nothing_else() {
        let make = |list: &[(&str, bool)]| chosen(list.iter().map(|(id, fake)| (id.to_string(), *fake)).collect());
        assert_eq!(make(&[("sonar", true), ("headset", false), ("screen", false)]), ["headset", "screen"]);
        assert_eq!(make(&[("remote", true)]), ["remote"]);
        assert!(make(&[]).is_empty());
    }

    /// Changes the volume of this PC for an instant.
    #[test]
    #[ignore = "changes the real volume"]
    fn the_sound_comes_back_as_it_was() {
        let all = outputs().unwrap();
        let state = || -> Vec<(bool, f32)> {
            let ids = active(&all).unwrap();
            let read = |(id, _): (String, bool)| unsafe {
                let v = volume(&all, &id).unwrap();
                (v.GetMute().unwrap().as_bool(), v.GetMasterVolumeLevelScalar().unwrap())
            };
            ids.into_iter().map(read).collect()
        };
        restore();
        let before = state();
        for how in [Sound::Lower, Sound::Mute] {
            let started = std::time::Instant::now();
            lower(how).unwrap();
            let (took, during) = (started.elapsed().as_millis(), state());
            restore();
            println!("{how:?}: {took} ms, {before:?} -> {during:?} -> {:?}", state());
            assert!(before != during && !memory().exists());
            assert!(before.iter().zip(state()).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 0.005));
        }
    }
}
