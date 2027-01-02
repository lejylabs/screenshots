use std::time::Instant;

use crate::CapturedImage;
use anyhow::{Result, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameAnnotation {
    pub area: PixelRegion,
    pub color: u32,
    pub width: u8,
    pub filled: bool,
    pub style: crate::MarkStyle,
}

impl FrameAnnotation {
    pub fn ellipse_contours(self) -> Vec<Vec<[f32; 2]>> {
        let mut contours = vec![self.ellipse_contour(0.0)];
        let width = f32::from(self.width);
        if !self.filled && self.area.width.min(self.area.height) as f32 / 2.0 > width {
            let mut inner = self.ellipse_contour(width);
            inner.reverse();
            contours.push(inner);
        }
        contours
    }
    pub(crate) fn ellipse_contour(self, inset: f32) -> Vec<[f32; 2]> {
        let rx = self.area.width as f32 / 2.0;
        let ry = self.area.height as f32 / 2.0;
        let center = [self.area.x as f32 + rx, self.area.y as f32 + ry];
        let steps = ((rx.max(ry).sqrt() * 8.0).ceil() as usize).clamp(32, 256);
        (0..steps)
            .map(|index| {
                let angle = index as f32 * std::f32::consts::TAU / steps as f32;
                [center[0] + angle.cos() * (rx - inset), center[1] + angle.sin() * (ry - inset)]
            })
            .collect()
    }
    /// Shared preview/export geometry: an inset border or filled rectangle in source pixels.
    pub fn segments(self) -> [PixelRegion; 4] {
        let area = self.area;
        if self.filled {
            let empty = PixelRegion {
                width: 0,
                height: 0,
                ..area
            };
            return [area, empty, empty, empty];
        }
        let horizontal = u32::from(self.width).min(area.height);
        let vertical = u32::from(self.width).min(area.width);
        [
            PixelRegion {
                height: horizontal,
                ..area
            },
            PixelRegion {
                y: area
                    .y
                    .saturating_add(area.height.saturating_sub(horizontal)),
                height: horizontal,
                ..area
            },
            PixelRegion {
                width: vertical,
                ..area
            },
            PixelRegion {
                x: area.x.saturating_add(area.width.saturating_sub(vertical)),
                width: vertical,
                ..area
            },
        ]
    }
}

impl PixelRegion {
    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self
            .x
            .saturating_add(self.width)
            .min(other.x.saturating_add(other.width));
        let bottom = self
            .y
            .saturating_add(self.height)
            .min(other.y.saturating_add(other.height));
        (x < right && y < bottom).then(|| Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
    /// Constrain a drag to a source-pixel square, keeping its starting corner anchored.
    pub fn from_drag_constrained(
        start: [f32; 2],
        end: [f32; 2],
        viewport: [f32; 2],
        image: [u32; 2],
        square: bool,
    ) -> Option<Self> {
        if !square {
            return Self::from_drag(start, end, viewport, image);
        }
        if start == end
            || start
                .into_iter()
                .chain(end)
                .chain(viewport)
                .any(|v| !v.is_finite())
            || viewport.iter().any(|v| *v <= 0.0)
            || image.contains(&0)
        {
            return None;
        }
        let mut anchor = [0; 2];
        let mut reverse = [false; 2];
        let mut side = 0;
        for axis in 0..2 {
            let scale = f64::from(image[axis]) / f64::from(viewport[axis]);
            let a = (f64::from(start[axis].clamp(0.0, viewport[axis])) * scale)
                .min(f64::from(image[axis]));
            let b = (f64::from(end[axis].clamp(0.0, viewport[axis])) * scale)
                .min(f64::from(image[axis]));
            reverse[axis] = b < a;
            anchor[axis] = if reverse[axis] { a.ceil() } else { a.floor() } as u32;
            side = side.max((b - f64::from(anchor[axis])).abs().ceil() as u32);
        }
        for axis in 0..2 {
            side = side.min(if reverse[axis] {
                anchor[axis]
            } else {
                image[axis] - anchor[axis]
            });
        }
        (side > 0).then(|| Self {
            x: if reverse[0] {
                anchor[0] - side
            } else {
                anchor[0]
            },
            y: if reverse[1] {
                anchor[1] - side
            } else {
                anchor[1]
            },
            width: side,
            height: side,
        })
    }
    /// Map window-local logical coordinates to the frozen image's physical pixels.
    pub fn from_drag(
        start: [f32; 2],
        end: [f32; 2],
        viewport: [f32; 2],
        image: [u32; 2],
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
        let mut lo = [0; 2];
        let mut hi = [0; 2];
        for axis in 0..2 {
            let a = start[axis].clamp(0.0, viewport[axis]);
            let b = end[axis].clamp(0.0, viewport[axis]);
            if a == b {
                return None;
            }
            // Every finite f32 viewport, including subnormals, has a finite f64 ratio.
            let scale = f64::from(image[axis]) / f64::from(viewport[axis]);
            lo[axis] = ((f64::from(a.min(b)) * scale).floor() as u32).min(image[axis]);
            hi[axis] = ((f64::from(a.max(b)) * scale).ceil() as u32).min(image[axis]);
        }
        Some(Self {
            x: lo[0],
            y: lo[1],
            width: hi[0] - lo[0],
            height: hi[1] - lo[1],
        })
    }
}

/// Raster-only opaque redaction; no original pixels are embedded in the exported PNG.
pub fn redact_snapshot(source: &CapturedImage, regions: &[PixelRegion]) -> Result<CapturedImage> {
    edit_snapshot(source, regions, None)
}

pub fn edit_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
) -> Result<CapturedImage> {
    render_edited_snapshot(source, regions, crop, &[])
}

pub fn render_edited_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    frames: &[FrameAnnotation],
) -> Result<CapturedImage> {
    render_annotated_snapshot(source, regions, crop, frames, &[])
}

