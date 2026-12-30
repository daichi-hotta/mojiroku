//! The permission for the microphone and what Windows says about it.

use windows::core::{w, HSTRING};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_EnumeratorName;
use windows::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_SUCCESS};
use windows::Win32::Media::Audio::{eCapture, eConsole, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    STGM_READ,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};

/// Whether Windows lets mojiroku use the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    /// Only macOS has a question that the user has not answered yet.
    #[allow(dead_code)]
    NotAskedYet,
    Denied,
}

/// Where Windows keeps the switches of its privacy settings.
const SWITCHES: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

/// Looks at the switches for the whole PC, for the user, and for this app. A switch that is not there
/// counts as on.
pub fn access() -> Access {
    let app = match package_family() {
        Some(family) => format!(r"{SWITCHES}\{family}"),
        None => format!(r"{SWITCHES}\NonPackaged"),
    };
    let is_off = is_off(HKEY_LOCAL_MACHINE, SWITCHES)
        || is_off(HKEY_CURRENT_USER, SWITCHES)
        || is_off(HKEY_CURRENT_USER, &app);
    match is_off {
        true => Access::Denied,
        false => Access::Allowed,
    }
}

/// Windows has no question for a desktop app.
pub fn ask_for_access() {}

fn is_off(root: HKEY, path: &str) -> bool {
    let mut value = [0_u16; 16];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: `size` names the room in `value`, in bytes.
    let read = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            w!("Value"),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    read == ERROR_SUCCESS && String::from_utf16_lossy(&value).trim_end_matches('\0') == "Deny"
}

/// The name of the app in Windows, if it comes from the Store (ADR-0087).
fn package_family() -> Option<String> {
    let mut length = 0;
    // SAFETY: with a length of 0 Windows only writes the length that it needs.
    if unsafe { GetCurrentPackageFamilyName(&mut length, None) } == APPMODEL_ERROR_NO_PACKAGE {
        return None;
    }
    let mut name = vec![0_u16; length as usize];
    let room = windows::core::PWSTR(name.as_mut_ptr());
    // SAFETY: `name` has as much room as Windows asked for.
    let read = unsafe { GetCurrentPackageFamilyName(&mut length, Some(room)) };
    (read == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&name).replace('\0', ""))
}

/// Whether the default microphone is part of Bluetooth headphones. They play music in a lower quality
/// while it is open.
pub fn is_bluetooth() -> bool {
    // SAFETY: COM is there for the calls inside, and is given back as often as it was taken. It may be
    // there in another way already, which is fine too.
    unsafe {
        let is_ours = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let connection = connection();
        if is_ours {
            CoUninitialize();
        }
        // "BTHENUM", "BTHHFENUM" and "BTHLEDevice".
        connection.is_ok_and(|name| name.starts_with("BTH"))
    }
}

/// How the default microphone is connected, in the words of Windows.
unsafe fn connection() -> windows::core::Result<String> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let microphone = devices.GetDefaultAudioEndpoint(eCapture, eConsole)?;
    let properties = microphone.OpenPropertyStore(STGM_READ)?;
    Ok(properties
        .GetValue(&PKEY_Device_EnumeratorName)?
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_switch_is_on() {
        assert!(!is_off(HKEY_CURRENT_USER, r"Software\mojiroku\no such key"));
        assert_eq!(package_family(), None);
    }
}
