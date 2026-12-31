//! New images made from saved ones: another size, parts, differences and watermarks. Everything
//! runs on a worker with one image at a time; the source is never written.
use crate::{CaptureError, PixelRegion, image_cancel::ImageWork};
use anyhow::{Result, ensure};
use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// Another size, which may also be larger than the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSize {
    Percent(u32),
    Width(u32),
    Height(u32),
    Exact(u32, u32),
}

impl ImageSize {
    /// Keeps the proportions unless both sides are given; no side becomes shorter than a pixel.
    pub fn of(self, [width, height]: [u32; 2]) -> Result<[u32; 2], CaptureError> {
        crate::validate_image_size(width, height)?;
        let scale = |side: u32, to: u32, from: u32| {
            let scaled = (u64::from(side) * u64::from(to) + u64::from(from) / 2) / u64::from(from);
            u32::try_from(scaled.max(1)).map_err(|_| CaptureError::MemoryLimit)
        };
        let size = match self {
            Self::Percent(percent) => [scale(width, percent, 100)?, scale(height, percent, 100)?],
            Self::Width(to) => [to, scale(height, to, width)?],
            Self::Height(to) => [scale(width, to, height)?, to],
            Self::Exact(width, height) => [width, height],
        };
        crate::validate_image_size(size[0], size[1])?;
        Ok(size)
    }
}

/// Averages where the image becomes smaller and blends neighbors where it becomes larger.
pub fn resize_image(
    source: &RgbaImage,
    [width, height]: [u32; 2],
    cancelled: impl Fn() -> bool,
) -> Result<RgbaImage, CaptureError> {
    crate::validate_image_size(width, height)?;
    let smaller = (width.min(source.width()), height.min(source.height()));
    let reduced = (smaller != source.dimensions())
        .then(|| {
            let size = crate::ExportSize::Exact(smaller.0, smaller.1);
            crate::downscale_export_with_cancel(source, size, &cancelled)
        })
        .transpose()?;
    match reduced {
        Some(reduced) if smaller == (width, height) => Ok(reduced),
        Some(reduced) => enlarge(&reduced, width, height, &cancelled),
        None => enlarge(source, width, height, &cancelled),
    }
}

fn enlarge(
    source: &RgbaImage,
    width: u32,
    height: u32,
    cancelled: &impl Fn() -> bool,
) -> Result<RgbaImage, CaptureError> {
    let mut work = ImageWork::new(cancelled)?;
    // The two neighbors of an output pixel, and the share of the second in 256 parts.
    let place = |at: u32, from: u32, to: u32| {
        let center = (u64::from(at) * 2 + 1) * u64::from(from) * 128 / u64::from(to);
        let center = center.saturating_sub(128);
        let first = ((center / 256) as u32).min(from - 1);
        (first, (first + 1).min(from - 1), (center % 256) as u32)
    };
    let mut output = RgbaImage::new(width, height);
    for (y, row) in output.as_mut().chunks_exact_mut(width as usize * 4).enumerate() {
        let (top, bottom, down) = place(y as u32, source.height(), height);
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            work.pixel()?;
            let (left, right, across) = place(x as u32, source.width(), width);
            let mut sums = [0_u64; 4];
            for (x, y, share) in [
                (left, top, (256 - across) * (256 - down)),
                (right, top, across * (256 - down)),
                (left, bottom, (256 - across) * down),
                (right, bottom, across * down),
            ] {
                let color = source.get_pixel(x, y).0;
                // Transparent neighbors have no color of their own.
                let weight = u64::from(share) * u64::from(color[3]);
                for channel in 0..3 {
                    sums[channel] += u64::from(color[channel]) * weight;
                }
                sums[3] += weight;
            }
            for channel in 0..3 {
                let color = (sums[channel] + sums[3] / 2).checked_div(sums[3]);
                pixel[channel] = color.unwrap_or(0) as u8;
            }
            pixel[3] = ((sums[3] + 0x8000) >> 16) as u8;
        }
    }
    work.check()?;
    Ok(output)
}

