//! Which apps have a microphone open, from the list of audio processes of macOS 14.2 and later.
//! Reading the list needs no permission. Before 14.2 it is empty.

use std::mem::size_of;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2_core_audio::{
    kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject, kAudioProcessPropertyBundleID,
    kAudioProcessPropertyIsRunningInput, AudioObjectGetPropertyData,
    AudioObjectGetPropertyDataSize, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertySelector,
};
use objc2_foundation::NSString;

use crate::mic::number;

pub(super) fn bundle_ids() -> Vec<String> {
    processes()
        .into_iter()
        .filter(|process| number(*process, kAudioProcessPropertyIsRunningInput) == Some(1))
        .filter_map(bundle_id)
        .collect()
}

fn address(selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

fn processes() -> Vec<AudioObjectID> {
    let system = kAudioObjectSystemObject as AudioObjectID;
    let address = address(kAudioHardwarePropertyProcessObjectList);
    let mut size = 0_u32;
    // SAFETY: the pointers are valid during the call.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            system,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
        )
    };
    let mut list: Vec<AudioObjectID> = vec![0; size as usize / size_of::<AudioObjectID>()];
    let Some(room) = NonNull::new(list.as_mut_ptr()).filter(|_| status == 0 && !list.is_empty())
    else {
        return Vec::new();
    };
    // SAFETY: `size` is the room in `list`. If processes ended meanwhile, it becomes smaller.
    let status = unsafe {
        AudioObjectGetPropertyData(
            system,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            room.cast(),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    list.truncate(size as usize / size_of::<AudioObjectID>());
    list
}

fn bundle_id(process: AudioObjectID) -> Option<String> {
    let address = address(kAudioProcessPropertyBundleID);
    let mut text: *mut NSString = std::ptr::null_mut();
    let mut size = size_of::<*mut NSString>() as u32;
    // SAFETY: the property is one CFString, which is an NSString too. `text` has room for the pointer.
    let status = unsafe {
        AudioObjectGetPropertyData(
            process,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut text).cast(),
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: null or a string that the caller of this property has to release.
    unsafe { Retained::from_raw(text) }.map(|text| text.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// Prints what one look costs. It runs every ten seconds as long as the switch is on (#3).
    #[test]
    fn looking_is_cheap() {
        let start = std::time::Instant::now();
        for _ in 0..100 {
            bundle_ids();
        }
        let each = start.elapsed() / 100;
        // Not `println!`, which the log of a passing test leaves out.
        let _ = writeln!(
            std::io::stderr(),
            "one look at the audio processes: {each:?}, {} of them",
            processes().len()
        );
        assert!(each < std::time::Duration::from_millis(100));
    }
}
