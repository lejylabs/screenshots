//! Puts an image on a background with space, round corners, a border and a shadow, and changes
//! its look. Sizes follow the image, so a small preview shows the same as the full result.

use anyhow::Result;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleBackground {
    Transparent,
    White,
    Dark,
    #[default]
    Ocean,
    Sunset,
    Forest,
    Violet,
    Rose,
}

impl StyleBackground {
    pub const ALL: [Self; 8] = [
        Self::Transparent,
        Self::White,
        Self::Dark,
        Self::Ocean,
        Self::Sunset,
        Self::Forest,
        Self::Violet,
        Self::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Transparent => "Transparent",
            Self::White => "White",
            Self::Dark => "Dark",
            Self::Ocean => "Ocean",
            Self::Sunset => "Sunset",
            Self::Forest => "Forest",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
        }
    }

    /// From the upper left to the lower right.
    fn colors(self) -> Option<[[u8; 3]; 2]> {
        Some(match self {
            Self::Transparent => return None,
            Self::White => [[255; 3]; 2],
            Self::Dark => [[43, 45, 52], [20, 21, 25]],
            Self::Ocean => [[56, 189, 248], [37, 99, 235]],
            Self::Sunset => [[253, 186, 116], [225, 29, 72]],
            Self::Forest => [[134, 239, 172], [15, 118, 110]],
            Self::Violet => [[196, 181, 253], [109, 40, 217]],
            Self::Rose => [[251, 207, 232], [219, 39, 119]],
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleAmount {
    #[default]
    None,
    Small,
    Medium,
    Large,
}

impl StyleAmount {
    pub const ALL: [Self; 4] = [Self::None, Self::Small, Self::Medium, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    fn of(self, sizes: [f32; 3]) -> f32 {
        match self {
            Self::None => 0.,
            Self::Small => sizes[0],
            Self::Medium => sizes[1],
            Self::Large => sizes[2],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleBorder {
    #[default]
    White,
    Black,
    Gray,
}

impl StyleBorder {
    pub const ALL: [Self; 3] = [Self::White, Self::Black, Self::Gray];

    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Black => "Black",
            Self::Gray => "Gray",
        }
    }

    fn color(self) -> [f32; 3] {
        match self {
            Self::White => [255.; 3],
            Self::Black => [0.; 3],
            Self::Gray => [128.; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleLook {
    #[default]
    Original,
    Gray,
    Sepia,
    Inverted,
    Brighter,
    Darker,
    Contrast,
    Vivid,
    Sharper,
}

impl StyleLook {
    pub const ALL: [Self; 9] = [
        Self::Original,
        Self::Gray,
        Self::Sepia,
        Self::Inverted,
        Self::Brighter,
        Self::Darker,
        Self::Contrast,
        Self::Vivid,
        Self::Sharper,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Gray => "Grayscale",
            Self::Sepia => "Sepia",
            Self::Inverted => "Inverted",
            Self::Brighter => "Brighter",
            Self::Darker => "Darker",
            Self::Contrast => "More contrast",
            Self::Vivid => "Stronger colors",
            Self::Sharper => "Sharper",
        }
    }

    fn change(self, [red, green, blue]: [u8; 3]) -> [u8; 3] {
        let color = [red, green, blue].map(f32::from);
        let light = color[0] * 0.299 + color[1] * 0.587 + color[2] * 0.114;
        let each = |change: &dyn Fn(f32) -> f32| color.map(change);
        let changed = match self {
            Self::Original | Self::Sharper => color,
            Self::Gray => [light; 3],
            Self::Sepia => [light * 1.07, light * 0.95, light * 0.75],
            Self::Inverted => each(&|value| 255. - value),
            Self::Brighter => each(&|value| value + (255. - value) * 0.2),
            Self::Darker => each(&|value| value * 0.8),
            Self::Contrast => each(&|value| (value - 128.) * 1.3 + 128.),
            Self::Vivid => each(&|value| light + (value - light) * 1.4),
        };
        changed.map(byte)
    }
}

fn byte(value: f32) -> u8 {
    value.round().clamp(0., 255.) as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageStyle {
    /// Applies to every new screenshot. Off unless the user turns it on.
    pub automatic: bool,
    pub background: StyleBackground,
    pub space: StyleAmount,
    pub corners: StyleAmount,
    pub shadow: StyleAmount,
    pub border: StyleAmount,
    pub border_color: StyleBorder,
    pub look: StyleLook,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            automatic: false,
            background: StyleBackground::default(),
            space: StyleAmount::Medium,
            corners: StyleAmount::Small,
            shadow: StyleAmount::Medium,
            border: StyleAmount::None,
            border_color: StyleBorder::default(),
            look: StyleLook::Original,
        }
    }
}

/// How much of a pixel lies inside a box with round corners; positions count from its center.
fn inside(x: f32, y: f32, half: [f32; 2], radius: f32) -> f32 {
    let (x, y) = (x.abs() - half[0] + radius, y.abs() - half[1] + radius);
    let distance = x.max(0.).hypot(y.max(0.)) + x.max(y).min(0.) - radius;
    (0.5 - distance).clamp(0., 1.)
}

/// The share of a soft edge: a wide box blurred along one axis.
fn soft(at: f32, half: f32, blur: f32) -> f32 {
    let edge = |distance: f32| {
        let t = (distance / blur * 0.5 + 0.5).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    edge(half - at) * edge(half + at)
}

/// Puts `color` with `alpha` on top of an image pixel without premultiplied colors.
fn over(target: &mut [f32; 4], color: [f32; 3], alpha: f32) {
    let below = target[3] * (1. - alpha);
    let total = alpha + below;
    if total > 0. {
        for (target, color) in target.iter_mut().zip(color) {
            *target = (color * alpha + *target * below) / total;
        }
    }
    target[3] = total;
}

impl ImageStyle {
    /// Call on a worker. Fails when the framed image would be larger than images may be.
    pub fn apply(&self, image: &RgbaImage) -> Result<RgbaImage> {
        let short = image.width().min(image.height()) as f32;
        // Long, thin images would otherwise get almost nothing.
        let base = short.max(image.width().max(image.height()) as f32 / 4.);
        let border = self.border.of([0.004, 0.01, 0.025]) * base;
        let border = if border > 0. { border.round().max(1.) } else { 0. };
        let radius = (self.corners.of([0.02, 0.04, 0.08]) * base).min(short / 2.).round();
        let blur = self.shadow.of([0.03, 0.06, 0.1]) * base;
        let drop = blur * 0.35;
        let space = (self.space.of([0.04, 0.08, 0.14]) * base).round();
        // A shadow needs its room even without extra space.
        let margin = (space.max((blur + drop).ceil()) + border) as u32;
        let (width, height) = (
            image.width().saturating_add(2 * margin),
            image.height().saturating_add(2 * margin),
        );
        crate::validate_image_size(width, height)?;
        let half = [image.width() as f32 / 2., image.height() as f32 / 2.];
        let outer = half.map(|half| half + border);
        let outer_radius = if radius > 0. { radius + border } else { 0. };
        let colors = self.background.colors();
        let plain = radius == 0.;
        let mut result = RgbaImage::new(width, height);
        for (row, pixels) in result.as_mut().chunks_exact_mut(width as usize * 4).enumerate() {
            let y = row as f32 + 0.5 - height as f32 / 2.;
            let source_row = (row as u32).checked_sub(margin).filter(|row| *row < image.height());
            for (column, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let x = column as f32 + 0.5 - width as f32 / 2.;
                let source = source_row
                    .zip((column as u32).checked_sub(margin).filter(|x| *x < image.width()))
                    .map(|(y, x)| (image.get_pixel(x, y).0, x, y));
                let covered = inside(x, y, half, radius);
                // Almost every pixel is just the image.
                if let Some((color, at_x, at_y)) = source.filter(|(color, ..)| {
                    color[3] == 255 && (plain || covered == 1.)
                }) {
                    let color = self.looked(image, [color[0], color[1], color[2]], at_x, at_y);
                    pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
                    continue;
                }
                let mut mixed = match colors {
                    Some([from, to]) => {
                        let share = (column as f32 / width as f32 + row as f32 / height as f32) / 2.;
                        let mix = |index: usize| {
                            f32::from(from[index])
                                + (f32::from(to[index]) - f32::from(from[index])) * share
                        };
                        [mix(0), mix(1), mix(2), 1.]
                    }
                    None => [0.; 4],
                };
                if blur > 0. {
                    let shade = soft(x, outer[0], blur) * soft(y - drop, outer[1], blur);
                    over(&mut mixed, [0.; 3], shade * 0.45);
                }
                if border > 0. {
                    let ring = inside(x, y, outer, outer_radius) * (1. - covered);
                    over(&mut mixed, self.border_color.color(), ring);
                }
                if let Some((color, at_x, at_y)) = source {
                    let alpha = f32::from(color[3]) / 255. * covered;
                    let color = self.looked(image, [color[0], color[1], color[2]], at_x, at_y);
                    over(&mut mixed, color.map(f32::from), alpha);
                }
                pixel.copy_from_slice(&[
                    byte(mixed[0]),
                    byte(mixed[1]),
                    byte(mixed[2]),
                    byte(mixed[3] * 255.),
                ]);
            }
        }
        Ok(result)
    }

    fn looked(&self, image: &RgbaImage, color: [u8; 3], x: u32, y: u32) -> [u8; 3] {
        if self.look != StyleLook::Sharper {
            return self.look.change(color);
        }
        let near = |x: u32, y: u32| {
            image.get_pixel(x.min(image.width() - 1), y.min(image.height() - 1)).0
        };
        let around = [
            near(x.saturating_sub(1), y),
            near(x + 1, y),
            near(x, y.saturating_sub(1)),
            near(x, y + 1),
        ];
        std::array::from_fn(|index| {
            let middle = f32::from(color[index]);
            let sum: f32 = around.iter().map(|pixel| f32::from(pixel[index])).sum();
            byte(middle + (middle * 4. - sum) * 0.25)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_stays_exact_inside_its_frame() -> Result<()> {
        let image = RgbaImage::from_fn(200, 100, |x, y| image::Rgba([x as u8, y as u8, 90, 255]));
        let none = ImageStyle {
            automatic: false,
            background: StyleBackground::White,
            space: StyleAmount::None,
            corners: StyleAmount::None,
            shadow: StyleAmount::None,
            border: StyleAmount::None,
            border_color: StyleBorder::Black,
            look: StyleLook::Original,
        };
        assert_eq!(none.apply(&image)?, image);
        let spaced = ImageStyle { space: StyleAmount::Medium, ..none }.apply(&image)?;
        assert_eq!(spaced.dimensions(), (216, 116));
        assert_eq!(spaced.get_pixel(0, 0).0, [255; 4]);
        assert_eq!(image::imageops::crop_imm(&spaced, 8, 8, 200, 100).to_image(), image);
        let framed = ImageStyle { border: StyleAmount::Medium, ..none }.apply(&image)?;
        assert_eq!(framed.dimensions(), (202, 102));
        assert_eq!(framed.get_pixel(0, 50).0, [0, 0, 0, 255]);

        let round = ImageStyle {
            corners: StyleAmount::Large,
            background: StyleBackground::Transparent,
            ..none
        }
        .apply(&image)?;
        assert_eq!(round.get_pixel(0, 0).0[3], 0);
        assert_eq!(round.get_pixel(100, 50), image.get_pixel(100, 50));
        assert_eq!(round.get_pixel(0, 50), image.get_pixel(0, 50));

        let shaded = ImageStyle { shadow: StyleAmount::Large, ..none }.apply(&image)?;
        let below = shaded.get_pixel(shaded.width() / 2, shaded.height() - 10).0;
        assert!(below[0] < 250 && below[0] > 100 && below[3] == 255, "{below:?}");
        // It fades out before the edge instead of being cut off.
        assert!(shaded.get_pixel(shaded.width() / 2, shaded.height() - 1).0[0] > 245);
        Ok(())
    }

    #[test]
    fn looks_change_colors_and_transparent_parts_stay() -> Result<()> {
        assert_eq!(StyleLook::Inverted.change([0, 100, 255]), [255, 155, 0]);
        assert_eq!(StyleLook::Gray.change([10, 10, 10]), [10; 3]);
        let plain = RgbaImage::from_pixel(20, 20, image::Rgba([80, 90, 100, 255]));
        let mut style = ImageStyle {
            background: StyleBackground::Transparent,
            space: StyleAmount::None,
            corners: StyleAmount::None,
            shadow: StyleAmount::None,
            look: StyleLook::Sharper,
            ..Default::default()
        };
        assert_eq!(style.apply(&plain)?, plain, "nothing to sharpen");
        style.look = StyleLook::Original;
        let mut gap = plain;
        gap.put_pixel(5, 5, image::Rgba([0; 4]));
        assert_eq!(style.apply(&gap)?.get_pixel(5, 5).0[3], 0);
        let stored = serde_json::to_string(&ImageStyle::default())?;
        assert_eq!(serde_json::from_str::<ImageStyle>(&stored)?, ImageStyle::default());
        assert_eq!(serde_json::from_str::<ImageStyle>("{}")?, ImageStyle::default());
        Ok(())
    }
}