/// For formats without transparency.
pub fn flatten_on_white(image: &mut RgbaImage) {
    for pixel in image.pixels_mut().filter(|pixel| pixel[3] < 255) {
        let alpha = u32::from(pixel[3]);
        for channel in 0..3 {
            let mixed = u32::from(pixel[channel]) * alpha + 255 * (255 - alpha);
            pixel[channel] = ((mixed + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
}

/// Most parts one image can be split into.
pub const MAX_IMAGE_PARTS: u32 = 64;

/// The parts row by row. What does not divide evenly is spread, so no pixel is lost.
pub fn image_parts([width, height]: [u32; 2], columns: u32, rows: u32) -> Result<Vec<PixelRegion>> {
    ensure!(
        columns > 0 && rows > 0 && columns.saturating_mul(rows) <= MAX_IMAGE_PARTS,
        "Choose 1–64 parts"
    );
    ensure!(columns * rows > 1, "Choose at least two parts");
    ensure!(columns <= width && rows <= height, "The image is too small for so many parts");
    let edge = |index: u32, count: u32, size: u32| {
        (u64::from(index) * u64::from(size) / u64::from(count)) as u32
    };
    Ok((0..rows)
        .flat_map(|row| (0..columns).map(move |column| (column, row)))
        .map(|(column, row)| {
            let (x, y) = (edge(column, columns, width), edge(row, rows, height));
            PixelRegion {
                x,
                y,
                width: edge(column + 1, columns, width) - x,
                height: edge(row + 1, rows, height) - y,
            }
        })
        .collect())
}

/// Two images on top of each other, with everything that changed in red.
pub struct ImageComparison {
    pub picture: RgbaImage,
    pub changed: u64,
    pub total: u64,
}

/// Smaller differences come from compression and cannot be seen.
const SAME_COLOR: u8 = 10;

/// Images of different sizes are compared from the upper left; what only one has counts as changed.
pub fn compare_images(
    first: RgbaImage,
    second: &RgbaImage,
    cancelled: impl Fn() -> bool,
) -> Result<ImageComparison> {
    let mut work = ImageWork::new(&cancelled)?;
    let width = first.width().max(second.width());
    let height = first.height().max(second.height());
    crate::validate_image_size(width, height)?;
    let same_size = first.dimensions() == (width, height);
    let mut changed = 0;
    let mut mark = |a: Option<[u8; 4]>, b: Option<[u8; 4]>| {
        let same = match (a, b) {
            (Some(a), Some(b)) => {
                (a[3] == 0 && b[3] == 0) || (0..4).all(|index| a[index].abs_diff(b[index]) <= SAME_COLOR)
            }
            (None, None) => true,
            _ => false,
        };
        if !same {
            changed += 1;
            return image::Rgba([225, 29, 72, 255]);
        }
        let [red, green, blue, alpha] = a.unwrap_or_default().map(u32::from);
        let light = (red * 299 + green * 587 + blue * 114) / 1000 * alpha / 255 + 255 - alpha;
        // Faded, so the red stands out.
        let light = (light * 2 / 5 + 153) as u8;
        image::Rgba([light, light, light, 255])
    };
    let picture = if same_size {
        // The usual case needs no third image.
        let mut picture = first;
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            work.pixel()?;
            *pixel = mark(Some(pixel.0), second.get_pixel_checked(x, y).map(|pixel| pixel.0));
        }
        picture
    } else {
        let mut picture = RgbaImage::new(width, height);
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            work.pixel()?;
            let at = |image: &RgbaImage| image.get_pixel_checked(x, y).map(|pixel| pixel.0);
            *pixel = mark(at(&first), at(second));
        }
        picture
    };
    work.check()?;
    Ok(ImageComparison { picture, changed, total: u64::from(width) * u64::from(height) })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkPlace {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    #[default]
    BottomRight,
    Everywhere,
}

impl WatermarkPlace {
    pub const ALL: [Self; 10] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
        Self::Everywhere,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top left",
            Self::Top => "Top",
            Self::TopRight => "Top right",
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
            Self::BottomLeft => "Bottom left",
            Self::Bottom => "Bottom",
            Self::BottomRight => "Bottom right",
            Self::Everywhere => "Everywhere",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkColor {
    #[default]
    White,
    Black,
    Gray,
    Red,
}

impl WatermarkColor {
    pub const ALL: [Self; 4] = [Self::White, Self::Black, Self::Gray, Self::Red];

    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Black => "Black",
            Self::Gray => "Gray",
            Self::Red => "Red",
        }
    }

    pub fn rgb(self) -> u32 {
        match self {
            Self::White => 0xffffff,
            Self::Black => 0,
            Self::Gray => 0x808080,
            Self::Red => 0xe11d48,
        }
    }
}

/// The last choices of the dialog. Sizes follow the image, so a preview shows the result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watermark {
    pub text: String,
    pub color: WatermarkColor,
    /// An image file that is used instead of the text while it is chosen.
    pub picture: String,
    pub use_picture: bool,
    pub place: WatermarkPlace,
    /// Height in percent of the shorter side of the image.
    pub size: u8,
    pub opacity: u8,
}

impl Default for Watermark {
    fn default() -> Self {
        Self {
            text: String::new(),
            color: WatermarkColor::default(),
            picture: String::new(),
            use_picture: false,
            place: WatermarkPlace::default(),
            size: 8,
            opacity: 50,
        }
    }
}

impl Watermark {
    pub const SIZES: [u8; 7] = [3, 5, 8, 12, 20, 35, 50];
    pub const OPACITIES: [u8; 4] = [25, 50, 75, 100];

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.text.len() <= 512
                && self.picture.len() <= 4096
                && !self.text.chars().chain(self.picture.chars()).any(char::is_control)
                && (1..=100).contains(&self.size)
                && (1..=100).contains(&self.opacity),
            "Invalid watermark"
        );
        Ok(())
    }

    /// Whether there is something to draw.
    pub fn ready(&self) -> bool {
        !if self.use_picture { &self.picture } else { &self.text }.trim().is_empty()
    }

    /// `stamp` makes the text or picture for a height in pixels; another height is adjusted.
    pub fn draw(
        &self,
        image: &mut RgbaImage,
        stamp: impl FnOnce(u32) -> Result<RgbaImage>,
        cancelled: impl Fn() -> bool,
    ) -> Result<()> {
        self.validate()?;
        let (width, height) = image.dimensions();
        let short = width.min(height);
        let margin = short / 40;
        let wanted = (short * u32::from(self.size)).div_ceil(100).max(1);
        let mut stamp = stamp(wanted)?;
        let room = [width - 2 * margin, height - 2 * margin];
        let mut size = ImageSize::Height(wanted).of([stamp.width(), stamp.height()])?;
        if size[0] > room[0] {
            size = ImageSize::Width(room[0]).of([stamp.width(), stamp.height()])?;
        }
        if stamp.dimensions() != (size[0], size[1]) {
            stamp = resize_image(&stamp, size, &cancelled)?;
        }
        for pixel in stamp.pixels_mut() {
            pixel[3] = ((u32::from(pixel[3]) * u32::from(self.opacity) + 50) / 100) as u8;
        }
        let end = [width - margin - size[0], height.saturating_sub(margin + size[1])];
        let middle = [(width - size[0]) / 2, height.saturating_sub(size[1]) / 2];
        use WatermarkPlace as Place;
        let x = match self.place {
            Place::TopLeft | Place::Left | Place::BottomLeft => margin,
            Place::Top | Place::Center | Place::Bottom => middle[0],
            _ => end[0],
        };
        let y = match self.place {
            Place::TopLeft | Place::Top | Place::TopRight => margin,
            Place::Left | Place::Center | Place::Right => middle[1],
            _ => end[1],
        };
        if self.place != Place::Everywhere {
            crate::composite_rgba_with_cancel(image, &stamp, x, y, &cancelled)?;
            return Ok(());
        }
        let step = [size[0] + size[1].max(margin) * 2, size[1] * 3];
        for (row, y) in (margin..height).step_by(step[1] as usize).enumerate() {
            let start = margin + if row % 2 == 1 { step[0] / 2 } else { 0 };
            for x in (start..width).step_by(step[0] as usize) {
                crate::composite_rgba_with_cancel(image, &stamp, x, y, &cancelled)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn sizes_keep_proportions_and_both_directions_keep_colors() -> Result<()> {
        assert_eq!(ImageSize::Percent(50).of([101, 40])?, [51, 20]);
        assert_eq!(ImageSize::Width(200).of([100, 40])?, [200, 80]);
        assert_eq!(ImageSize::Height(1).of([10, 4000])?, [1, 1]);
        assert!(ImageSize::Percent(0).of([10, 10])? == [1, 1]);
        assert!(ImageSize::Percent(4000).of([4000, 4000]).is_err());
        assert!(ImageSize::Exact(0, 5).of([10, 10]).is_err());

        let plain = RgbaImage::from_pixel(7, 5, Rgba([10, 120, 250, 255]));
        for size in [[3, 2], [21, 15], [3, 15], [21, 2], [7, 5]] {
            let resized = resize_image(&plain, size, || false)?;
            assert_eq!(resized.dimensions(), (size[0], size[1]));
            assert!(resized.pixels().all(|pixel| pixel.0 == [10, 120, 250, 255]), "{size:?}");
        }
        let edge = RgbaImage::from_fn(2, 1, |x, _| Rgba([200, 0, 0, if x == 0 { 255 } else { 0 }]));
        let wide = resize_image(&edge, [8, 1], || false)?;
        assert_eq!(wide.get_pixel(0, 0).0, [200, 0, 0, 255]);
        assert_eq!(wide.get_pixel(7, 0).0[3], 0);
        assert!(wide.pixels().all(|pixel| pixel[3] == 0 || pixel[0] == 200), "no dark fringe");
        assert!(resize_image(&plain, [70, 50], || true).is_err());
        Ok(())
    }

    #[test]
    fn parts_cover_the_image_once() -> Result<()> {
        let parts = image_parts([10, 7], 3, 2)?;
        assert_eq!(parts.len(), 6);
        assert_eq!(parts.iter().map(|part| part.width * part.height).sum::<u32>(), 70);
        assert_eq!((parts[5].x + parts[5].width, parts[5].y + parts[5].height), (10, 7));
        for (columns, rows) in [(0, 2), (1, 1), (65, 1), (9, 8), (11, 1), (u32::MAX, 2)] {
            assert!(image_parts([10, 100], columns, rows).is_err(), "{columns} × {rows}");
        }
        Ok(())
    }

    #[test]
    fn a_comparison_marks_what_can_be_seen() -> Result<()> {
        let first = RgbaImage::from_pixel(4, 4, Rgba([100, 100, 100, 255]));
        let mut second = first.clone();
        second.put_pixel(1, 1, Rgba([105, 100, 100, 255]));
        second.put_pixel(2, 2, Rgba([200, 100, 100, 255]));
        let result = compare_images(first.clone(), &second, || false)?;
        assert_eq!((result.changed, result.total), (1, 16));
        assert_eq!(result.picture.get_pixel(2, 2).0, [225, 29, 72, 255]);
        assert_ne!(result.picture.get_pixel(1, 1).0, [225, 29, 72, 255]);

        let wide = RgbaImage::from_pixel(6, 3, Rgba([100, 100, 100, 255]));
        let result = compare_images(first, &wide, || false)?;
        assert_eq!(result.picture.dimensions(), (6, 4));
        // Two columns only one image has, and a row only the other has; the corner has neither.
        assert_eq!(result.changed, 6 + 4);
        Ok(())
    }

    #[test]
    fn a_watermark_stays_inside_and_where_it_belongs() -> Result<()> {
        let mut mark = Watermark { use_picture: true, picture: "x".into(), ..Default::default() };
        assert!(mark.ready() && !Watermark::default().ready());
        mark.opacity = 100;
        let stamp = |_| Ok(RgbaImage::from_pixel(8, 4, Rgba([255, 0, 0, 255])));
        let red = |image: &RgbaImage| {
            let marked = image.enumerate_pixels().filter(|(.., pixel)| pixel[1] == 0);
            marked.map(|(x, y, _)| (x, y)).collect::<Vec<_>>()
        };
        let white = RgbaImage::from_pixel(200, 100, Rgba([255; 4]));
        let mut image = white.clone();
        mark.draw(&mut image, stamp, || false)?;
        let marked = red(&image);
        assert_eq!((marked.first(), marked.last()), (Some(&(182, 90)), Some(&(197, 97))));
        mark.place = WatermarkPlace::TopLeft;
        let mut image = white.clone();
        mark.draw(&mut image, stamp, || false)?;
        assert_eq!(red(&image).first(), Some(&(2, 2)));
        mark.place = WatermarkPlace::Everywhere;
        let mut image = white.clone();
        mark.draw(&mut image, stamp, || false)?;
        assert!(red(&image).len() > 8 * 16 * 8);

        // Everything still fits into thin and tiny images.
        for (width, height) in [(1, 1), (300, 2), (2, 300)] {
            for place in WatermarkPlace::ALL {
                let mut image = RgbaImage::new(width, height);
                let mark = Watermark { place, size: 50, ..mark.clone() };
                mark.draw(&mut image, stamp, || false)?;
            }
        }
        mark.opacity = 50;
        mark.place = WatermarkPlace::Center;
        let mut image = white;
        mark.draw(&mut image, stamp, || false)?;
        assert_eq!(image.get_pixel(100, 50).0, [255, 127, 127, 255]);
        assert!(Watermark { size: 0, ..mark }.validate().is_err());
        Ok(())
    }

    #[test]
    fn transparency_becomes_white() {
        let mut image = RgbaImage::from_fn(3, 1, |x, _| Rgba([0, 0, 0, [0, 128, 255][x as usize]]));
        flatten_on_white(&mut image);
        assert_eq!(image.get_pixel(0, 0).0, [255; 4]);
        assert_eq!(image.get_pixel(1, 0).0, [127, 127, 127, 255]);
        assert_eq!(image.get_pixel(2, 0).0, [0, 0, 0, 255]);
    }
}
