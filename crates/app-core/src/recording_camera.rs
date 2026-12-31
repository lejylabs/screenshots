//! The camera picture in a corner of a recording.
//! The camera runs only while a recording that asked for it is open.

use crate::ScreenCorner;
use anyhow::{Context, Result, ensure};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Media::MediaFoundation::*,
    System::Com::CoTaskMemFree,
};

struct Picture {
    width: usize,
    height: usize,
    /// Blue, green, red and an unused byte, top row first.
    pixels: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Picture>>,
    failed: Mutex<Option<String>>,
    stop: AtomicBool,
}

pub(crate) struct Camera {
    shared: Arc<Shared>,
    corner: ScreenCorner,
}

impl Camera {
    /// Waits for the first picture; `ended` stops waiting.
    pub(crate) fn open(
        area: (u32, u32),
        corner: ScreenCorner,
        ended: &dyn Fn() -> bool,
    ) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let camera = Self { shared: shared.clone(), corner };
        // A quarter of the width, but never most of a small area.
        let most = ((area.0 / 4).clamp(64, 480) as usize, (area.1 / 3).max(48) as usize);
        std::thread::Builder::new()
            .name("recording-camera".into())
            .spawn(move || {
                if let Err(error) = run(&shared, most) {
                    *shared.failed.lock().unwrap() = Some(format!("{error:#}"));
                }
            })?;
        let started = Instant::now();
        while camera.shared.latest.lock().unwrap().is_none() && !ended() {
            if let Some(error) = camera.shared.failed.lock().unwrap().take() {
                anyhow::bail!(error);
            }
            ensure!(started.elapsed() < Duration::from_secs(8), "The camera did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(camera)
    }

    /// Draws the latest picture; when the camera fails later, the last one stays.
    pub(crate) fn draw(&self, target: &mut [u8], width: usize) {
        self.place((width, target.len() / (width * 4)), |left, top, picture, pixels| {
            for (y, row) in pixels.chunks(picture * 4).enumerate() {
                target[((top + y) * width + left) * 4..][..row.len()].copy_from_slice(row);
            }
        });
    }

    /// Calls `draw` with left, top, width and the pixels, unless the area is too small.
    pub(crate) fn place(
        &self,
        area: (usize, usize),
        draw: impl FnOnce(usize, usize, usize, &[u8]),
    ) {
        if let Some(picture) = &*self.shared.latest.lock().unwrap()
            && let Some((left, top)) = place(picture, area, self.corner)
        {
            draw(left, top, picture.width, &picture.pixels);
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // The thread notices with its next picture; waiting here could hang with the driver.
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn place(
    picture: &Picture,
    (width, height): (usize, usize),
    corner: ScreenCorner,
) -> Option<(usize, usize)> {
    const MARGIN: usize = 12;
    let right = width.checked_sub(picture.width + MARGIN)?;
    let bottom = height.checked_sub(picture.height + MARGIN)?;
    let (left, top) = (right.min(MARGIN), bottom.min(MARGIN));
    Some(match corner {
        ScreenCorner::BottomRight => (right, bottom),
        ScreenCorner::BottomLeft => (left, bottom),
        ScreenCorner::TopRight => (right, top),
        ScreenCorner::TopLeft => (left, top),
    })
}

/// Nearest pixels are enough for a small moving picture.
fn reduce(data: &[u8], stride: i32, (width, height): (usize, usize), most: (usize, usize)) -> Option<Picture> {
    let step = stride.unsigned_abs() as usize;
    if step < width * 4 || data.len() < step * height || width == 0 || height == 0 {
        return None;
    }
    let scale = (most.0 as f32 / width as f32).min(most.1 as f32 / height as f32).min(1.);
    let small = |length: usize| ((length as f32 * scale) as usize).max(1);
    let (small_width, small_height) = (small(width), small(height));
    let mut pixels = Vec::with_capacity(small_width * small_height * 4);
    for y in 0..small_height {
        let row = y * height / small_height;
        let row = if stride < 0 { height - 1 - row } else { row };
        for x in 0..small_width {
            pixels.extend_from_slice(&data[row * step + x * width / small_width * 4..][..4]);
        }
    }
    Some(Picture { width: small_width, height: small_height, pixels })
}

fn run(shared: &Shared, most: (usize, usize)) -> Result<()> {
    ensure!(crate::screen_recording::system_library("mf.dll"), "Windows has no camera support here");
    let _media = crate::screen_recording::Media::start()?;
    unsafe {
        let source = first_camera()?;
        let result = read(&source, shared, most);
        let _ = source.Shutdown();
        result
    }
}

unsafe fn first_camera() -> Result<IMFMediaSource> {
    unsafe {
        let mut wanted = None;
        MFCreateAttributes(&mut wanted, 1)?;
        let wanted = wanted.context("Windows cannot open the camera")?;
        wanted.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&wanted, &mut list, &mut count)?;
        let mut first = None;
        for index in 0..count as usize {
            // Takes over every reference of the list, so all of them are released.
            let camera = std::ptr::read(list.add(index));
            first = first.or(camera);
        }
        CoTaskMemFree(Some(list.cast_const().cast()));
        first
            .context("No camera was found")?
            .ActivateObject()
            .context("The camera is in use or blocked in the Windows privacy settings")
    }
}

unsafe fn read(source: &IMFMediaSource, shared: &Shared, most: (usize, usize)) -> Result<()> {
    unsafe {
        let mut options = None;
        MFCreateAttributes(&mut options, 1)?;
        let options = options.context("Windows cannot open the camera")?;
        options.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromMediaSource(source, &options)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        // The smallest useful size costs the least to convert.
        let mut size = None;
        for index in 0..256 {
            let Ok(kind) = reader.GetNativeMediaType(stream, index) else {
                break;
            };
            let found = kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or_default();
            let (width, height) = (found >> 32, found & 0xffff_ffff);
            if width >= 480 && size.is_none_or(|(least, _)| width * height < least) {
                size = Some((width * height, found));
            }
        }
        let choose = |size: Option<u64>| -> Result<()> {
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            if let Some(size) = size {
                kind.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            }
            Ok(reader.SetCurrentMediaType(stream, None, &kind)?)
        };
        choose(size.map(|(_, size)| size))
            .or_else(|_| choose(None))
            .context("The camera format is not supported")?;
        let actual = reader.GetCurrentMediaType(stream)?;
        let size = actual.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let size = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        let stride = actual
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map_or(size.0 as i32 * 4, |stride| stride as i32);
        while !shared.stop.load(Ordering::Relaxed) {
            let (mut flags, mut sample) = (0, None);
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer: IMFMediaBuffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut filled) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut filled))?;
                let picture = reduce(
                    std::slice::from_raw_parts(data, filled as usize),
                    stride,
                    size,
                    most,
                );
                buffer.Unlock()?;
                if picture.is_some() {
                    *shared.latest.lock().unwrap() = picture;
                }
            }
            ensure!(
                flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 == 0,
                "The camera stopped"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_picture_is_reduced_upright_and_stays_inside() {
        // Two rows of four pixels, stored from below.
        let data: Vec<u8> = [[2u8; 16], [1; 16]].concat();
        let picture = reduce(&data, -16, (4, 2), (2, 2)).unwrap();
        assert_eq!((picture.width, picture.height, picture.pixels[0]), (2, 1, 1));
        assert!(place(&picture, (5, 5), ScreenCorner::BottomRight).is_none());
        assert_eq!(place(&picture, (40, 30), ScreenCorner::TopLeft), Some((12, 12)));
        assert_eq!(place(&picture, (40, 30), ScreenCorner::TopRight), Some((26, 12)));
        assert_eq!(place(&picture, (40, 30), ScreenCorner::BottomLeft), Some((12, 17)));
        let mut target = vec![0; 40 * 30 * 4];
        let camera = Camera {
            shared: Arc::new(Shared { latest: Mutex::new(Some(picture)), ..Default::default() }),
            corner: ScreenCorner::BottomRight,
        };
        camera.draw(&mut target, 40);
        assert_eq!(target[((30 - 12 - 1) * 40 + 40 - 12 - 2) * 4], 1);
        assert_eq!(target.iter().filter(|byte| **byte == 1).count(), 8);
        assert!(reduce(&data, 8, (4, 2), (2, 2)).is_none());
    }
}
