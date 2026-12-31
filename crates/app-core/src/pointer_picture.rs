//! The arrow of the mouse as a picture, for images that were taken without it.
use anyhow::{Context as _, Result};

/// Outline in units of a pointer 20 high, beginning at the tip.
const OUTLINE: [[f32; 2]; 7] =
    [[1., 1.], [1., 17.], [4.7, 13.4], [7.2, 19.], [9.6, 18.], [7.1, 12.4], [12.2, 12.4]];
const SIZE: [f32; 2] = [13., 20.];
/// Where the picture points at, as a share of its height.
pub const POINTER_TIP: f32 = 1. / SIZE[1];

pub fn pointer_picture(height: u32) -> Result<image::RgbaImage> {
    let scale = height as f32 / SIZE[1];
    let mut canvas = tiny_skia::Pixmap::new((SIZE[0] * scale).ceil() as u32, height)
        .context("Invalid pointer size")?;
    let mut path = tiny_skia::PathBuilder::new();
    path.move_to(OUTLINE[0][0], OUTLINE[0][1]);
    for [x, y] in &OUTLINE[1..] {
        path.line_to(*x, *y);
    }
    path.close();
    let path = path.finish().context("Invalid pointer outline")?;
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(255, 255, 255, 255);
    let place = tiny_skia::Transform::from_scale(scale, scale);
    canvas.fill_path(&path, &paint, tiny_skia::FillRule::Winding, place, None);
    paint.set_color_rgba8(0, 0, 0, 255);
    let stroke = tiny_skia::Stroke {
        width: 1.2,
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    };
    canvas.stroke_path(&path, &paint, &stroke, place, None);
    let mut picture = image::RgbaImage::new(canvas.width(), canvas.height());
    for (pixel, drawn) in picture.pixels_mut().zip(canvas.pixels()) {
        let drawn = drawn.demultiply();
        pixel.0 = [drawn.red(), drawn.green(), drawn.blue(), drawn.alpha()];
    }
    Ok(picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_white_with_a_dark_edge_and_a_clear_surrounding() -> Result<()> {
        let picture = pointer_picture(100)?;
        assert_eq!(picture.dimensions(), (65, 100));
        assert_eq!(picture.get_pixel(15, 40).0, [255; 4]);
        assert_eq!(picture.get_pixel(5, 40).0, [0, 0, 0, 255]);
        assert_eq!(picture.get_pixel(60, 5).0[3], 0);
        assert!(pointer_picture(0).is_err());
        Ok(())
    }
}
