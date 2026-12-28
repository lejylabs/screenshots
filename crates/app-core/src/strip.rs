//! Remove one full-width row band or full-height column band from RGBA pixels.

use crate::CaptureError;
use image::RgbaImage;

/// Remove columns when `vertical` is true, otherwise rows, without resampling retained pixels.
pub fn remove_image_strip(
    source: &RgbaImage,
    vertical: bool,
    start: u32,
    length: u32,
) -> Result<RgbaImage, CaptureError> {
    remove_image_strip_with_cancel(source, vertical, start, length, || false)
}

pub fn remove_image_strip_with_cancel(
    source: &RgbaImage,
    vertical: bool,
    start: u32,
    length: u32,
    cancelled: impl Fn() -> bool,
) -> Result<RgbaImage, CaptureError> {
    let mut work = crate::image_cancel::ImageWork::new(&cancelled)?;
    let (width, height) = source.dimensions();
    crate::validate_image_size(width, height)?;
    if source.as_raw().len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(CaptureError::Backend(
            "Strip source backing does not match its dimensions".into(),
        ));
    }
    let axis = if vertical { width } else { height };
    let end = start
        .checked_add(length)
        .filter(|end| length > 0 && start < axis && *end <= axis && length < axis)
        .ok_or_else(|| {
            CaptureError::Backend(
                "Strip must be nonempty, within the image, and leave at least one row or column"
                    .into(),
            )
        })?;
    let output_width = if vertical { width - length } else { width };
    let output_height = if vertical { height } else { height - length };
    crate::validate_image_size(output_width, output_height)?;
    let mut output = RgbaImage::new(output_width, output_height);
    let input = source.as_raw();
    let destination = output.as_mut();
    let source_row = width as usize * 4;
    if vertical {
        let output_row = output_width as usize * 4;
        let left = start as usize * 4;
        let right = end as usize * 4;
        for row in 0..height as usize {
            let input = &input[row * source_row..(row + 1) * source_row];
            let output = &mut destination[row * output_row..(row + 1) * output_row];
            work.copy(&mut output[..left], &input[..left])?;
            work.copy(&mut output[left..], &input[right..])?;
        }
    } else {
        let top = start as usize * source_row;
        let bottom = end as usize * source_row;
        work.copy(&mut destination[..top], &input[..top])?;
        work.copy(&mut destination[top..], &input[bottom..])?;
    }
    work.check()?;
    Ok(output)
}

/// A band across the whole image that the finished picture leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageCut {
    /// Columns instead of rows.
    pub vertical: bool,
    pub start: u32,
    pub length: u32,
}

/// What the cuts leave of one axis of `area`, as start and length inside it.
fn kept(area: crate::PixelRegion, vertical: bool, cuts: &[ImageCut]) -> Vec<(u32, u32)> {
    let (origin, extent) = if vertical {
        (area.x, area.width)
    } else {
        (area.y, area.height)
    };
    let mut bands: Vec<(u32, u32)> = cuts
        .iter()
        .filter(|cut| cut.vertical == vertical)
        .map(|cut| {
            let at = |value: u32| value.saturating_sub(origin).min(extent);
            (at(cut.start), at(cut.start.saturating_add(cut.length)))
        })
        .collect();
    bands.sort_unstable();
    let (mut parts, mut from) = (Vec::new(), 0);
    for (start, end) in bands.into_iter().chain([(extent, extent)]) {
        if start > from {
            parts.push((from, start - from));
        }
        from = from.max(end);
    }
    parts
}

/// False when nothing would be left of `area`.
pub fn cuts_leave_something(area: crate::PixelRegion, cuts: &[ImageCut]) -> bool {
    [false, true].iter().all(|vertical| !kept(area, *vertical, cuts).is_empty())
}

