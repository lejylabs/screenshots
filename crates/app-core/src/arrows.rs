use crate::ArrowKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrowAnnotation {
    pub start: [u32; 2],
    pub end: [u32; 2],
    pub color: u32,
    pub width: u8,
    pub style: crate::MarkStyle,
}

impl ArrowAnnotation {
    /// Snap the source-pixel direction to the nearest horizontal, vertical or 45-degree axis.
    pub fn from_drag_constrained(
        start: [f32; 2],
        end: [f32; 2],
        viewport: [f32; 2],
        image: [u32; 2],
        color: u32,
        snap: bool,
    ) -> Option<Self> {
        let mut arrow = Self::from_drag(start, end, viewport, image, color)?;
        if !snap {
            return Some(arrow);
        }
        let dx = arrow.start[0].abs_diff(arrow.end[0]);
        let dy = arrow.start[1].abs_diff(arrow.end[1]);
        let threshold = 1.0 + std::f64::consts::SQRT_2;
        if f64::from(dx) > f64::from(dy) * threshold {
            arrow.end[1] = arrow.start[1];
        } else if f64::from(dy) > f64::from(dx) * threshold {
            arrow.end[0] = arrow.start[0];
        } else {
            let reverse: [bool; 2] =
                std::array::from_fn(|axis| arrow.end[axis] < arrow.start[axis]);
            let mut side = (u64::from(dx) + u64::from(dy)).div_ceil(2) as u32;
            for axis in 0..2 {
                side = side.min(if reverse[axis] {
                    arrow.start[axis]
                } else {
                    image[axis] - 1 - arrow.start[axis]
                });
            }
            arrow.end = std::array::from_fn(|axis| {
                if reverse[axis] {
                    arrow.start[axis] - side
                } else {
                    arrow.start[axis] + side
                }
            });
        }
        (arrow.start != arrow.end).then_some(arrow)
    }
    pub fn from_drag(
        start: [f32; 2],
        end: [f32; 2],
        viewport: [f32; 2],
        image: [u32; 2],
        color: u32,
    ) -> Option<Self> {
        if start
            .into_iter()
            .chain(end)
            .chain(viewport)
            .any(|v| !v.is_finite())
            || viewport.iter().any(|v| *v <= 0.0)
            || image.contains(&0)
        {
            return None;
        }
        let map = |point: [f32; 2]| {
            std::array::from_fn(|axis| {
                ((point[axis].clamp(0.0, viewport[axis]) / viewport[axis] * image[axis] as f32)
                    .floor() as u32)
                    .min(image[axis] - 1)
            })
        };
        let arrow = Self {
            style: Default::default(),
            start: map(start),
            end: map(end),
            color,
            width: 3,
        };
        (arrow.start != arrow.end).then_some(arrow)
    }

