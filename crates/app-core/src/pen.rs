use crate::PixelRegion;
use anyhow::{Result, ensure};
use std::sync::Arc;

pub const MAX_PEN_POINTS: usize = 1024;
pub const MAX_DOCUMENT_PEN_POINTS: usize = 8192;
/// The eraser is a wide stroke in the color of the background.
pub const MAX_PEN_WIDTH: u8 = 64;

#[derive(Clone)]
pub struct PenAnnotation {
    pub area: PixelRegion,
    pub original_size: [u32; 2],
    pub points: Arc<[[u32; 2]]>,
    pub color: u32,
    pub width: u8,
    pub style: crate::MarkStyle,
}
impl PenAnnotation {
    pub fn from_trace(trace: &[[u32; 2]], color: u32) -> Option<Self> {
        if trace.is_empty()
            || trace.len() > MAX_PEN_POINTS
            || color > 0xffffff
            || trace.windows(2).any(|pair| pair[0] == pair[1])
        {
            return None;
        }
        let min = [
            trace.iter().map(|p| p[0]).min()?,
            trace.iter().map(|p| p[1]).min()?,
        ];
        let size = [
            trace
                .iter()
                .map(|p| p[0])
                .max()?
                .checked_sub(min[0])?
                .checked_add(1)?,
            trace
                .iter()
                .map(|p| p[1])
                .max()?
                .checked_sub(min[1])?
                .checked_add(1)?,
        ];
        Some(Self {
            area: PixelRegion {
                x: min[0],
                y: min[1],
                width: size[0],
                height: size[1],
            },
            original_size: size,
            points: trace
                .iter()
                .map(|p| [p[0] - min[0], p[1] - min[1]])
                .collect::<Vec<_>>()
                .into(),
            color,
            width: 3,
            style: Default::default(),
        })
    }
    /// Wide strokes would show the edges between their points.
    pub fn round(&self) -> bool {
        self.width > 12
    }
    /// Shared source-pixel centerline. Resizing changes geometry and retains the chosen ink width.
    pub fn positions(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.points.iter().map(|point| {
            [
                self.area.x as f32
                    + (point[0] as f32 + 0.5) * self.area.width as f32
                        / self.original_size[0] as f32,
                self.area.y as f32
                    + (point[1] as f32 + 0.5) * self.area.height as f32
                        / self.original_size[1] as f32,
            ]
        })
    }
    pub fn distance(&self, point: [f32; 2]) -> f32 {
        let mut positions = self.positions();
        let Some(mut previous) = positions.next() else {
            return f32::INFINITY;
        };
        if self.points.len() == 1 {
            return (point[0] - previous[0])
                .abs()
                .max((point[1] - previous[1]).abs());
        }
        let mut distance = (point[0] - previous[0]).hypot(point[1] - previous[1]);
        for next in positions {
            let delta = [next[0] - previous[0], next[1] - previous[1]];
            let length = delta[0] * delta[0] + delta[1] * delta[1];
            let ratio = if length > 0.0 {
                (((point[0] - previous[0]) * delta[0] + (point[1] - previous[1]) * delta[1])
                    / length)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            distance = distance.min(
                (point[0] - previous[0] - ratio * delta[0])
                    .hypot(point[1] - previous[1] - ratio * delta[1]),
            );
            previous = next;
        }
        distance
    }
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.color <= 0xffffff
                && (1..=MAX_PEN_WIDTH).contains(&self.width)
                && !self.points.is_empty()
                && self.points.len() <= MAX_PEN_POINTS
                && !self.original_size.contains(&0)
                && self
                    .points
                    .iter()
                    .all(|p| p[0] < self.original_size[0] && p[1] < self.original_size[1])
                && self.points.windows(2).all(|pair| pair[0] != pair[1]),
            "Invalid pen stroke"
        );
        Ok(())
    }
    pub(crate) fn paint(&self, layer: &mut tiny_skia::Pixmap, crop: PixelRegion) -> Result<()> {
        if let Some((color, distance)) = self.style.shadow(self.width) {
            self.paint_ink(layer, crop, color, distance)?;
        }
        self.paint_ink(layer, crop, self.color << 8 | 0xff, 0.0)
    }
    fn paint_ink(
        &self,
        layer: &mut tiny_skia::Pixmap,
        crop: PixelRegion,
        color: u32,
        distance: f32,
    ) -> Result<()> {
        let [red, green, blue, alpha] = color.to_be_bytes();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(red, green, blue, alpha);
        paint.anti_alias = true;
        let offset = [crop.x as f32 - distance, crop.y as f32 - distance];
        let mut positions = self.positions();
        let first = positions.next().unwrap();
        let width = f32::from(self.width);
        if self.points.len() == 1 {
            let rect = tiny_skia::Rect::from_xywh(
                first[0] - offset[0] - width / 2.0,
                first[1] - offset[1] - width / 2.0,
                width,
                width,
            )
            .unwrap();
            layer.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
        } else {
            let mut path = tiny_skia::PathBuilder::new();
            path.move_to(first[0] - offset[0], first[1] - offset[1]);
            for point in positions {
                path.line_to(point[0] - offset[0], point[1] - offset[1]);
            }
            let path = path
                .finish()
                .ok_or_else(|| anyhow::anyhow!("Invalid pen path"))?;
            let mut stroke = tiny_skia::Stroke {
                width,
                miter_limit: 1.0,
                dash: crate::mark_style::stroke_dash(self.style.line.dash(self.width)),
                ..Default::default()
            };
            if self.round() {
                stroke.line_cap = tiny_skia::LineCap::Round;
                stroke.line_join = tiny_skia::LineJoin::Round;
            }
            layer.stroke_path(
                &path,
                &paint,
                &stroke,
                tiny_skia::Transform::identity(),
                None,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_eraser_is_round_and_covers_its_whole_width() -> Result<()> {
        let source = source(100, 80);
        let mut pen = PenAnnotation::from_trace(&[[30, 40], [70, 40]], 0x22c55e).unwrap();
        pen.width = MAX_PEN_WIDTH;
        let draw = crate::DrawAnnotation::Pen(pen.clone());
        let draw = std::slice::from_ref(&draw);
        let output = crate::render_ordered_snapshot(&source, &[], None, draw, &[], None, &[])?;
        for at in [[50, 10], [50, 70], [3, 40], [96, 40]] {
            assert_eq!(output.pixels.get_pixel(at[0], at[1]).0, [34, 197, 94, 255]);
        }
        assert_eq!(output.pixels.get_pixel(2, 12), source.pixels.get_pixel(2, 12));
        pen.width += 1;
        assert!(pen.validate().is_err());
        Ok(())
    }
    #[test]
    fn widths_cover_lines_dots_and_crop_without_modifying_source() -> Result<()> {
        let source = source(64, 48);
        let crop = PixelRegion {
            x: 12,
            y: 12,
            width: 24,
            height: 8,
        };
        for width in [1, 3, 6, 12] {
            for trace in [&[[8, 16], [48, 16]][..], &[[24, 16]][..], &[[0, 0]][..]] {
                let mut pen = PenAnnotation::from_trace(trace, 0xef4444).unwrap();
                pen.width = width;
                let draw = crate::DrawAnnotation::Pen(pen);
                let render = |crop| {
                    crate::render_ordered_snapshot(
                        &source,
                        &[],
                        crop,
                        std::slice::from_ref(&draw),
                        &[],
                        None,
                        &[],
                    )
                };
                let full = render(None)?;
                let clipped = render(Some(crop))?;
                assert_eq!(
                    clipped.pixels.as_ref(),
                    &image::imageops::crop_imm(
                        full.pixels.as_ref(),
                        crop.x,
                        crop.y,
                        crop.width,
                        crop.height
                    )
                    .to_image()
                );
                let [x, y] = trace[0];
                let interior_x = if trace.len() > 1 { 32 } else { x };
                assert_eq!(full.pixels.get_pixel(interior_x, y).0, [239, 68, 68, 255]);
                if x != 0 {
                    let center_x = if trace.len() == 1 { 24 } else { 32 };
                    let covered = full
                        .pixels
                        .enumerate_pixels()
                        .filter(|(x, _, pixel)| *x == center_x && pixel[3] > 17)
                        .count();
                    // Even widths cross half-pixel edges and cover one additional antialiased row.
                    assert_eq!(covered, usize::from(width) + usize::from(width % 2 == 0));
                    assert_eq!(
                        full.pixels
                            .get_pixel(center_x, 16 + u32::from(width) / 2 + 2),
                        source
                            .pixels
                            .get_pixel(center_x, 16 + u32::from(width) / 2 + 2)
                    );
                }
            }
        }
        let mut invalid = PenAnnotation::from_trace(&[[1, 1]], 0).unwrap();
        for width in [0, MAX_PEN_WIDTH + 1, 255] {
            invalid.width = width;
            assert!(
                crate::render_ordered_snapshot(
                    &source,
                    &[],
                    None,
                    &[crate::DrawAnnotation::Pen(invalid.clone())],
                    &[],
                    None,
                    &[]
                )
                .is_err()
            );
        }
        assert_eq!(source.pixels.get_pixel(24, 16).0, [19, 37, 61, 17]);
        Ok(())
    }
    fn source(width: u32, height: u32) -> crate::CapturedImage {
        crate::CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width,
            height,
            pixels: Arc::new(image::RgbaImage::from_pixel(
                width,
                height,
                image::Rgba([19, 37, 61, 17]),
            )),
            png_path: "not-written.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        }
    }
    #[test]
    fn pen_geometry_export_crop_dot_and_redaction_keep_original_intact() -> Result<()> {
        let source = source(64, 48);
        let pen = PenAnnotation::from_trace(&[[8, 16], [24, 16], [40, 32]], 0xef4444).unwrap();
        assert_eq!(pen.positions().next(), Some([8.5, 16.5]));
        assert!(pen.distance([16.0, 16.5]) < 0.01);
        assert!(pen.distance([16.0, 30.0]) > 5.0);
        let draw = crate::DrawAnnotation::Pen(pen);
        let output = crate::render_ordered_snapshot(
            &source,
            &[],
            None,
            std::slice::from_ref(&draw),
            &[],
            None,
            &[],
        )?;
        assert_eq!(output.pixels.get_pixel(16, 16).0, [239, 68, 68, 255]);
        assert_eq!(output.pixels.get_pixel(0, 0), source.pixels.get_pixel(0, 0));
        let crop = PixelRegion {
            x: 12,
            y: 12,
            width: 32,
            height: 24,
        };
        let cropped = crate::render_ordered_snapshot(
            &source,
            &[],
            Some(crop),
            std::slice::from_ref(&draw),
            &[],
            None,
            &[],
        )?;
        assert_eq!(
            cropped.pixels.as_ref(),
            &image::imageops::crop_imm(
                output.pixels.as_ref(),
                crop.x,
                crop.y,
                crop.width,
                crop.height
            )
            .to_image()
        );
        let redacted =
            crate::render_ordered_snapshot(&source, &[crop], None, &[draw], &[], None, &[])?;
        assert_eq!(redacted.pixels.get_pixel(16, 16).0, [0, 0, 0, 255]);
        let dot = PenAnnotation::from_trace(&[[0, 0]], 0x22c55e).unwrap();
        let dotted = crate::render_ordered_snapshot(
            &source,
            &[],
            None,
            &[crate::DrawAnnotation::Pen(dot)],
            &[],
            None,
            &[],
        )?;
        assert_eq!(dotted.pixels.get_pixel(0, 0).0, [34, 197, 94, 255]);
        assert_eq!(source.pixels.get_pixel(16, 16).0, [19, 37, 61, 17]);
        assert!(PenAnnotation::from_trace(&[], 0).is_none());
        assert!(PenAnnotation::from_trace(&[[1, 1], [1, 1]], 0).is_none());
        assert!(PenAnnotation::from_trace(&[[1, 1]], 0x1000000).is_none());
        let oversized = (0..1025).map(|i| [i, 0]).collect::<Vec<_>>();
        assert!(PenAnnotation::from_trace(&oversized, 0).is_none());
        let trace = (0..1024).map(|i| [i, 0]).collect::<Vec<_>>();
        let mut large = PenAnnotation::from_trace(&trace, 0).unwrap();
        large.area = PixelRegion {
            x: 0,
            y: 0,
            width: 64,
            height: 1,
        };
        assert!(
            crate::render_ordered_snapshot(
                &source,
                &[],
                None,
                &vec![crate::DrawAnnotation::Pen(large); 9],
                &[],
                None,
                &[]
            )
            .is_err()
        );
        Ok(())
    }
    #[test]
    #[ignore = "short optimized 4K pen comparison; no desktop, files or clipboard"]
    fn pen_4k_cost() -> Result<()> {
        let source = source(3840, 2160);
        let trace = (0..1024)
            .map(|i| [i * 2, 100 + (i % 2) * 3])
            .collect::<Vec<_>>();
        let mut pen = PenAnnotation::from_trace(&trace, 0xef4444).unwrap();
        for (count, width) in [(1, 3), (1, 12), (8, 3), (8, 12)] {
            pen.width = width;
            let draws = vec![crate::DrawAnnotation::Pen(pen.clone()); count];
            let mut samples = Vec::new();
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let output =
                    crate::render_ordered_snapshot(&source, &[], None, &draws, &[], None, &[])?;
                std::hint::black_box(output);
                samples.push(start.elapsed());
            }
            samples.sort();
            eprintln!(
                "4K pen: {} points, width={width}, export median={:?}; shared point assets, one reused vector layer",
                count * 1024,
                samples[1]
            );
        }
        Ok(())
    }
}
