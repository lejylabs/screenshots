//! One image from several areas of the desktop, also across displays.

use crate::{CapturedImage, ScreenArea};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::sync::Arc;

/// Left, top, right and bottom; wide enough for any sum of the 32-bit inputs.
type Edges = [i64; 4];

fn edges(area: ScreenArea) -> Edges {
    let (x, y) = (i64::from(area.x), i64::from(area.y));
    [x, y, x + i64::from(area.width), y + i64::from(area.height)]
}

fn shared(a: Edges, b: Edges) -> Option<Edges> {
    let both = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (both[0] < both[2] && both[1] < both[3]).then_some(both)
}

/// The areas keep their positions; whatever lies between them stays transparent.
/// `displays` are unmodified snapshots of whole displays.
pub fn compose_desktop_areas(
    displays: &[CapturedImage],
    areas: &[ScreenArea],
    cancelled: impl Fn() -> bool,
) -> Result<CapturedImage> {
    let started = std::time::Instant::now();
    let mut parts = Vec::new();
    for display in displays {
        let place = display
            .display_geometry
            .filter(|place| (place.width, place.height) == display.pixels.dimensions())
            .context("The position of a display is unknown")?;
        let screen = ScreenArea {
            x: place.x,
            y: place.y,
            width: place.width,
            height: place.height,
        };
        parts.extend(
            areas
                .iter()
                .filter_map(|area| Some((display, edges(screen), shared(edges(*area), edges(screen))?))),
        );
    }
    let bounds = parts
        .iter()
        .map(|(_, _, part)| *part)
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
        .context("The areas are outside all displays")?;
    let (width, height) = (
        u32::try_from(bounds[2] - bounds[0])?,
        u32::try_from(bounds[3] - bounds[1])?,
    );
    crate::validate_image_size(width, height)?;
    let mut picture = RgbaImage::new(width, height);
    let row_bytes = width as usize * 4;
    for (display, screen, part) in &parts {
        ensure!(!cancelled(), "Capture canceled");
        let length = (part[2] - part[0]) as usize * 4;
        let source_row = display.pixels.width() as usize * 4;
        for y in part[1]..part[3] {
            let from = (y - screen[1]) as usize * source_row + (part[0] - screen[0]) as usize * 4;
            let to = (y - bounds[1]) as usize * row_bytes + (part[0] - bounds[0]) as usize * 4;
            picture.as_mut()[to..to + length]
                .copy_from_slice(&display.pixels.as_raw()[from..from + length]);
        }
    }
    let first = parts[0].0;
    Ok(CapturedImage {
        display_id: first.display_id.clone(),
        window_id: None,
        width,
        height,
        png_path: first
            .png_path
            .with_file_name(format!("selection-{}.png", uuid::Uuid::new_v4())),
        pixels: Arc::new(picture),
        elapsed_ms: started.elapsed().as_millis(),
        source_format: first.source_format,
        display_geometry: None,
        desktop_layout: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_keep_their_places_across_displays_and_gaps_stay_transparent() -> Result<()> {
        let display = |id: &str, x, y, width, height, color| CapturedImage {
            display_id: id.into(),
            window_id: None,
            width,
            height,
            png_path: "folder/shot.png".into(),
            pixels: Arc::new(RgbaImage::from_pixel(width, height, image::Rgba(color))),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: Some(crate::DisplayGeometry {
                x,
                y,
                width,
                height,
                scale_factor: 1.,
                rotation: 0.,
                mac_coordinates: None,
            }),
            desktop_layout: None,
        };
        // The left display is lower and has negative positions.
        let displays = [
            display("left", -100, 20, 100, 80, [255, 0, 0, 255]),
            display("right", 0, 0, 200, 100, [0, 0, 255, 255]),
        ];
        let area = |x, y, width, height| ScreenArea { x, y, width, height };
        let both = compose_desktop_areas(&displays, &[area(-10, 0, 30, 40)], || false)?;
        assert_eq!((both.width, both.height), (30, 40));
        let at = |shot: &CapturedImage, x, y| shot.pixels.get_pixel(x, y).0;
        assert_eq!(at(&both, 0, 30), [255, 0, 0, 255]);
        assert_eq!(at(&both, 10, 0), [0, 0, 255, 255]);
        assert_eq!(at(&both, 0, 0), [0; 4], "above the lower display");

        let apart = [area(10, 10, 5, 5), area(40, 30, 10, 10)];
        let shot = compose_desktop_areas(&displays, &apart, || false)?;
        assert_eq!((shot.width, shot.height), (40, 30));
        assert_eq!((at(&shot, 4, 4)[3], at(&shot, 20, 10)[3], at(&shot, 39, 29)[3]), (255, 0, 255));
        // What lies outside every display does not enlarge the image.
        let cut = compose_desktop_areas(&displays, &[area(190, 90, 500, 500)], || false)?;
        assert_eq!((cut.width, cut.height), (10, 10));
        assert!(compose_desktop_areas(&displays, &[area(900, 0, 5, 5)], || false).is_err());
        assert!(compose_desktop_areas(&displays, &apart, || true).is_err());
        Ok(())
    }
}
