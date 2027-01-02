//! Looks of drawn marks. The editor and the exported image paint the same paths.
use crate::{ArrowAnnotation, FrameAnnotation, PixelRegion};
use anyhow::{Context, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}
impl LineStyle {
    /// Painted and free length along the line, in source pixels.
    pub fn dash(self, width: u8) -> Option<[f32; 2]> {
        // Thinner steps would melt into a gray line.
        let width = f32::from(width).max(2.0);
        match self {
            Self::Solid => None,
            Self::Dashed => Some([width * 4.0, width * 2.0]),
            Self::Dotted => Some([width, width]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArrowKind {
    #[default]
    Classic,
    /// The head is cut in at its back.
    Modern,
    /// A head at both ends.
    Double,
    /// Two open strokes as the head.
    Open,
    /// A bar across both ends, to show a distance.
    Measure,
}

/// Each kind of mark uses the parts that fit it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkStyle {
    pub line: LineStyle,
    pub arrow: ArrowKind,
    /// Corner radius of frames in source pixels.
    pub radius: u8,
    pub shadow: bool,
}
impl MarkStyle {
    /// Color with opacity and distance of the shadow under a mark of this width.
    pub fn shadow(self, width: u8) -> Option<(u32, f32)> {
        self.shadow.then(|| (0x00000066, 2.0 + f32::from(width) / 3.0))
    }
}

/// The look of the next step number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberStyle {
    #[default]
    Digits,
    CapitalLetters,
    SmallLetters,
    CapitalRoman,
    SmallRoman,
}
impl NumberStyle {
    pub fn label(self, number: u16) -> String {
        match self {
            Self::Digits => number.to_string(),
            Self::CapitalLetters => letters(number),
            Self::SmallLetters => letters(number).to_lowercase(),
            Self::CapitalRoman => roman(number),
            Self::SmallRoman => roman(number).to_lowercase(),
        }
    }
}

/// A to Z, then AA, AB and so on.
fn letters(mut number: u16) -> String {
    let mut text = Vec::new();
    while number > 0 {
        number -= 1;
        text.push(char::from(b'A' + (number % 26) as u8));
        number /= 26;
    }
    text.iter().rev().collect()
}

fn roman(mut number: u16) -> String {
    // There are no usual signs for more.
    if number == 0 || number > 3999 {
        return number.to_string();
    }
    let mut text = String::new();
    for (value, sign) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while number >= value {
            text.push_str(sign);
            number -= value;
        }
    }
    text
}

/// One part of a mark in source pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkPath {
    pub contours: Vec<Vec<[f32; 2]>>,
    /// Width of the line along the contours; `None` fills them.
    pub stroke: Option<f32>,
    pub closed: bool,
    pub dash: Option<[f32; 2]>,
}
impl MarkPath {
    pub(crate) fn filled(contours: Vec<Vec<[f32; 2]>>) -> Self {
        Self { contours, stroke: None, closed: true, dash: None }
    }
    pub(crate) fn line(contours: Vec<Vec<[f32; 2]>>, width: f32, dash: Option<[f32; 2]>) -> Self {
        Self { contours, stroke: Some(width), closed: false, dash }
    }
}

impl FrameAnnotation {
    /// Whether [`Self::segments`] shows the whole frame.
    pub fn plain(self) -> bool {
        !self.style.shadow
            && self.style.radius == 0
            && (self.filled || self.style.line == LineStyle::Solid)
    }
    /// A filled shape, or one whose line covers it anyway, has no dashes.
    fn hollow(self) -> bool {
        !self.filled && self.area.width.min(self.area.height) > 2 * u32::from(self.width)
    }
    pub fn frame_paths(self) -> Vec<MarkPath> {
        let radius = f32::from(self.style.radius);
        if !self.hollow() {
            return vec![MarkPath::filled(vec![rounded(self.area, 0.0, radius)])];
        }
        // The line lies inside of the area, as it does for plain frames.
        let width = f32::from(self.width);
        vec![MarkPath {
            closed: true,
            ..MarkPath::line(
                vec![rounded(self.area, width / 2.0, radius)],
                width,
                self.style.line.dash(self.width),
            )
        }]
    }
    pub fn ellipse_paths(self) -> Vec<MarkPath> {
        match self.style.line.dash(self.width).filter(|_| self.hollow()) {
            Some(dash) => {
                let width = f32::from(self.width);
                vec![MarkPath {
                    closed: true,
                    ..MarkPath::line(vec![self.ellipse_contour(width / 2.0)], width, Some(dash))
                }]
            }
            None => vec![MarkPath::filled(self.ellipse_contours())],
        }
    }
}

