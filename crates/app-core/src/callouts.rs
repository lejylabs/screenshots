//! Marks that explain a part of the image: speech balloons, enlarged details, placed images.
use crate::{FrameAnnotation, PixelRegion};
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

/// Filled body behind a label with a tail to what the label is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalloonAnnotation {
    pub area: PixelRegion,
    /// Space between the label and the edge of the body.
    pub padding: u32,
    pub tip: [u32; 2],
    pub color: u32,
}
impl BalloonAnnotation {
    /// Black or white, whichever is easier to read on `color`.
    pub fn ink(color: u32) -> u32 {
        let channel = |shift: u32| {
            let value = f64::from((color >> shift) & 255) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        let luminance = 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0);
        if luminance > 0.179 { 0 } else { 0xffffff }
    }

    /// Left, top, right and bottom of the body; it may reach past the image.
    pub fn body(&self) -> [f32; 4] {
        let padding = self.padding as f32;
        [
            self.area.x as f32 - padding,
            self.area.y as f32 - padding,
            (self.area.x + self.area.width) as f32 + padding,
            (self.area.y + self.area.height) as f32 + padding,
        ]
    }

    /// One closed outline, shared by the preview and the export.
    pub fn outline(&self) -> Vec<[f32; 2]> {
        const STEPS: usize = 6;
        let [left, top, right, bottom] = self.body();
        let (width, height) = (right - left, bottom - top);
        let radius = (self.padding as f32).min(width / 2.0).min(height / 2.0);
        let tip = self.tip.map(|value| value as f32 + 0.5);
        // The side the tip is furthest away from carries the tail.
        let away = [top - tip[1], tip[0] - right, tip[1] - bottom, left - tip[0]];
        let side = (0..4)
            .max_by(|a, b| away[*a].total_cmp(&away[*b]))
            .filter(|side| away[*side] > 0.0);
        // Clockwise from the end of the top left corner; each side is followed by its corner.
        let corners = [
            [right - radius, top + radius],
            [right - radius, bottom - radius],
            [left + radius, bottom - radius],
            [left + radius, top + radius],
        ];
        let mut points = Vec::with_capacity(4 * (STEPS + 1) + 3);
        for (index, center) in corners.into_iter().enumerate() {
            if side == Some(index) {
                let axis = index % 2;
                let (start, end) = if axis == 0 {
                    (left + radius, right - radius)
                } else {
                    (top + radius, bottom - radius)
                };
                let half = ((end - start) / 2.0).min(self.padding as f32 * 0.8).max(0.0);
                let middle = tip[axis].clamp(start + half, (end - half).max(start + half));
                let edge = [top, right, bottom, left][index];
                let forward = if index < 2 { half } else { -half };
                let at = |along: f32| if axis == 0 { [along, edge] } else { [edge, along] };
                points.extend([at(middle - forward), tip, at(middle + forward)]);
            }
            for step in 0..=STEPS {
                let angle = std::f32::consts::FRAC_PI_2
                    * (index as f32 - 1.0 + step as f32 / STEPS as f32);
                points.push([
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ]);
            }
        }
        points
    }

    pub(crate) fn paint(&self, layer: &mut tiny_skia::Pixmap, raster: PixelRegion) -> Result<()> {
        let mut builder = tiny_skia::PathBuilder::new();
        for (index, point) in self.outline().into_iter().enumerate() {
            let (x, y) = (point[0] - raster.x as f32, point[1] - raster.y as f32);
            if index == 0 {
                builder.move_to(x, y);
            } else {
                builder.line_to(x, y);
            }
        }
        builder.close();
        let path = builder.finish().context("Invalid balloon geometry")?;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(
            (self.color >> 16) as u8,
            (self.color >> 8) as u8,
            self.color as u8,
            255,
        );
        paint.anti_alias = true;
        layer.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
        Ok(())
    }

    pub(crate) fn validate(&self, image: [u32; 2]) -> Result<()> {
        ensure!(
            self.color <= 0xffffff
                && (1..=64).contains(&self.padding)
                && self.tip[0] < image[0]
                && self.tip[1] < image[1],
            "Invalid speech balloon"
        );
        Ok(())
    }
}

