//! Which microphone to listen to. A program such as a noise filter adds a fake one and makes it the default of Windows;
//! what it cuts is lost for the dictation, so a real one is preferred unless the user chooses otherwise.

use handy_recorder::{InputDevice, list_input_devices};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ};
use windows::core::{GUID, HSTRING};

#[derive(Clone, Debug, PartialEq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
    /// The default one of Windows.
    pub default: bool,
    /// Made by a program, with no hardware of its own.
    pub fake: bool,
}

/// Does not open any of them.
pub fn list() -> Vec<Microphone> {
    let devices = list_input_devices().unwrap_or_else(|e| {
        eprintln!("microphones: {e}");
        Vec::new()
    });
    let make = |d: InputDevice| Microphone {
        fake: bus(&d.id).is_some_and(|bus| is_fake(&bus)),
        id: d.id,
        name: d.name,
        default: d.is_default,
    };
    devices.into_iter().map(make).collect()
}

/// The one the user chose, if it is plugged in. Otherwise a real one, the default of Windows if possible.
pub fn pick<'a>(choice: &str, all: &'a [Microphone]) -> Option<&'a Microphone> {
    let real = || all.iter().filter(|m| !m.fake);
    all.iter()
        .find(|m| !choice.is_empty() && m.id == choice)
        .or_else(|| real().find(|m| m.default))
        .or_else(|| real().next())
        .or_else(|| all.iter().find(|m| m.default))
}

/// Windows hangs the devices that only exist in software on its root.
pub fn is_fake(bus: &str) -> bool {
    ["ROOT", "SWD"].iter().any(|b| bus.eq_ignore_ascii_case(b))
}

/// What the device is connected through: USB, HDAUDIO, BTHENUM...
pub fn bus(id: &str) -> Option<String> {
    const ENUMERATOR_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 24,
    };
    // The recorder puts the name of the audio system before the id of Windows.
    let id = HSTRING::from(&id[id.find('{')?..]);
    // SAFETY: COM calls on objects owned here; an unknown device makes them return an error.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let properties = devices.GetDevice(&id).ok()?.OpenPropertyStore(STGM_READ).ok()?;
        Some(properties.GetValue(&ENUMERATOR_NAME).ok()?.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_microphone_comes_before_a_fake_default_unless_chosen() {
        let make = |id: &str, default, fake| Microphone {
            id: id.into(),
            name: id.into(),
            default,
            fake,
        };
        let all = [
            make("steam", false, true),
            make("sonar", true, true),
            make("headset", false, false),
            make("webcam", false, false),
        ];
        let picked = |choice: &str, all: &[Microphone]| pick(choice, all).map(|m| m.id.clone());
        assert_eq!(picked("", &all).as_deref(), Some("headset"));
        assert_eq!(picked("sonar", &all).as_deref(), Some("sonar"));
        assert_eq!(picked("unplugged", &all).as_deref(), Some("headset"));
        assert_eq!(picked("", &all[..2]).as_deref(), Some("sonar"));
        assert_eq!(picked("", &[]), None);
        let desk = [make("headset", false, false), make("webcam", true, false)];
        assert_eq!(picked("", &desk).as_deref(), Some("webcam"));
        assert!(is_fake("ROOT") && !is_fake("USB") && !is_fake("BTHHFENUM"));
    }
}
