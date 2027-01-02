//! A small picture and the length of a recording for the library.

use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{fs::File, io::BufReader, path::Path, time::Duration};

/// Call on a worker. `width` and `height` are the recorded size.
pub fn load_recording_preview(
    path: &Path,
    width: u32,
    height: u32,
    cancelled: impl Fn() -> bool,
) -> Result<(RgbaImage, Duration)> {
    ensure!(!cancelled(), "Preview canceled");
    let is = |kind: &str| {
        path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(kind))
    };
    let (picture, length) = if is("m4a") {
        (sound_picture(), sound_length(path)?)
    } else if is("gif") {
        gif_preview(path, &cancelled)?
    } else {
        video_preview(path, width, height)?
    };
    let small = crate::history_thumbnail::history_thumbnail_rgba(&picture, cancelled)?;
    Ok((small, length))
}

/// Bars like the ones sound programs draw; the same for every recording.
fn sound_picture() -> RgbaImage {
    const HEIGHTS: [u32; 15] = [14, 30, 52, 24, 70, 96, 60, 120, 78, 44, 88, 58, 26, 40, 16];
    RgbaImage::from_fn(320, 200, |x, y| {
        let bar = x.checked_sub(40).map(|x| ((x / 16) as usize, x % 16));
        let lit = bar.is_some_and(|(index, inside)| {
            inside < 8 && HEIGHTS.get(index).is_some_and(|height| y.abs_diff(100) <= height / 2)
        });
        image::Rgba(if lit { [150, 156, 168, 255] } else { [38, 41, 48, 255] })
    })
}

#[cfg(target_os = "windows")]
fn sound_length(path: &Path) -> Result<Duration> {
    crate::recording_edit::sound_length(path)
}

#[cfg(not(target_os = "windows"))]
fn sound_length(_: &Path) -> Result<Duration> {
    anyhow::bail!("Sound previews need Windows")
}

#[cfg(target_os = "windows")]
fn video_preview(path: &Path, width: u32, height: u32) -> Result<(RgbaImage, Duration)> {
    crate::recording_edit::video_picture(path, (width, height), Duration::ZERO)
}

#[cfg(not(target_os = "windows"))]
fn video_preview(_: &Path, _: u32, _: u32) -> Result<(RgbaImage, Duration)> {
    anyhow::bail!("Video previews need Windows")
}

fn gif_preview(path: &Path, cancelled: &impl Fn() -> bool) -> Result<(RgbaImage, Duration)> {
    let open = |skip: bool| -> Result<_> {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        options.skip_frame_decoding(skip);
        Ok(options.read_info(BufReader::new(File::open(path)?))?)
    };
    let mut decoder = open(false)?;
    let (width, height) = (u32::from(decoder.width()), u32::from(decoder.height()));
    crate::validate_image_size(width, height)?;
    let mut picture = RgbaImage::new(width, height);
    let frame = decoder.read_next_frame()?.context("The GIF has no picture")?;
    let part = RgbaImage::from_raw(
        frame.width.into(),
        frame.height.into(),
        frame.buffer.to_vec(),
    )
    .context("The GIF picture is incomplete")?;
    image::imageops::replace(&mut picture, &part, frame.left.into(), frame.top.into());
    drop(decoder);
    // Later pictures only count with their time; their pixels are not decoded.
    let mut frames = open(true)?;
    let mut hundredths = 0;
    while let Some(frame) = frames.next_frame_info()? {
        ensure!(!cancelled(), "Preview canceled");
        hundredths += u64::from(frame.delay);
    }
    Ok((picture, Duration::from_millis(hundredths * 10)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gif_shows_its_first_picture_and_whole_length() -> Result<()> {
        let path = std::env::temp_dir().join(format!("preview-{}.gif", uuid::Uuid::new_v4()));
        let mut gif = gif::Encoder::new(File::create(&path)?, 80, 60, &[])?;
        for (color, delay) in [([200, 0, 0], 150), ([0, 0, 200], 250)] {
            let mut frame = gif::Frame::from_rgb(80, 60, &color.repeat(80 * 60));
            frame.delay = delay;
            gif.write_frame(&frame)?;
        }
        drop(gif);
        let (picture, length) = load_recording_preview(&path, 80, 60, || false)?;
        assert_eq!(length, Duration::from_secs(4));
        assert_eq!(picture.get_pixel(5, 5).0, [200, 0, 0, 255]);
        assert!(load_recording_preview(&path, 80, 60, || true).is_err());
        std::fs::write(&path, b"GIF89a")?;
        assert!(load_recording_preview(&path, 80, 60, || false).is_err());
        std::fs::remove_file(path)?;
        Ok(())
    }
}
