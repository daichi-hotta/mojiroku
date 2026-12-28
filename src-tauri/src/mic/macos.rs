//! The permission for the microphone and what CoreAudio says about it.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::{
    kAudioDevicePropertyTransportType, kAudioDeviceTransportTypeBluetooth,
    kAudioDeviceTransportTypeBluetoothLE, kAudioHardwarePropertyDefaultInputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertySelector,
};

/// Whether macOS lets mojiroku use the microphone. Without the permission a recording is silent and
/// no error says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    NotAskedYet,
    Denied,
}

pub fn access() -> Access {
    // SAFETY: a constant of AVFoundation, which every supported macOS has.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Access::Allowed;
    };
    // SAFETY: `audio` is a valid media type.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
        AVAuthorizationStatus::NotDetermined => Access::NotAskedYet,
        AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted => Access::Denied,
        _ => Access::Allowed,
    }
}

/// Shows the macOS dialog for the microphone, if the user has not answered it yet.
pub fn ask_for_access() {
    // SAFETY: as in `access`. The block takes the answer and does nothing with it.
    unsafe {
        if let Some(audio) = AVMediaTypeAudio {
            let answered = RcBlock::new(|_| {});
            AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &answered);
        }
    }
}

/// Whether the default microphone is part of Bluetooth headphones. They play music in a lower quality
/// while it is open.
pub fn is_bluetooth() -> bool {
    let system = kAudioObjectSystemObject as AudioObjectID;
    number(system, kAudioHardwarePropertyDefaultInputDevice)
        .and_then(|device| number(device, kAudioDevicePropertyTransportType))
        .is_some_and(|kind| {
            [
                kAudioDeviceTransportTypeBluetooth,
                kAudioDeviceTransportTypeBluetoothLE,
            ]
            .contains(&kind)
        })
}

/// A property of CoreAudio that is one number.
pub(crate) fn number(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<u32> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut number = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the pointers are valid during the call, and `size` is the room behind the last one.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut number).cast(),
        )
    };
    (status == 0).then_some(number)
}