fn rounded(area: PixelRegion, inset: f32, radius: f32) -> Vec<[f32; 2]> {
    let [left, top] = [area.x as f32 + inset, area.y as f32 + inset];
    let right = (area.x + area.width) as f32 - inset;
    let bottom = (area.y + area.height) as f32 - inset;
    let radius = (radius - inset).min((right - left).min(bottom - top) / 2.0);
    if radius <= 0.0 {
        return vec![[left, top], [right, top], [right, bottom], [left, bottom]];
    }
    const STEPS: usize = 16;
    [
        ([right - radius, top + radius], 3.0),
        ([right - radius, bottom - radius], 0.0),
        ([left + radius, bottom - radius], 1.0),
        ([left + radius, top + radius], 2.0),
    ]
    .into_iter()
    .flat_map(|(center, quarter)| {
        (0..=STEPS).map(move |step| {
            let angle = (quarter + step as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
            [center[0] + angle.cos() * radius, center[1] + angle.sin() * radius]
        })
    })
    .collect()
}

impl ArrowAnnotation {
    pub fn paths(self) -> Vec<MarkPath> {
        let shape = self.shape();
        let width = f32::from(self.width);
        let dash = self.style.line.dash(self.width);
        let at = |along: f32, aside: f32| shape.at(along, aside);
        match self.style.arrow {
            ArrowKind::Measure => vec![
                MarkPath::line(vec![vec![at(0.0, 0.0), at(shape.length, 0.0)]], width, dash),
                MarkPath::line(
                    [0.0, shape.length]
                        .map(|end| vec![at(end, shape.half_head), at(end, -shape.half_head)])
                        .into(),
                    width,
                    None,
                ),
            ],
            // A head smaller than its own strokes stays a filled one.
            ArrowKind::Open if shape.head > 2.0 * width => {
                let half = shape.head * 0.55;
                // The corner of the strokes ends at the tip, not their middle.
                let tip = shape.length - width / 2.0 * shape.head.hypot(half) / half;
                vec![
                    MarkPath::line(vec![vec![at(0.0, 0.0), at(tip, 0.0)]], width, dash),
                    MarkPath::line(
                        vec![vec![
                            at(tip - shape.head, half),
                            at(tip, 0.0),
                            at(tip - shape.head, -half),
                        ]],
                        width,
                        None,
                    ),
                ]
            }
            _ if dash.is_some() => {
                let double = self.style.arrow == ArrowKind::Double;
                let base = shape.length - shape.head;
                let mut heads =
                    vec![vec![at(base, shape.half_head), at(shape.length, 0.0), at(base, -shape.half_head)]];
                if self.style.arrow == ArrowKind::Modern {
                    heads[0].push(at(shape.notch(), 0.0));
                }
                if double {
                    heads.push(vec![
                        at(shape.head, shape.half_head),
                        at(0.0, 0.0),
                        at(shape.head, -shape.half_head),
                    ]);
                }
                let start = if double { shape.head } else { 0.0 };
                let end =
                    if self.style.arrow == ArrowKind::Modern { shape.notch() } else { base };
                vec![
                    MarkPath::line(
                        vec![vec![at(start, 0.0), at(end, 0.0)]],
                        shape.half_shaft * 2.0,
                        dash,
                    ),
                    MarkPath::filled(heads),
                ]
            }
            _ => vec![MarkPath::filled(vec![self.vertices()])],
        }
    }
}

/// Paints the shadow and then the mark itself.
pub(crate) fn paint(
    layer: &mut tiny_skia::Pixmap,
    crop: PixelRegion,
    paths: &[MarkPath],
    color: u32,
    shadow: Option<(u32, f32)>,
) -> Result<()> {
    for (color, distance) in shadow.into_iter().chain([(color << 8 | 0xff, 0.0)]) {
        let [red, green, blue, alpha] = color.to_be_bytes();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(red, green, blue, alpha);
        paint.anti_alias = true;
        let offset = [crop.x as f32 - distance, crop.y as f32 - distance];
        for path in paths {
            let mut builder = tiny_skia::PathBuilder::new();
            for contour in &path.contours {
                for (index, point) in contour.iter().enumerate() {
                    let [x, y] = [point[0] - offset[0], point[1] - offset[1]];
                    if index == 0 { builder.move_to(x, y) } else { builder.line_to(x, y) }
                }
                if path.closed {
                    builder.close();
                }
            }
            let shape = builder.finish().context("Invalid mark geometry")?;
            let transform = tiny_skia::Transform::identity();
            match path.stroke {
                Some(width) => {
                    let stroke = tiny_skia::Stroke {
                        width,
                        dash: stroke_dash(path.dash),
                        ..Default::default()
                    };
                    layer.stroke_path(&shape, &paint, &stroke, transform, None);
                }
                None => {
                    layer.fill_path(&shape, &paint, tiny_skia::FillRule::Winding, transform, None);
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn stroke_dash(dash: Option<[f32; 2]>) -> Option<tiny_skia::StrokeDash> {
    dash.and_then(|dash| tiny_skia::StrokeDash::new(dash.into(), 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DrawAnnotation, PenAnnotation};

    #[test]
    fn numbers_become_letters_and_roman_signs() {
        let label = |style: NumberStyle, number| style.label(number);
        assert_eq!(label(NumberStyle::Digits, 12), "12");
        assert_eq!(
            [1, 26, 27, 52, 703].map(|number| label(NumberStyle::CapitalLetters, number)),
            ["A", "Z", "AA", "AZ", "AAA"]
        );
        assert_eq!(label(NumberStyle::SmallLetters, 28), "ab");
        assert_eq!(
            [1, 4, 9, 14, 1994].map(|number| label(NumberStyle::CapitalRoman, number)),
            ["I", "IV", "IX", "XIV", "MCMXCIV"]
        );
        assert_eq!(label(NumberStyle::SmallRoman, 8), "viii");
        assert_eq!(label(NumberStyle::CapitalRoman, 4000), "4000");
    }

    fn source() -> crate::CapturedImage {
        crate::CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 120,
            height: 80,
            pixels: image::RgbaImage::from_pixel(120, 80, image::Rgba([255; 4])).into(),
            png_path: "not-written.png".into(),
            elapsed_ms: 0,
            source_format: crate::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        }
    }

    fn render(draw: DrawAnnotation) -> Result<image::RgbaImage> {
        let draw = [draw];
        let output = crate::render_ordered_snapshot(&source(), &[], None, &draw, &[], None, &[])?;
        Ok(output.pixels.as_ref().clone())
    }

    fn frame(style: MarkStyle) -> FrameAnnotation {
        FrameAnnotation {
            area: PixelRegion { x: 10, y: 10, width: 80, height: 50 },
            color: 0xff0000,
            width: 4,
            filled: false,
            style,
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const WHITE: [u8; 4] = [255; 4];

    #[test]
    fn a_rounded_frame_leaves_its_corners_free_and_keeps_its_edges() -> Result<()> {
        let plain = frame(MarkStyle::default());
        assert!(plain.plain());
        assert_eq!(render(DrawAnnotation::Frame(plain))?.get_pixel(10, 10).0, RED);
        for filled in [false, true] {
            let mark = FrameAnnotation {
                filled,
                ..frame(MarkStyle { radius: 16, ..Default::default() })
            };
            let image = render(DrawAnnotation::Frame(mark))?;
            assert_eq!(image.get_pixel(10, 10).0, WHITE);
            for at in [[50, 10], [50, 13], [50, 59], [10, 35], [89, 35]] {
                assert_eq!(image.get_pixel(at[0], at[1]).0, RED, "{at:?}");
            }
            assert_eq!(image.get_pixel(50, 9).0, WHITE);
            assert_eq!(image.get_pixel(50, 35).0, if filled { RED } else { WHITE });
        }
        Ok(())
    }

    #[test]
    fn dashes_leave_gaps_and_a_shadow_falls_to_the_lower_right() -> Result<()> {
        for line in [LineStyle::Dashed, LineStyle::Dotted] {
            let style = MarkStyle { line, ..Default::default() };
            let mut pen = PenAnnotation::from_trace(&[[10, 11], [89, 11]], 0xff0000).unwrap();
            pen.width = 4;
            pen.style = style;
            let arrow = ArrowAnnotation {
                start: [10, 11],
                end: [89, 11],
                color: 0xff0000,
                width: 4,
                style,
            };
            for draw in [
                DrawAnnotation::Frame(frame(style)),
                DrawAnnotation::Pen(pen),
                DrawAnnotation::Arrow(arrow),
            ] {
                let image = render(draw)?;
                let row = || (14..60).map(|x| image.get_pixel(x, 11).0);
                assert!(row().any(|pixel| pixel == RED));
                assert!(row().any(|pixel| pixel == WHITE));
            }
            let image = render(DrawAnnotation::Ellipse(frame(style)))?;
            assert!(image.pixels().any(|pixel| pixel.0 == RED));
        }
        let style = MarkStyle { shadow: true, ..Default::default() };
        let image = render(DrawAnnotation::Frame(frame(style)))?;
        assert_eq!(image.get_pixel(50, 10).0, RED);
        assert_eq!(image.get_pixel(50, 9).0, WHITE);
        let shaded = image.get_pixel(50, 61).0;
        assert!(shaded[0] < 200 && shaded[0] == shaded[1] && shaded[3] == 255);
        Ok(())
    }

    #[test]
    fn every_kind_of_arrow_ends_at_its_points() -> Result<()> {
        for kind in [
            ArrowKind::Classic,
            ArrowKind::Modern,
            ArrowKind::Double,
            ArrowKind::Open,
            ArrowKind::Measure,
        ] {
            for line in [LineStyle::Solid, LineStyle::Dashed] {
                let arrow = ArrowAnnotation {
                    start: [10, 40],
                    end: [100, 40],
                    color: 0xff0000,
                    width: 3,
                    style: MarkStyle { arrow: kind, line, ..Default::default() },
                };
                let image = render(DrawAnnotation::Arrow(arrow))?;
                let columns = image
                    .enumerate_pixels()
                    .filter(|(_, _, pixel)| pixel[1] < 128)
                    .map(|(x, ..)| x);
                let [first, last] = [columns.clone().min().unwrap(), columns.max().unwrap()];
                assert!((8..=13).contains(&first) && (97..=102).contains(&last), "{kind:?} {line:?}: {first} {last}");
                assert!(arrow.hit_test([55.0, 40.5], 1.0));
                assert!(!arrow.hit_test([55.0, 60.0], 1.0));
            }
        }
        // Even the shortest arrow has a shape.
        for arrow in [ArrowKind::Modern, ArrowKind::Double, ArrowKind::Open, ArrowKind::Measure] {
            let arrow = ArrowAnnotation {
                start: [10, 40],
                end: [11, 40],
                color: 0xff0000,
                width: 12,
                style: MarkStyle { arrow, line: LineStyle::Dotted, shadow: true, radius: 0 },
            };
            render(DrawAnnotation::Arrow(arrow))?;
        }
        Ok(())
    }
}