    pub(crate) fn shape(self) -> ArrowShape {
        let dx = (i64::from(self.end[0]) - i64::from(self.start[0])) as f32;
        let dy = (i64::from(self.end[1]) - i64::from(self.start[1])) as f32;
        let length = dx.hypot(dy).max(1.0);
        let width = f32::from(self.width);
        let head = (6.0 * width).min(length * 0.4);
        let half_head = (7.0 * width / 3.0).min(head * 0.5);
        ArrowShape {
            start: [self.start[0] as f32 + 0.5, self.start[1] as f32 + 0.5],
            unit: [dx / length, dy / length],
            length,
            head,
            half_head,
            half_shaft: (width / 2.0).min(half_head * 0.5),
        }
    }
    /// Shared source-pixel polygon for GPU preview, raster export and picking with the pointer.
    pub fn vertices(self) -> Vec<[f32; 2]> {
        let shape = self.shape();
        let ArrowShape { length, half_head, half_shaft, .. } = shape;
        let base = length - shape.head;
        let mut side = match self.style.arrow {
            ArrowKind::Double => vec![[0.0, 0.0], [shape.head, half_head], [shape.head, half_shaft]],
            _ => vec![[0.0, half_shaft]],
        };
        let neck = if self.style.arrow == ArrowKind::Modern { shape.notch() } else { base };
        side.extend([[neck, half_shaft], [base, half_head]]);
        // The same points on the other side, without the two that lie on the line itself.
        let back = side.iter().rev().filter(|point| point[1] != 0.0).map(|point| [point[0], -point[1]]);
        side.iter()
            .copied()
            .chain([[length, 0.0]])
            .chain(back)
            .map(|[along, aside]| shape.at(along, aside))
            .collect()
    }
    pub fn hit_test(self, point: [f32; 2], tolerance: f32) -> bool {
        if point.iter().any(|v| !v.is_finite()) || !tolerance.is_finite() || tolerance < 0.0 {
            return false;
        }
        let vertices = self.vertices();
        let mut inside = false;
        for index in 0..vertices.len() {
            let a = vertices[index];
            let b = vertices[(index + 1) % vertices.len()];
            let delta = [b[0] - a[0], b[1] - a[1]];
            let length = delta[0] * delta[0] + delta[1] * delta[1];
            let t = if length > 0.0 {
                (((point[0] - a[0]) * delta[0] + (point[1] - a[1]) * delta[1]) / length)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance_squared =
                (point[0] - a[0] - t * delta[0]).powi(2) + (point[1] - a[1] - t * delta[1]).powi(2);
            if distance_squared <= tolerance * tolerance {
                return true;
            }
            if (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < a[0] + (point[1] - a[1]) * delta[0] / delta[1]
            {
                inside = !inside;
            }
        }
        inside
    }
}

/// An arrow along its own line, in source pixels.
pub(crate) struct ArrowShape {
    start: [f32; 2],
    unit: [f32; 2],
    pub length: f32,
    pub head: f32,
    pub half_head: f32,
    pub half_shaft: f32,
}
impl ArrowShape {
    pub fn at(&self, along: f32, aside: f32) -> [f32; 2] {
        [
            self.start[0] + self.unit[0] * along - self.unit[1] * aside,
            self.start[1] + self.unit[1] * along + self.unit[0] * aside,
        ]
    }
    /// Where the line meets a head that is cut in at its back.
    pub fn notch(&self) -> f32 {
        self.length - self.head * 0.7
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PixelRegion;
    #[test]
    fn constrained_arrows_snap_in_source_pixels_and_stay_in_image() {
        let horizontal = ArrowAnnotation::from_drag_constrained(
            [10.0; 2],
            [80.0, 20.0],
            [100.0; 2],
            [100; 2],
            0,
            true,
        )
        .unwrap();
        assert_eq!(horizontal.end, [80, 10]);
        let vertical = ArrowAnnotation::from_drag_constrained(
            [10.0; 2],
            [20.0, 80.0],
            [100.0; 2],
            [100; 2],
            0,
            true,
        )
        .unwrap();
        assert_eq!(vertical.end, [10, 80]);
        let diagonal = ArrowAnnotation::from_drag_constrained(
            [10.0; 2],
            [60.0; 2],
            [200.0, 100.0],
            [400; 2],
            0,
            true,
        )
        .unwrap();
        assert_eq!(diagonal.start, [20, 40]);
        assert_eq!(diagonal.end, [170, 190]);
        for viewport in [[100.0; 2], [200.0, 100.0], [333.3, 77.7]] {
            for image in [[100; 2], [400, 200], [1, 200]] {
                for end in [
                    [0.0; 2],
                    [1000.0; 2],
                    [13.5, 69.2],
                    [90.0, 20.0],
                    [30.0, 75.0],
                ] {
                    let start = [viewport[0] / 2.0, viewport[1] / 2.0];
                    if let Some(arrow) = ArrowAnnotation::from_drag_constrained(
                        start, end, viewport, image, 0x22c55e, true,
                    ) {
                        let dx = arrow.start[0].abs_diff(arrow.end[0]);
                        let dy = arrow.start[1].abs_diff(arrow.end[1]);
                        assert!(dx == 0 || dy == 0 || dx == dy);
                        assert!(arrow.start != arrow.end);
                        assert!(arrow.end[0] < image[0] && arrow.end[1] < image[1]);
                        assert_eq!(arrow.color, 0x22c55e);
                    }
                    assert_eq!(
                        ArrowAnnotation::from_drag_constrained(
                            start, end, viewport, image, 0, false
                        ),
                        ArrowAnnotation::from_drag(start, end, viewport, image, 0)
                    );
                }
            }
        }
        assert!(
            ArrowAnnotation::from_drag_constrained(
                [1.0; 2], [1.0; 2], [100.0; 2], [100; 2], 0, true
            )
            .is_none()
        );
        assert!(
            ArrowAnnotation::from_drag_constrained(
                [f32::NAN; 2],
                [2.0; 2],
                [100.0; 2],
                [100; 2],
                0,
                true
            )
            .is_none()
        );
    }
    #[test]
    fn arrow_hit_testing_follows_width_polygon_direction_and_tolerance() {
        for width in [1, 3, 6, 12] {
            for end in [
                [220, 64],
                [20, 64],
                [128, 8],
                [128, 120],
                [200, 112],
                [129, 64],
            ] {
                let arrow = ArrowAnnotation {
                    style: Default::default(),
                    start: [128, 64],
                    end,
                    color: 0,
                    width,
                };
                let vertices = arrow.vertices();
                assert!(vertices.iter().flatten().all(|v| v.is_finite()));
                assert!(arrow.hit_test(vertices[3], 0.0));
                let inner_head = [
                    (vertices[2][0] + vertices[3][0] + vertices[4][0]) / 3.0,
                    (vertices[2][1] + vertices[3][1] + vertices[4][1]) / 3.0,
                ];
                assert!(arrow.hit_test(inner_head, 0.0));
                assert!(!arrow.hit_test([0.0, 0.0], 1.0));
            }
        }
        let arrow = ArrowAnnotation {
            style: Default::default(),
            start: [10, 64],
            end: [220, 64],
            color: 0,
            width: 12,
        };
        assert!(arrow.hit_test([150.0, 85.0], 0.0));
        assert!(!arrow.hit_test([50.0, 85.0], 1.0));
        assert!(!arrow.hit_test([50.0, 72.0], 0.0));
        assert!(arrow.hit_test([50.0, 72.0], 2.0));
        assert!(!arrow.hit_test([f32::NAN, 0.0], 2.0));
        assert!(!arrow.hit_test([50.0, 64.5], -1.0));
    }
    #[test]
    fn ellipse_outline_keeps_center_and_respects_crop_and_redaction() -> anyhow::Result<()> {
        let original = image::RgbaImage::from_pixel(48, 40, image::Rgba([80, 120, 200, 17]));
        let source = crate::CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 48,
            height: 40,
            pixels: std::sync::Arc::new(original.clone()),
            png_path: "fixture.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let ellipse = crate::FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area: PixelRegion {
                x: 8,
                y: 8,
                width: 32,
                height: 24,
            },
            color: 0x22c55e,
        };
        let output = crate::render_document_snapshot(&source, &[], None, &[], &[], &[ellipse])?;
        assert_eq!(
            *output.pixels.get_pixel(9, 20),
            image::Rgba([34, 197, 94, 255])
        );
        assert_eq!(output.pixels.get_pixel(24, 20), original.get_pixel(24, 20));
        assert_eq!(output.pixels.get_pixel(8, 8), original.get_pixel(8, 8));
        let crop = PixelRegion {
            x: 8,
            y: 8,
            width: 16,
            height: 24,
        };
        let redact = PixelRegion {
            x: 8,
            y: 18,
            width: 4,
            height: 4,
        };
        let output =
            crate::render_document_snapshot(&source, &[redact], Some(crop), &[], &[], &[ellipse])?;
        assert_eq!((output.width, output.height), (16, 24));
        assert_eq!(*output.pixels.get_pixel(1, 12), image::Rgba([0, 0, 0, 255]));
        assert_eq!(*source.pixels, original);
        assert!(
            ellipse
                .ellipse_contours()
                .iter()
                .all(|contour| contour.len() <= 256)
        );
        Ok(())
    }
    #[test]
    fn arrow_drag_supports_axis_aligned_and_reversed_directions() {
        let arrow = ArrowAnnotation::from_drag(
            [100.0, 20.0],
            [0.0, 20.0],
            [100.0, 100.0],
            [200, 200],
            0xef4444,
        )
        .unwrap();
        assert_eq!(arrow.start, [199, 40]);
        assert_eq!(arrow.end, [0, 40]);
        assert_eq!(arrow.vertices()[3], [0.5, 40.5]);
        assert!(arrow.vertices()[2][0] > 0.5);
        assert!(
            ArrowAnnotation::from_drag([10.0, 90.0], [10.0, 20.0], [100.0, 100.0], [100, 100], 0)
                .is_some()
        );
        assert!(ArrowAnnotation::from_drag([1.0; 2], [1.0; 2], [100.0; 2], [100; 2], 0).is_none());
        assert!(
            ArrowAnnotation::from_drag([f32::NAN; 2], [2.0; 2], [100.0; 2], [100; 2], 0).is_none()
        );
    }

    #[test]
    fn arrow_export_preserves_unpainted_alpha_and_redaction_wins() -> anyhow::Result<()> {
        let original = image::RgbaImage::from_pixel(64, 32, image::Rgba([80, 120, 200, 17]));
        let source = crate::CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 64,
            height: 32,
            pixels: std::sync::Arc::new(original.clone()),
            png_path: "fixture.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let arrow = ArrowAnnotation {
            style: Default::default(),
            width: 3,
            start: [5, 16],
            end: [48, 16],
            color: 0xef4444,
        };
        let result = crate::render_annotated_snapshot(&source, &[], None, &[], &[arrow])?;
        assert_eq!(
            *result.pixels.get_pixel(20, 16),
            image::Rgba([239, 68, 68, 255])
        );
        assert_eq!(result.pixels.get_pixel(0, 0), original.get_pixel(0, 0));
        let crop = PixelRegion {
            x: 8,
            y: 14,
            width: 28,
            height: 5,
        };
        let redact = PixelRegion {
            x: 18,
            y: 15,
            width: 5,
            height: 3,
        };
        let result =
            crate::render_annotated_snapshot(&source, &[redact], Some(crop), &[], &[arrow])?;
        assert_eq!((result.width, result.height), (28, 5));
        assert_eq!(*result.pixels.get_pixel(12, 2), image::Rgba([0, 0, 0, 255]));
        assert_eq!(
            *result.pixels.get_pixel(2, 2),
            image::Rgba([239, 68, 68, 255])
        );
        assert_eq!(*source.pixels, original);
        assert!(
            crate::render_annotated_snapshot(
                &source,
                &[],
                None,
                &[],
                &[ArrowAnnotation {
                    width: 3,
                    end: [100, 16],
                    ..arrow
                }]
            )
            .is_err()
        );
        Ok(())
    }
}
