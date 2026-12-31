//! Several images in one: side by side or one below the other.
use anyhow::{Context as _, Result, ensure};
use image::RgbaImage;
use std::path::Path;

/// Most images in one picture.
pub const MAX_COMBINED_IMAGES: usize = 16;

/// Reads the files in this order; smaller images keep their size and stay at the top left.
/// Call on a worker. Inputs and result together stay within twice the limit for one image.
pub fn combine_image_files(paths: &[impl AsRef<Path>], horizontal: bool) -> Result<RgbaImage> {
    ensure!(
        (2..=MAX_COMBINED_IMAGES).contains(&paths.len()),
        "Choose 2–16 images"
    );
    let mut sources = Vec::with_capacity(paths.len());
    let (mut width, mut height) = (0_u32, 0_u32);
    let mut remaining = crate::MAX_CAPTURE_BYTES;
    for path in paths {
        let source = crate::load_editor_image_with_limit(path.as_ref(), remaining)?;
        remaining -= u64::try_from(source.as_raw().len())?;
        if horizontal {
            width = width
                .checked_add(source.width())
                .context("Combined width overflow")?;
            height = height.max(source.height());
        } else {
            width = width.max(source.width());
            height = height
                .checked_add(source.height())
                .context("Combined height overflow")?;
        }
        crate::validate_image_size(width, height)?;
        sources.push(source);
    }
    let mut output = RgbaImage::new(width, height);
    let (mut x, mut y) = (0, 0);
    // Every source is released as soon as it is copied.
    for source in sources {
        copy_at(&mut output, &source, x, y);
        if horizontal {
            x += source.width();
        } else {
            y += source.height();
        }
    }
    Ok(output)
}

fn copy_at(destination: &mut RgbaImage, source: &RgbaImage, x: u32, y: u32) {
    let destination_stride = destination.width() as usize * 4;
    let source_stride = source.width() as usize * 4;
    let destination: &mut [u8] = destination.as_mut();
    for (row, pixels) in source.as_raw().chunks_exact(source_stride).enumerate() {
        let start = (y as usize + row) * destination_stride + x as usize * 4;
        destination[start..start + source_stride].copy_from_slice(pixels);
    }
}