pub fn render_annotated_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    frames: &[FrameAnnotation],
    arrows: &[crate::ArrowAnnotation],
) -> Result<CapturedImage> {
    render_document_snapshot(source, regions, crop, frames, arrows, &[])
}

pub fn render_document_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    frames: &[FrameAnnotation],
    arrows: &[crate::ArrowAnnotation],
    ellipses: &[FrameAnnotation],
) -> Result<CapturedImage> {
    render_pixelated_snapshot(source, regions, crop, frames, arrows, ellipses, &[], None)
}

pub fn render_pixelated_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    frames: &[FrameAnnotation],
    arrows: &[crate::ArrowAnnotation],
    ellipses: &[FrameAnnotation],
    pixelations: &[PixelRegion],
    grid: Option<&crate::PixelationGrid>,
) -> Result<CapturedImage> {
    render_filtered_snapshot(
        source,
        regions,
        crop,
        frames,
        arrows,
        ellipses,
        pixelations,
        grid,
        &[],
    )
}

pub fn render_filtered_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    frames: &[FrameAnnotation],
    arrows: &[crate::ArrowAnnotation],
    ellipses: &[FrameAnnotation],
    pixelations: &[PixelRegion],
    grid: Option<&crate::PixelationGrid>,
    blurs: &[PixelRegion],
) -> Result<CapturedImage> {
    render_text_snapshot(
        source,
        regions,
        crop,
        frames,
        arrows,
        ellipses,
        pixelations,
        grid,
        blurs,
        &[],
    )
}

pub fn render_text_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    frames: &[FrameAnnotation],
    arrows: &[crate::ArrowAnnotation],
    ellipses: &[FrameAnnotation],
    pixelations: &[PixelRegion],
    grid: Option<&crate::PixelationGrid>,
    blurs: &[PixelRegion],
    texts: &[crate::TextAnnotation],
) -> Result<CapturedImage> {
    ensure!(
        [frames.len(), arrows.len(), ellipses.len(), texts.len()]
            .iter()
            .all(|count| *count <= 100)
            && frames.len() + arrows.len() + ellipses.len() + texts.len() <= 100,
        "Add up to 100 annotations"
    );
    let annotations = frames
        .iter()
        .copied()
        .map(crate::DrawAnnotation::Frame)
        .chain(ellipses.iter().copied().map(crate::DrawAnnotation::Ellipse))
        .chain(arrows.iter().copied().map(crate::DrawAnnotation::Arrow))
        .chain(texts.iter().cloned().map(crate::DrawAnnotation::Text))
        .collect::<Vec<_>>();
    render_ordered_snapshot(
        source,
        regions,
        crop,
        &annotations,
        pixelations,
        grid,
        blurs,
    )
}