/// `source` shown again in `area`: enlarged, or as a copy without frames if `width` is 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LensAnnotation {
    pub source: PixelRegion,
    pub area: PixelRegion,
    pub color: u32,
    pub width: u8,
}
impl LensAnnotation {
    /// A copy at its own size next to `source`, where the image has room for it.
    pub fn copy(source: PixelRegion, image: [u32; 2]) -> Self {
        const GAP: u32 = 8;
        let mut area = source;
        if source.x + source.width + GAP + source.width <= image[0] {
            area.x += source.width + GAP;
        } else if source.x >= source.width + GAP {
            area.x -= source.width + GAP;
        } else if source.y + source.height + GAP + source.height <= image[1] {
            area.y += source.height + GAP;
        } else if source.y >= source.height + GAP {
            area.y -= source.height + GAP;
        } else {
            area.x = if source.x > 0 { 0 } else { image[0] - source.width };
            area.y = if source.y > 0 { 0 } else { image[1] - source.height };
        }
        Self { source, area, color: 0, width: 0 }
    }

    pub fn is_copy(&self) -> bool {
        self.width == 0
    }

    /// Around the center of `around`, moved or shrunk only as far as the image requires.
    pub fn placed(source: PixelRegion, around: PixelRegion, zoom: f32, image: [u32; 2]) -> PixelRegion {
        let zoom = zoom
            .min(image[0] as f32 / source.width as f32)
            .min(image[1] as f32 / source.height as f32);
        let size = [source.width, source.height]
            .map(|side| (side as f32 * zoom).round().max(1.0) as u32);
        let size = [size[0].min(image[0]), size[1].min(image[1])];
        let start = |origin: u32, extent: u32, size: u32, limit: u32| {
            (origin + extent / 2).saturating_sub(size / 2).min(limit - size)
        };
        PixelRegion {
            x: start(around.x, around.width, size[0], image[0]),
            y: start(around.y, around.height, size[1], image[1]),
            width: size[0],
            height: size[1],
        }
    }

    /// Outline of the original place, then of the enlarged view.
    pub fn frames(&self) -> [FrameAnnotation; 2] {
        [self.source, self.area].map(|area| FrameAnnotation {
            style: Default::default(),
            area,
            color: self.color,
            width: self.width,
            filled: false,
        })
    }
}

/// Another image placed on this one; undo and the preview share its pixels.
#[derive(Clone)]
pub struct PictureAnnotation {
    pub area: PixelRegion,
    pub pixels: Arc<image::RgbaImage>,
}

/// A smaller copy that keeps transparency clean.
pub fn scale_picture(
    pixels: &image::RgbaImage,
    size: [u32; 2],
    cancelled: impl Fn() -> bool,
) -> Result<image::RgbaImage> {
    crate::validate_image_size(size[0], size[1])?;
    let mut work = crate::image_cancel::ImageWork::new(&cancelled)?;
    let mut output = image::RgbaImage::new(size[0], size[1]);
    let area = PixelRegion {
        x: 0,
        y: 0,
        width: size[0],
        height: size[1],
    };
    paint_scaled(&mut output, area, area, pixels, &mut work)?;
    Ok(output)
}

