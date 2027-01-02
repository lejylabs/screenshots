//! Names of the microphones and cameras, to choose one of them.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::CoTaskMemFree},
    core::{GUID, PWSTR},
};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RecordingDevices {
    pub microphones: Vec<crate::RecordingDevice>,
    pub cameras: Vec<crate::RecordingDevice>,
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Microphone,
    Camera,
}

/// Needs Media Foundation on this thread.
pub(crate) fn sources(kind: Kind) -> Result<Vec<IMFActivate>> {
    unsafe {
        let mut wanted = None;
        MFCreateAttributes(&mut wanted, 1)?;
        let wanted = wanted.context("Windows cannot list the devices")?;
        wanted.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            match kind {
                Kind::Microphone => &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_GUID,
                Kind::Camera => &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            },
        )?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&wanted, &mut list, &mut count)?;
        // Takes over every reference of the list, so all of them are released.
        let found = (0..count as usize).filter_map(|index| std::ptr::read(list.add(index)));
        let found = found.collect();
        CoTaskMemFree(Some(list.cast_const().cast()));
        Ok(found)
    }
}

fn text(device: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut value, mut length) = (PWSTR::null(), 0);
    // SAFETY: Windows allocates the text, which is copied and then released.
    unsafe {
        device.GetAllocatedString(key, &mut value, &mut length).ok()?;
        let text = value.to_string().ok();
        CoTaskMemFree(Some(value.as_ptr().cast_const().cast()));
        text
    }
}

pub(crate) fn id(device: &IMFActivate, kind: Kind) -> Option<String> {
    text(
        device,
        match kind {
            Kind::Microphone => &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_ENDPOINT_ID,
            Kind::Camera => &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
        },
    )
}

pub(crate) fn list() -> RecordingDevices {
    let list = |kind| {
        sources(kind)
            .unwrap_or_default()
            .iter()
            .filter_map(|device| {
                let name = text(device, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?;
                Some(crate::RecordingDevice { id: id(device, kind)?, name })
                    .filter(crate::RecordingDevice::is_valid)
            })
            .collect()
    };
    RecordingDevices { microphones: list(Kind::Microphone), cameras: list(Kind::Camera) }
}