pub fn render_ordered_snapshot(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    annotations: &[crate::DrawAnnotation],
    pixelations: &[PixelRegion],
    grid: Option<&crate::PixelationGrid>,
    blurs: &[PixelRegion],
) -> Result<CapturedImage> {
    render_ordered_snapshot_with_cancel(
        source,
        regions,
        crop,
        annotations,
        pixelations,
        grid,
        blurs,
        || false,
    )
}

pub fn render_ordered_snapshot_with_cancel(
    source: &CapturedImage,
    regions: &[PixelRegion],
    crop: Option<PixelRegion>,
    annotations: &[crate::DrawAnnotation],
    pixelations: &[PixelRegion],
    grid: Option<&crate::PixelationGrid>,
    blurs: &[PixelRegion],
    cancelled: impl Fn() -> bool,
) -> Result<CapturedImage> {
    let mut work = crate::image_cancel::ImageWork::new(&cancelled)?;
    ensure!(
        [
            annotations.len(),
            regions.len(),
            pixelations.len(),
            blurs.len()
        ]
        .iter()
        .all(|count| *count <= 100),
        "Add up to 100 annotations"
    );
    let frames = annotations
        .iter()
        .filter_map(|item| {
            if let crate::DrawAnnotation::Frame(frame) = item {
                Some(*frame)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let pens = annotations
        .iter()
        .filter_map(|item| {
            if let crate::DrawAnnotation::Pen(pen) = item {
                Some(pen)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let highlights = annotations
        .iter()
        .filter_map(|item| {
            if let crate::DrawAnnotation::Highlight(highlight) = item {
                Some(*highlight)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let arrows = annotations
        .iter()
        .filter_map(|item| {
            if let crate::DrawAnnotation::Arrow(arrow) = item {
                Some(*arrow)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let ellipses = annotations
        .iter()
        .filter_map(|item| {
            if let crate::DrawAnnotation::Ellipse(ellipse) = item {
                Some(*ellipse)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let texts = annotations
        .iter()
        .filter_map(|item| {
            if let crate::DrawAnnotation::Text(text) | crate::DrawAnnotation::Balloon(_, text) =
                item
            {
                Some(text.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    ensure!(
        (!regions.is_empty()
            || !annotations.is_empty()
            || !pixelations.is_empty()
            || !blurs.is_empty()
            || crop.is_some())
            && regions.len() + annotations.len() + pixelations.len() + blurs.len() <= 100,
        "Choose a crop or add up to 100 annotations"
    );
    ensure!(
        highlights
            .iter()
            .all(|h| h.color <= 0xffffff && h.opacity > 0),
        "Invalid highlight color or opacity"
    );
    let (width, height) = source.pixels.dimensions();
    crate::validate_image_size(width, height)?;
    ensure!(
        source.pixels.as_raw().len() as u64 == u64::from(width) * u64::from(height) * 4,
        "Image backing does not match its dimensions"
    );
    for pen in &pens {
        pen.validate()?;
    }
    ensure!(
        pens.iter().map(|pen| pen.points.len()).sum::<usize>() <= crate::MAX_DOCUMENT_PEN_POINTS,
        "Pen point budget exceeded"
    );
    for text in &texts {
        text.validate()?;
    }
    let mut placed = Vec::new();
    for item in annotations {
        match item {
            crate::DrawAnnotation::Balloon(balloon, _) => balloon.validate([width, height])?,
            crate::DrawAnnotation::Lens(lens) => {
                ensure!(
                    lens.color <= 0xffffff && lens.width <= 12,
                    "Invalid shape color or width"
                );
                placed.extend([lens.source, lens.area]);
            }
            crate::DrawAnnotation::Picture(picture) => {
                let (width, height) = picture.pixels.dimensions();
                crate::validate_image_size(width, height)?;
                placed.push(picture.area);
            }
            _ => {}
        }
    }
    ensure!(
        texts.iter().map(|text| text.mask.len()).sum::<usize>() <= 4 * 1024 * 1024,
        "Text masks exceed the export limit"
    );
    ensure!(
        arrows.iter().all(|arrow| arrow.color <= 0xffffff
            && (1..=12).contains(&arrow.width)
            && arrow.start != arrow.end
            && arrow.start[0] < width
            && arrow.end[0] < width
            && arrow.start[1] < height
            && arrow.end[1] < height),
        "Invalid arrow annotation"
    );
    ensure!(
        frames
            .iter()
            .chain(ellipses.iter())
            .all(|frame| frame.color <= 0xffffff && (1..=12).contains(&frame.width)),
        "Invalid shape color or width"
    );
    for region in regions
        .iter()
        .chain(crop.iter())
        .chain(frames.iter().map(|frame| &frame.area))
        .chain(ellipses.iter().map(|frame| &frame.area))
        .chain(highlights.iter().map(|highlight| &highlight.area))
        .chain(pixelations)
        .chain(blurs)
        .chain(texts.iter().map(|text| &text.area))
        .chain(pens.iter().map(|pen| &pen.area))
        .chain(&placed)
    {
        ensure!(
            region.width > 0
                && region.height > 0
                && region
                    .x
                    .checked_add(region.width)
                    .is_some_and(|end| end <= width)
                && region
                    .y
                    .checked_add(region.height)
                    .is_some_and(|end| end <= height),
            "Edit area is outside the image"
        );
    }
    let started = Instant::now();
    let area = crop.unwrap_or(PixelRegion {
        x: 0,
        y: 0,
        width,
        height,
    });
    let source_row = width as usize * 4;
    let output_row = area.width as usize * 4;
    let mut data = Vec::with_capacity(output_row * area.height as usize);
    if area.x == 0 && area.y == 0 && area.width == width && area.height == height {
        work.extend(&mut data, source.pixels.as_raw())?;
    } else {
        for y in 0..area.height as usize {
            let start = (y + area.y as usize) * source_row + area.x as usize * 4;
            work.extend(
                &mut data,
                &source.pixels.as_raw()[start..start + output_row],
            )?;
        }
    }
    let mut pixels = image::RgbaImage::from_raw(area.width, area.height, data)
        .ok_or_else(|| anyhow::anyhow!("Rendered image backing does not match its dimensions"))?;
    if !blurs.is_empty() {
        crate::blur::paint_blur(&source.pixels, &mut pixels, area, blurs, &mut work)?;
    }
    if !pixelations.is_empty() {
        grid.ok_or_else(|| anyhow::anyhow!("Pixelation preview is not ready"))?
            .paint(&mut pixels, area, pixelations, [width, height], &mut work)?;
    }
    // One part of the image at a time, with the same effects and redactions as the output:
    // an enlarged view must never show what is hidden elsewhere.
    let detail = |region: PixelRegion| {
        let cancelled: &dyn Fn() -> bool = &cancelled;
        render_ordered_snapshot_with_cancel(
            source,
            regions,
            Some(region),
            &[],
            pixelations,
            grid,
            blurs,
            cancelled,
        )
        .map(|detail| detail.pixels)
    };
    crate::layers::paint_ordered(
        &mut pixels,
        area,
        annotations,
        [width, height],
        detail,
        &mut work,
    )?;
    // Redaction is always the final opaque layer, including where other annotations overlap it.
    for region in regions {
        work.charge(4)?;
        let Some(region) = region.intersection(area) else {
            continue;
        };
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                work.pixel()?;
                pixels.put_pixel(x - area.x, y - area.y, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
    work.check()?;
    Ok(CapturedImage {
        desktop_layout: None,
        pixels: std::sync::Arc::new(pixels),
        display_geometry: None,
        width: area.width,
        height: area.height,
        png_path: source.png_path.with_file_name(format!(
            "{}-{}.png",
            if !regions.is_empty() {
                "redacted"
            } else if !frames.is_empty()
                || !arrows.is_empty()
                || !ellipses.is_empty()
                || !pixelations.is_empty()
                || !blurs.is_empty()
                || !texts.is_empty()
                || !highlights.is_empty()
                || !pens.is_empty()
                || !placed.is_empty()
            {
                "annotated"
            } else {
                "cropped"
            },
            uuid::Uuid::new_v4()
        )),
        elapsed_ms: started.elapsed().as_millis(),
        ..source.clone()
    })
}

pub fn crop_snapshot(source: &CapturedImage, region: PixelRegion) -> Result<CapturedImage> {
    let started = Instant::now();
    let image = &source.pixels;
    crate::capture::validate_image_size(region.width, region.height)?;
    ensure!(
        region.width > 0
            && region.height > 0
            && region
                .x
                .checked_add(region.width)
                .is_some_and(|x| x <= image.width())
            && region
                .y
                .checked_add(region.height)
                .is_some_and(|y| y <= image.height()),
        "selection is outside the snapshot"
    );
    let path = source
        .png_path
        .with_file_name(format!("selection-{}.png", uuid::Uuid::new_v4()));
    let pixels = std::sync::Arc::new(
        image::imageops::crop_imm(
            image.as_ref(),
            region.x,
            region.y,
            region.width,
            region.height,
        )
        .to_image(),
    );
    Ok(CapturedImage {
        desktop_layout: None,
        png_path: path,
        display_geometry: None,
        pixels,
        width: region.width,
        height: region.height,
        elapsed_ms: started.elapsed().as_millis(),
        ..source.clone()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "short optimized constrained geometry comparison; no desktop, files or clipboard"]
    fn drag_constraint_cost() {
        use super::*;
        for constrained in [false, true] {
            let mut samples = Vec::with_capacity(2000);
            for index in 0..2000 {
                let start = std::time::Instant::now();
                let end = std::hint::black_box([
                    250.0 + (index % 200) as f32,
                    180.0 + (index % 73) as f32,
                ]);
                std::hint::black_box(PixelRegion::from_drag_constrained(
                    [100.0; 2],
                    end,
                    [1920.0, 1080.0],
                    [3840, 2160],
                    constrained,
                ));
                std::hint::black_box(crate::ArrowAnnotation::from_drag_constrained(
                    [100.0; 2],
                    end,
                    [1920.0, 1080.0],
                    [3840, 2160],
                    0xef4444,
                    constrained,
                ));
                samples.push(start.elapsed().as_nanos());
            }
            samples.sort_unstable();
            eprintln!(
                "Square + arrow geometry: constrained={constrained}, p95={} ns; no allocation or image work",
                samples[1900]
            );
        }
    }
    #[test]
    fn constrained_squares_use_source_pixels_and_remain_anchored_and_bounded() {
        use super::*;
        let square = PixelRegion::from_drag_constrained(
            [40.0, 30.0],
            [90.0, 40.0],
            [200.0, 100.0],
            [400, 200],
            true,
        )
        .unwrap();
        assert_eq!(
            square,
            PixelRegion {
                x: 80,
                y: 60,
                width: 100,
                height: 100
            }
        );
        let reverse = PixelRegion::from_drag_constrained(
            [90.0, 70.0],
            [40.0, 60.0],
            [200.0, 100.0],
            [400, 200],
            true,
        )
        .unwrap();
        assert_eq!(
            reverse,
            PixelRegion {
                x: 80,
                y: 40,
                width: 100,
                height: 100
            }
        );
        assert_eq!(
            PixelRegion::from_drag_constrained(
                [10.0, 10.0],
                [40.0, 10.0],
                [100.0; 2],
                [100; 2],
                true
            ),
            Some(PixelRegion {
                x: 10,
                y: 10,
                width: 30,
                height: 30
            })
        );
        assert_eq!(
            PixelRegion::from_drag_constrained(
                [80.0, 80.0],
                [200.0, 90.0],
                [100.0; 2],
                [100; 2],
                true
            ),
            Some(PixelRegion {
                x: 80,
                y: 80,
                width: 20,
                height: 20
            })
        );
        for viewport in [[200.0, 100.0], [333.3, 77.7], [0.1, 0.2]] {
            for image in [[400, 400], [2560, 1440], [1, 200], [3, 7]] {
                for (a, b) in [(0.0, 1.0), (1.0, 0.0), (0.13, 0.69), (0.91, 0.2)] {
                    let start = [viewport[0] * a, viewport[1] * (1.0 - a)];
                    let end = [viewport[0] * b, viewport[1] * b];
                    if let Some(region) =
                        PixelRegion::from_drag_constrained(start, end, viewport, image, true)
                    {
                        assert!(region.width > 0);
                        assert_eq!(region.width, region.height);
                        assert!(region.x + region.width <= image[0]);
                        assert!(region.y + region.height <= image[1]);
                    }
                    assert_eq!(
                        PixelRegion::from_drag_constrained(start, end, viewport, image, false),
                        PixelRegion::from_drag(start, end, viewport, image)
                    );
                }
            }
        }
        for (start, end, viewport, image) in [
            ([1.0; 2], [1.0; 2], [10.0; 2], [10; 2]),
            ([f32::NAN; 2], [2.0; 2], [10.0; 2], [10; 2]),
            ([1.0; 2], [2.0; 2], [0.0; 2], [10; 2]),
            ([1.0; 2], [2.0; 2], [10.0; 2], [0; 2]),
        ] {
            assert!(
                PixelRegion::from_drag_constrained(start, end, viewport, image, true).is_none()
            );
        }
    }
    use super::*;
    #[test]
    fn frames_match_segments_clip_to_crop_and_stay_below_redaction() -> Result<()> {
        let original = image::RgbaImage::from_pixel(12, 10, image::Rgba([31, 42, 53, 255]));
        let source = CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 12,
            height: 10,
            pixels: std::sync::Arc::new(original.clone()),
            png_path: "source.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let frame = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area: PixelRegion {
                x: 1,
                y: 1,
                width: 10,
                height: 8,
            },
            color: 0xef4444,
        };
        assert_eq!(frame.segments()[0].height, 3);
        assert_eq!(frame.segments()[2].width, 3);
        let redact = PixelRegion {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        };
        let crop = PixelRegion {
            x: 2,
            y: 2,
            width: 9,
            height: 7,
        };
        let result = render_edited_snapshot(&source, &[redact], Some(crop), &[frame])?;
        for y in 0..crop.height {
            for x in 0..crop.width {
                let sx = x + crop.x;
                let sy = y + crop.y;
                let in_frame = frame.segments().iter().any(|area| {
                    sx >= area.x
                        && sx < area.x + area.width
                        && sy >= area.y
                        && sy < area.y + area.height
                });
                let expected = if sx < 3 && sy < 3 {
                    image::Rgba([0, 0, 0, 255])
                } else if in_frame {
                    image::Rgba([239, 68, 68, 255])
                } else {
                    *original.get_pixel(sx, sy)
                };
                assert_eq!(*result.pixels.get_pixel(x, y), expected);
            }
        }
        assert_eq!(*source.pixels, original);
        assert!(
            render_edited_snapshot(
                &source,
                &[],
                None,
                &[FrameAnnotation {
                    filled: false,
                    width: 3,
                    color: 0xff000000,
                    ..frame
                }]
            )
            .is_err()
        );
        assert!(render_edited_snapshot(&source, &[], None, &vec![frame; 101]).is_err());
        Ok(())
    }

    #[test]
    fn editor_crop_clips_redactions_and_exports_only_selected_pixels() -> Result<()> {
        let original =
            image::RgbaImage::from_fn(5, 4, |x, y| image::Rgba([x as u8, y as u8, 91, 13]));
        let source = CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 5,
            height: 4,
            pixels: std::sync::Arc::new(original.clone()),
            png_path: "source.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let crop = PixelRegion {
            x: 2,
            y: 1,
            width: 2,
            height: 2,
        };
        let edits = [
            PixelRegion {
                x: 1,
                y: 0,
                width: 2,
                height: 2,
            },
            PixelRegion {
                x: 0,
                y: 3,
                width: 1,
                height: 1,
            },
        ];
        let output = edit_snapshot(&source, &edits, Some(crop))?;
        assert_eq!((output.width, output.height), (2, 2));
        assert_eq!(*output.pixels.get_pixel(0, 0), image::Rgba([0, 0, 0, 255]));
        assert_eq!(output.pixels.get_pixel(1, 0), original.get_pixel(3, 1));
        assert_eq!(output.pixels.get_pixel(0, 1), original.get_pixel(2, 2));
        assert_eq!(*source.pixels, original);
        let plain = edit_snapshot(&source, &[], Some(crop))?;
        assert_eq!(plain.pixels.get_pixel(0, 0), original.get_pixel(2, 1));
        assert!(
            edit_snapshot(
                &source,
                &[],
                Some(PixelRegion {
                    x: 4,
                    width: 2,
                    ..crop
                })
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn redaction_export_is_opaque_and_keeps_original_unchanged() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("shotlet-redaction-{}", uuid::Uuid::new_v4()));
        let original = image::RgbaImage::from_pixel(4, 3, image::Rgba([91, 123, 200, 17]));
        let source = CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 4,
            height: 3,
            pixels: std::sync::Arc::new(original.clone()),
            png_path: root.join("original.png"),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        source.save_png()?;
        let original_file = std::fs::read(&source.png_path)?;
        let redacted = redact_snapshot(
            &source,
            &[PixelRegion {
                x: 1,
                y: 1,
                width: 2,
                height: 2,
            }],
        )?;
        redacted.save_png()?;
        let exported = image::open(&redacted.png_path)?.into_rgba8();
        for y in 0..3 {
            for x in 0..4 {
                let expected = if (1..3).contains(&x) && y >= 1 {
                    image::Rgba([0, 0, 0, 255])
                } else {
                    *original.get_pixel(x, y)
                };
                assert_eq!(*exported.get_pixel(x, y), expected);
            }
        }
        assert_eq!(*source.pixels, original);
        assert_eq!(std::fs::read(&source.png_path)?, original_file);
        assert!(
            redact_snapshot(
                &source,
                &[PixelRegion {
                    x: u32::MAX,
                    y: 0,
                    width: 2,
                    height: 1
                }]
            )
            .is_err()
        );
        assert!(redact_snapshot(&source, &[]).is_err());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn drag_handles_dpi_reverse_direction_and_edges() {
        assert_eq!(
            PixelRegion::from_drag([40.2, 30.2], [10.1, 5.1], [100.0, 50.0], [150, 100]),
            Some(PixelRegion {
                x: 15,
                y: 10,
                width: 46,
                height: 51
            })
        );
        assert_eq!(
            PixelRegion::from_drag([-20.0, -10.0], [200.0, 70.0], [100.0, 50.0], [150, 100]),
            Some(PixelRegion {
                x: 0,
                y: 0,
                width: 150,
                height: 100
            })
        );
        assert!(
            PixelRegion::from_drag([5.0, 5.0], [5.0, 8.0], [100.0, 50.0], [150, 100]).is_none()
        );
        assert!(
            PixelRegion::from_drag([f32::NAN, 5.0], [7.0, 8.0], [100.0, 50.0], [150, 100])
                .is_none()
        );
    }

    #[test]
    fn crop_uses_frozen_pixels_and_preserves_source() -> Result<()> {
        let path =
            std::env::temp_dir().join(format!("selection-test-{}.png", uuid::Uuid::new_v4()));
        let image =
            image::RgbaImage::from_fn(4, 3, |x, y| image::Rgba([x as u8, y as u8, 20, 255]));
        image.save(&path)?;
        let source = CapturedImage {
            desktop_layout: None,
            window_id: None,
            display_id: "test".into(),
            width: 4,
            height: 3,
            png_path: path.clone(),
            pixels: std::sync::Arc::new(image.clone()),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let result = crop_snapshot(
            &source,
            PixelRegion {
                x: 1,
                y: 1,
                width: 2,
                height: 2,
            },
        )?;
        assert!(std::sync::Arc::ptr_eq(
            &source.pixels,
            &source.clone().pixels
        ));
        assert!(!result.png_path.exists());
        let cropped = &result.pixels;
        assert_eq!(cropped.dimensions(), (2, 2));
        assert_eq!(cropped.get_pixel(0, 0), image.get_pixel(1, 1));
        assert_eq!(image::open(&path)?.into_rgba8(), image);
        assert!(
            crop_snapshot(
                &source,
                PixelRegion {
                    x: 3,
                    y: 2,
                    width: 2,
                    height: 2
                }
            )
            .is_err()
        );
        std::fs::remove_file(path)?;

        Ok(())
    }
}