/// Leaves out all cuts at once. `image` shows `area`, in which the cuts are counted.
pub fn remove_image_cuts(
    image: &RgbaImage,
    area: crate::PixelRegion,
    cuts: &[ImageCut],
) -> Result<RgbaImage, CaptureError> {
    let (rows, columns) = (kept(area, false, cuts), kept(area, true, cuts));
    let sum = |parts: &[(u32, u32)]| parts.iter().map(|(_, length)| length).sum::<u32>();
    let (width, height) = (sum(&columns), sum(&rows));
    if image.dimensions() != (area.width, area.height) || width == 0 || height == 0 {
        return Err(CaptureError::Backend("The cuts leave nothing of the image".into()));
    }
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    let stride = area.width as usize * 4;
    for y in rows.iter().flat_map(|(start, length)| *start..start + length) {
        let row = &image.as_raw()[y as usize * stride..][..stride];
        for (start, length) in &columns {
            data.extend_from_slice(&row[*start as usize * 4..][..*length as usize * 4]);
        }
    }
    RgbaImage::from_raw(width, height, data)
        .ok_or_else(|| CaptureError::Backend("The cut image is incomplete".into()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn overlapping_cuts_on_both_axes_join_the_rest_exactly() {
        let area = crate::PixelRegion { x: 10, y: 20, width: 8, height: 6 };
        let image = RgbaImage::from_fn(8, 6, |x, y| Rgba([x as u8, y as u8, 3, 255]));
        let cut = |vertical, start, length| ImageCut { vertical, start, length };
        // Columns 2..5, rows 0..1 and a cut that lies outside.
        let cuts = [cut(true, 12, 2), cut(true, 13, 2), cut(false, 0, 21), cut(false, 90, 5)];
        let left = remove_image_cuts(&image, area, &cuts).unwrap();
        assert_eq!(left.dimensions(), (5, 5));
        let columns = [0, 1, 5, 6, 7];
        for (x, y, pixel) in left.enumerate_pixels() {
            assert_eq!(pixel.0, [columns[x as usize], y as u8 + 1, 3, 255]);
        }
        assert!(cuts_leave_something(area, &cuts));
        let all = [cut(false, 20, 4), cut(false, 23, 9)];
        assert!(!cuts_leave_something(area, &all));
        assert!(remove_image_cuts(&image, area, &all).is_err());
    }

    use super::*;
    use image::Rgba;

    fn pixels() -> RgbaImage {
        RgbaImage::from_fn(3, 4, |x, y| {
            Rgba([
                10 + x as u8,
                30 + y as u8,
                (x + y * 3) as u8,
                [0, 128, 255][x as usize],
            ])
        })
    }

    #[test]
    fn column_removal_preserves_exact_retained_pixels_and_source() {
        let source = pixels();
        let original = source.clone();
        for (start, length) in [(0, 1), (1, 1), (2, 1), (0, 2), (1, 2)] {
            let output = remove_image_strip(&source, true, start, length).unwrap();
            assert_eq!(output.dimensions(), (3 - length, 4));
            for y in 0..4 {
                for x in 0..3 - length {
                    let original_x = if x < start { x } else { x + length };
                    assert_eq!(output.get_pixel(x, y), source.get_pixel(original_x, y));
                }
            }
        }
        assert_eq!(source, original);
    }

    #[test]
    fn row_removal_preserves_exact_retained_pixels_and_source() {
        let source = pixels();
        let original = source.clone();
        for (start, length) in [(0, 1), (1, 2), (3, 1), (0, 3), (1, 3)] {
            let output = remove_image_strip(&source, false, start, length).unwrap();
            assert_eq!(output.dimensions(), (3, 4 - length));
            for y in 0..4 - length {
                let original_y = if y < start { y } else { y + length };
                for x in 0..3 {
                    assert_eq!(output.get_pixel(x, y), source.get_pixel(x, original_y));
                }
            }
        }
        assert_eq!(source, original);
    }

    #[test]
    fn invalid_strips_or_backings_fail_before_allocating_an_output() {
        let source = pixels();
        for vertical in [false, true] {
            let axis = if vertical {
                source.width()
            } else {
                source.height()
            };
            for (start, length) in [
                (0, 0),
                (axis, 1),
                (0, axis),
                (1, axis),
                (u32::MAX, 2),
                (2, u32::MAX),
            ] {
                assert!(remove_image_strip(&source, vertical, start, length).is_err());
            }
        }
        assert!(remove_image_strip(&RgbaImage::new(0, 1), true, 0, 1).is_err());
        let extra = RgbaImage::from_raw(1, 2, vec![0; 12]).unwrap();
        assert!(remove_image_strip(&extra, false, 0, 1).is_err());
    }
}