/// Bilinear with averaging when shrinking, so placed text does not flicker into gaps.
pub(crate) fn paint_scaled(
    output: &mut image::RgbaImage,
    crop: PixelRegion,
    area: PixelRegion,
    pixels: &image::RgbaImage,
    work: &mut crate::image_cancel::ImageWork<'_, impl Fn() -> bool>,
) -> Result<()> {
    work.charge(4)?;
    let Some(visible) = area.intersection(crop) else {
        return Ok(());
    };
    let size = [pixels.width(), pixels.height()];
    let extent = [area.width, area.height];
    ensure!(!size.contains(&0) && !extent.contains(&0), "Invalid placed image");
    let ratio: [f32; 2] = std::array::from_fn(|axis| size[axis] as f32 / extent[axis] as f32);
    let taps = ratio.map(|ratio| (ratio.ceil() as u32).clamp(1, 8));
    for y in visible.y..visible.y + visible.height {
        for x in visible.x..visible.x + visible.width {
            let mut sum = [0.0f32; 4];
            for ty in 0..taps[1] {
                for tx in 0..taps[0] {
                    work.pixel()?;
                    let at: [f32; 2] = std::array::from_fn(|axis| {
                        let (value, tap) = if axis == 0 { (x - area.x, tx) } else { (y - area.y, ty) };
                        ((value as f32 + (tap as f32 + 0.5) / taps[axis] as f32) * ratio[axis] - 0.5)
                            .clamp(0.0, (size[axis] - 1) as f32)
                    });
                    let (left, top) = (at[0] as u32, at[1] as u32);
                    let (fx, fy) = (at[0] - left as f32, at[1] - top as f32);
                    let (right, bottom) = ((left + 1).min(size[0] - 1), (top + 1).min(size[1] - 1));
                    for (px, py, weight) in [
                        (left, top, (1.0 - fx) * (1.0 - fy)),
                        (right, top, fx * (1.0 - fy)),
                        (left, bottom, (1.0 - fx) * fy),
                        (right, bottom, fx * fy),
                    ] {
                        let pixel = pixels.get_pixel(px, py).0;
                        // Transparent pixels must not tint their neighbors.
                        let alpha = f32::from(pixel[3]) * weight;
                        for channel in 0..3 {
                            sum[channel] += f32::from(pixel[channel]) * alpha;
                        }
                        sum[3] += alpha;
                    }
                }
            }
            let alpha = (sum[3] / (taps[0] * taps[1]) as f32).round() as u32;
            if alpha == 0 {
                continue;
            }
            let color = (0..3).fold(0, |color, channel| {
                color << 8 | ((sum[channel] / sum[3]).round() as u32).min(255)
            });
            crate::text::blend_ink(
                output.get_pixel_mut(x - crop.x, y - crop.y),
                color,
                alpha.min(255),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DrawAnnotation;

    fn area(x: u32, y: u32, width: u32, height: u32) -> PixelRegion {
        PixelRegion { x, y, width, height }
    }
    /// Every pixel carries its own position.
    fn source() -> crate::CapturedImage {
        crate::CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 60,
            height: 40,
            pixels: Arc::new(image::RgbaImage::from_fn(60, 40, |x, y| {
                image::Rgba([x as u8 * 4, y as u8 * 6, 128, 255])
            })),
            png_path: "not-written.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        }
    }
    fn render(
        redactions: &[PixelRegion],
        crop: Option<PixelRegion>,
        marks: &[DrawAnnotation],
    ) -> Result<image::RgbaImage> {
        let output =
            crate::render_ordered_snapshot(&source(), redactions, crop, marks, &[], None, &[])?;
        Ok(output.pixels.as_ref().clone())
    }

    #[test]
    fn a_lens_never_shows_what_a_redaction_covers() -> Result<()> {
        let lens = DrawAnnotation::Lens(LensAnnotation {
            source: area(2, 2, 10, 10),
            area: area(30, 10, 20, 20),
            color: 0xff0000,
            width: 1,
        });
        let open = render(&[], None, std::slice::from_ref(&lens))?;
        assert!(open.get_pixel(40, 20).0[2] > 100);
        let covered = render(&[area(0, 0, 14, 14)], None, std::slice::from_ref(&lens))?;
        for y in 11..29 {
            for x in 31..49 {
                assert_eq!(covered.get_pixel(x, y).0, [0, 0, 0, 255], "{x} {y}");
            }
        }
        // The enlarged place may lie outside of what is exported.
        let crop = area(28, 8, 24, 24);
        let cropped = render(&[], Some(crop), std::slice::from_ref(&lens))?;
        for (x, y, pixel) in cropped.enumerate_pixels() {
            assert_eq!(pixel, open.get_pixel(x + crop.x, y + crop.y));
        }
        Ok(())
    }

    #[test]
    fn a_copy_repeats_its_place_without_a_frame_and_hides_what_is_covered() -> Result<()> {
        let copy = LensAnnotation::copy(area(2, 2, 10, 10), [60, 40]);
        assert_eq!(copy.area, area(20, 2, 10, 10));
        let mark = DrawAnnotation::Lens(copy);
        let open = render(&[], None, std::slice::from_ref(&mark))?;
        let before = source().pixels;
        for (x, y, pixel) in open.enumerate_pixels() {
            let inside = (20..30).contains(&x) && (2..12).contains(&y);
            assert_eq!(pixel, before.get_pixel(if inside { x - 18 } else { x }, y));
        }
        let covered = render(&[area(2, 2, 10, 10)], None, std::slice::from_ref(&mark))?;
        assert_eq!(covered.get_pixel(25, 7).0, [0, 0, 0, 255]);

        let place = |source| LensAnnotation::copy(source, [60, 40]).area;
        assert_eq!(place(area(45, 0, 10, 10)), area(27, 0, 10, 10));
        assert_eq!(place(area(0, 0, 50, 10)), area(0, 18, 50, 10));
        assert_eq!(place(area(0, 25, 50, 10)), area(0, 7, 50, 10));
        assert_eq!(place(area(0, 0, 60, 40)), area(0, 0, 60, 40));
        assert_eq!(place(area(5, 5, 50, 30)), area(0, 0, 50, 30));
        Ok(())
    }

    #[test]
    fn a_lens_grows_around_its_place_and_stays_inside() {
        let image = [100, 80];
        let place = |source, zoom| LensAnnotation::placed(source, source, zoom, image);
        assert_eq!(place(area(40, 30, 10, 10), 2.0), area(35, 25, 20, 20));
        assert_eq!(place(area(0, 0, 10, 10), 3.0), area(0, 0, 30, 30));
        assert_eq!(place(area(90, 70, 10, 10), 3.0), area(70, 50, 30, 30));
        assert_eq!(place(area(0, 0, 100, 80), 4.0), area(0, 0, 100, 80));
    }

    #[test]
    fn a_picture_keeps_transparency_and_clean_edges() -> Result<()> {
        let mut pixels = image::RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 0]));
        for y in 0..20 {
            for x in 10..20 {
                pixels.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let picture = DrawAnnotation::Picture(PictureAnnotation {
            area: area(10, 10, 10, 10),
            pixels: Arc::new(pixels),
        });
        let output = render(&[], None, std::slice::from_ref(&picture))?;
        assert_eq!(output.get_pixel(11, 15), source().pixels.get_pixel(11, 15));
        assert_eq!(output.get_pixel(18, 15).0, [255; 4]);
        let outside = DrawAnnotation::Picture(PictureAnnotation {
            area: area(55, 0, 10, 10),
            pixels: Arc::new(image::RgbaImage::new(4, 4)),
        });
        assert!(render(&[], None, &[outside]).is_err());
        Ok(())
    }

    #[test]
    fn a_balloon_points_at_its_tip_from_every_side() -> Result<()> {
        let mut balloon = BalloonAnnotation {
            area: area(25, 16, 12, 8),
            padding: 4,
            tip: [2, 2],
            color: 0x00ff00,
        };
        let text = crate::TextAnnotation {
            area: balloon.area,
            color: 0,
            width: 1,
            height: 1,
            mask: vec![0].into(),
        };
        for tip in [[31, 2], [57, 20], [31, 38], [2, 20]] {
            balloon.tip = tip;
            let mark = DrawAnnotation::Balloon(balloon, text.clone());
            let output = render(&[], None, &[mark])?;
            assert_eq!(output.get_pixel(31, 20).0, [0, 255, 0, 255]);
            let halfway = [(tip[0] + 31) / 2, (tip[1] + 20) / 2];
            assert_eq!(output.get_pixel(halfway[0], halfway[1]).0, [0, 255, 0, 255], "{tip:?}");
            assert_eq!(output.get_pixel(1, 1), source().pixels.get_pixel(1, 1));
        }
        balloon.tip = [30, 20];
        assert_eq!(balloon.outline().len(), 28);
        assert_eq!(BalloonAnnotation::ink(0xfacc15), 0);
        assert_eq!(BalloonAnnotation::ink(0x000000), 0xffffff);
        Ok(())
    }
}
