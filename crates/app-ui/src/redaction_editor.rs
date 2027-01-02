use crate::language::tr;
use crate::caption::{CaptionFonts, CaptionInput, TextAsset};
use crate::{CaptureWorkspace, CloseOverlay, capture_button};
use app_core::{
    ArrowAnnotation, CaptureOutputProfile, CapturedImage, FrameAnnotation, HighlightAnnotation,
    LensAnnotation, MarkPath, MarkStyle, NumberStyle, PixelRegion,
};
use crate::ui::{
    ActiveTheme as _, Button, Disableable as _, Selectable as _, Sizable as _, TITLE_BAR_HEIGHT,
    TitleBar,
};
use gpui::{
    App, Context, FocusHandle, IntoElement, KeyBinding, Render, Window, actions, div, img,
    prelude::*, px, rgb, rgba,
};
use gpui_base::TestSupportExt as _;
use std::sync::Arc;

mod stickers;
#[cfg(all(test, target_os = "windows"))]
pub(crate) use stickers::EMOJI;
mod toolbar;

const FOOTER_HEIGHT: f32 = 44.0;
const TOOLBAR_MARGIN: f32 = 8.0;
/// Room kept for the action pill so it never leaves the display.
const ACTIONS_WIDTH: f32 = 440.0;
const ACTIONS_HEIGHT: f32 = 40.0;
const TEXT_ENTRY_WIDTH: f32 = 320.0;
const TEXT_ENTRY_HEIGHT: f32 = 140.0;
/// Source distance for grabbing a crop edge, in window pixels.
const GRIP_REACH: f32 = 10.0;

fn editor_title_bar(origin: EditorOrigin, cx: &App) -> TitleBar {
    let workbench = crate::theme::current(cx).workbench;
    TitleBar::new()
        .when(workbench, |bar| bar.h(px(crate::ui::tokens::WORKBENCH_BAR)).bg(cx.theme().title_bar))
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr(if origin == EditorOrigin::Image { "Edit a copy" } else { "New screenshot" })),
        )
}

fn pen_point(position: [f32; 2], scale: f32, image: [u32; 2]) -> [u32; 2] {
    std::array::from_fn(|axis| {
        (position[axis] / scale)
            .floor()
            .clamp(0.0, (image[axis] - 1) as f32) as u32
    })
}
fn line_from_drag(
    start: [f32; 2],
    end: [f32; 2],
    viewport: [f32; 2],
    image: [u32; 2],
    color: u32,
    width: u8,
    snap: bool,
) -> Option<app_core::PenAnnotation> {
    let endpoints =
        ArrowAnnotation::from_drag_constrained(start, end, viewport, image, color, snap)?;
    let mut line = app_core::PenAnnotation::from_trace(&[endpoints.start, endpoints.end], color)?;
    line.width = width;
    Some(line)
}

fn pen_path(
    pen: &app_core::PenAnnotation,
    origin: gpui::Point<gpui::Pixels>,
    scale: f32,
) -> Option<gpui::Path> {
    let mut positions = pen.positions();
    let first = positions.next()?;
    let map = |point: [f32; 2]| {
        gpui::point(
            origin.x + px(point[0] * scale),
            origin.y + px(point[1] * scale),
        )
    };
    let mut builder = gpui::PathBuilder::stroke(px(f32::from(pen.width) * scale)).with_style(
        gpui::PathStyle::Stroke(gpui::StrokeOptions {
            line_width: f32::from(pen.width) * scale,
            miter_limit: 1.0,
            line_cap: if pen.round() { gpui::LineCap::Round } else { gpui::LineCap::Butt },
            line_join: if pen.round() { gpui::LineJoin::Round } else { gpui::LineJoin::Miter },
        }),
    );
    if let Some(dash) = pen.style.line.dash(pen.width) {
        builder = builder.dash_array(&dash.map(|length| px(length * scale)));
    }
    builder.move_to(map(first));
    for point in positions {
        builder.line_to(map(point));
    }
    builder.build().ok()
}

/// Shows a mark as the exported image will have it, its shadow first.
fn paint_mark(
    paths: &[MarkPath],
    color: u32,
    shadow: Option<(u32, f32)>,
    origin: gpui::Point<gpui::Pixels>,
    scale: f32,
    window: &mut Window,
) {
    for (color, distance) in shadow.into_iter().chain([(color << 8 | 0xff, 0.)]) {
        let map = |point: [f32; 2]| {
            origin + gpui::point(px((point[0] + distance) * scale), px((point[1] + distance) * scale))
        };
        for path in paths {
            let mut builder = match path.stroke {
                Some(width) => gpui::PathBuilder::stroke(px(width * scale)),
                None => gpui::PathBuilder::fill(),
            };
            if let Some(dash) = path.dash {
                builder = builder.dash_array(&dash.map(|length| px(length * scale)));
            }
            for contour in &path.contours {
                for (index, point) in contour.iter().enumerate() {
                    if index == 0 { builder.move_to(map(*point)) } else { builder.line_to(map(*point)) }
                }
                if path.closed {
                    builder.close();
                }
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, rgba(color));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OutputMode {
    CopyOnly,
    SaveOnly,
    SaveAndCopy,
    Upload,
}
impl OutputMode {
    pub fn copies(self) -> bool {
        matches!(self, Self::CopyOnly | Self::SaveAndCopy)
    }
    pub fn saves(self) -> bool {
        matches!(self, Self::SaveOnly | Self::SaveAndCopy)
    }
    pub fn uploads(self) -> bool {
        matches!(self, Self::Upload)
    }
    /// None for an upload, which reports by itself.
    pub fn profile(self) -> Option<CaptureOutputProfile> {
        match self {
            Self::CopyOnly => Some(CaptureOutputProfile::CopyOnly),
            Self::SaveOnly => Some(CaptureOutputProfile::SaveOnly),
            Self::SaveAndCopy => Some(CaptureOutputProfile::SaveAndCopy),
            Self::Upload => None,
        }
    }
}

fn clamp_pan(pan: [f32; 2], image: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|axis| {
        let limit = ((image[axis] - viewport[axis].max(1.0)) / 2.0).max(0.0);
        if pan[axis].is_finite() {
            pan[axis].clamp(-limit, limit)
        } else {
            0.0
        }
    })
}

actions!(
    redaction_editor,
    [
        UndoRedaction,
        RedoRedaction,
        DeleteAnnotation,
        DuplicateAnnotation
    ]
);

pub(super) fn bind_keys(cx: &mut App) {
    crate::caption::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            UndoRedaction,
            Some("RedactionEditor"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-shift-z"
            },
            RedoRedaction,
            Some("RedactionEditor"),
        ),
        KeyBinding::new("ctrl-y", RedoRedaction, Some("RedactionEditor")),
        KeyBinding::new("delete", DeleteAnnotation, Some("RedactionEditor")),
        KeyBinding::new("backspace", DeleteAnnotation, Some("RedactionEditor")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-d"
            } else {
                "ctrl-d"
            },
            DuplicateAnnotation,
            Some("RedactionEditor"),
        ),
    ]);
}

#[derive(Clone, Default)]
struct EditState {
    orientation: BaseOrientation,
    regions: Vec<PixelRegion>,
    frames: Vec<FrameAnnotation>,
    highlights: Vec<HighlightAnnotation>,
    pens: Vec<app_core::PenAnnotation>,
    arrows: Vec<ArrowAnnotation>,
    ellipses: Vec<FrameAnnotation>,
    pixelations: Vec<PixelRegion>,
    blurs: Vec<PixelRegion>,
    texts: Vec<Caption>,
    lenses: Vec<LensAnnotation>,
    pictures: Vec<Picture>,
    cuts: Vec<Cut>,
    order: Vec<Selected>,
    crop: Option<PixelRegion>,
    last_number: u16,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct BaseOrientation {
    turns: u8,
    mirrored: bool,
}

impl BaseOrientation {
    fn rotate(self) -> Self {
        Self {
            turns: (self.turns + if self.mirrored { 3 } else { 1 }) % 4,
            ..self
        }
    }
    fn flip(self, vertical: bool) -> Self {
        Self {
            turns: (self.turns + if vertical { 2 } else { 0 }) % 4,
            mirrored: !self.mirrored,
        }
    }
    fn relative_to(self, current: Self) -> Self {
        let turns = if current.mirrored {
            current.turns + 4 - self.turns
        } else {
            self.turns + 4 - current.turns
        };
        Self {
            turns: turns % 4,
            mirrored: self.mirrored != current.mirrored,
        }
    }
}

fn oriented_source(
    original: &CapturedImage,
    orientation: BaseOrientation,
    cancelled: impl Fn() -> bool,
) -> Result<CapturedImage, String> {
    if cancelled() {
        return Err("Image transformation canceled".into());
    }
    if orientation == BaseOrientation::default() {
        return Ok(original.clone());
    }
    let (width, height) = original.pixels.dimensions();
    app_core::validate_image_size(width, height).map_err(|e| e.to_string())?;
    let (out_width, out_height) = if orientation.turns.is_multiple_of(2) {
        (width, height)
    } else {
        (height, width)
    };
    let mut output = image::RgbaImage::new(out_width, out_height);
    for (y, row) in output.rows_mut().enumerate() {
        if cancelled() {
            return Err("Image transformation canceled".into());
        }
        let y = y as u32;
        for (x, pixel) in row.enumerate() {
            let x = if orientation.mirrored {
                out_width - 1 - x as u32
            } else {
                x as u32
            };
            let (sx, sy) = match orientation.turns {
                0 => (x, y),
                1 => (y, height - 1 - x),
                2 => (width - 1 - x, height - 1 - y),
                3 => (width - 1 - y, x),
                _ => unreachable!(),
            };
            *pixel = *original.pixels.get_pixel(sx, sy);
        }
    }
    let mut result = original.clone();
    result.width = out_width;
    result.height = out_height;
    result.pixels = Arc::new(output);
    result.display_geometry = None;
    result.desktop_layout = None;
    Ok(result)
}
#[derive(Default)]
struct RectEdits {
    current: EditState,
    past: Vec<EditState>,
    undone: Vec<EditState>,
}
impl std::ops::Deref for RectEdits {
    type Target = EditState;
    fn deref(&self) -> &EditState {
        &self.current
    }
}
impl std::ops::DerefMut for RectEdits {
    fn deref_mut(&mut self) -> &mut EditState {
        &mut self.current
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selected {
    Pen(usize),
    Highlight(usize),
    Text(usize),
    Blur(usize),
    Pixelation(usize),
    Redaction(usize),
    Frame(usize),
    Arrow(usize),
    Ellipse(usize),
    Lens(usize),
    Picture(usize),
    Cut(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeHandle {
    Corner([bool; 2]),
    ArrowStart,
    ArrowEnd,
    StrokeStart,
    StrokeEnd,
    BalloonTip,
}
impl EditState {
    fn marks(&self) -> usize {
        self.order.len()
            + self.regions.len()
            + self.pixelations.len()
            + self.blurs.len()
            + self.cuts.len()
    }
    /// Sides that must keep their proportion while the mark is resized.
    fn proportion(&self, selected: Selected) -> Option<[u32; 2]> {
        match selected {
            Selected::Lens(i) => self
                .lenses
                .get(i)
                .map(|lens| [lens.source.width, lens.source.height]),
            Selected::Picture(i) => self
                .pictures
                .get(i)
                .map(|picture| picture.asset.pixels.dimensions().into()),
            _ => None,
        }
    }
    /// Only the parts of a style that its kind of mark shows can be changed.
    fn style(&self, selected: Selected) -> Option<MarkStyle> {
        match selected {
            // An erased place stays a plain stroke.
            Selected::Pen(i) => self.pens.get(i).filter(|pen| !pen.round()).map(|pen| pen.style),
            Selected::Frame(i) => self.frames.get(i).map(|mark| mark.style),
            Selected::Ellipse(i) => self.ellipses.get(i).map(|mark| mark.style),
            Selected::Arrow(i) => self.arrows.get(i).map(|mark| mark.style),
            _ => None,
        }
    }
    /// A copied part has neither color nor steps of enlargement.
    fn lens_with_frame(&self, index: usize) -> Option<&LensAnnotation> {
        self.lenses.get(index).filter(|lens| !lens.is_copy())
    }
    fn lens_zoom(&self, selected: Selected) -> Option<u32> {
        let Selected::Lens(i) = selected else {
            return None;
        };
        self.lens_with_frame(i)
            .map(|lens| (lens.area.width as f32 / lens.source.width as f32).round() as u32)
    }
    fn filled(&self, selected: Selected) -> Option<bool> {
        match selected {
            Selected::Frame(i) => self.frames.get(i).map(|shape| shape.filled),
            Selected::Ellipse(i) => self.ellipses.get(i).map(|shape| shape.filled),
            _ => None,
        }
    }
    fn text_mask_bytes(&self) -> usize {
        self.texts
            .iter()
            .map(|text| text.asset.stamp.mask.len())
            .sum()
    }
    fn duplicate_target(&self, selected: Selected) -> Result<Selected, &'static str> {
        self.bounds(selected)
            .ok_or("Select an existing mark to duplicate.")?;
        if self.marks() >= 100 {
            return Err("The document already has 100 marks. Remove a mark before duplicating.");
        }
        match selected {
            Selected::Pen(i)
                if self.pen_points() + self.pens[i].points.len()
                    > app_core::MAX_DOCUMENT_PEN_POINTS =>
            {
                Err("Pen point limit reached. Remove a stroke before duplicating.")
            }
            Selected::Text(i)
                if self.text_mask_bytes() + self.texts[i].asset.stamp.mask.len()
                    > 4 * 1024 * 1024 =>
            {
                Err("Text export limit reached. Remove a label before duplicating.")
            }
            Selected::Pen(_) => Ok(Selected::Pen(self.pens.len())),
            Selected::Text(_) => Ok(Selected::Text(self.texts.len())),
            Selected::Frame(_) => Ok(Selected::Frame(self.frames.len())),
            Selected::Arrow(_) => Ok(Selected::Arrow(self.arrows.len())),
            Selected::Ellipse(_) => Ok(Selected::Ellipse(self.ellipses.len())),
            Selected::Highlight(_) => Ok(Selected::Highlight(self.highlights.len())),
            Selected::Redaction(_) => Ok(Selected::Redaction(self.regions.len())),
            Selected::Blur(_) => Ok(Selected::Blur(self.blurs.len())),
            Selected::Pixelation(_) => Ok(Selected::Pixelation(self.pixelations.len())),
            Selected::Lens(_) => Ok(Selected::Lens(self.lenses.len())),
            Selected::Picture(_) => Ok(Selected::Picture(self.pictures.len())),
            Selected::Cut(_) => Ok(Selected::Cut(self.cuts.len())),
        }
    }
    fn stroke_width(&self, selected: Selected) -> Option<u8> {
        match selected {
            Selected::Pen(i) => self.pens.get(i).map(|mark| mark.width),
            Selected::Frame(i) => self.frames.get(i).map(|mark| mark.width),
            Selected::Ellipse(i) => self.ellipses.get(i).map(|mark| mark.width),
            Selected::Arrow(i) => self.arrows.get(i).map(|mark| mark.width),
            Selected::Lens(i) => self.lens_with_frame(i).map(|mark| mark.width),
            _ => None,
        }
    }
    fn pen_points(&self) -> usize {
        self.pens.iter().map(|pen| pen.points.len()).sum()
    }
    fn layer_target(&self, selected: Selected, forward: bool) -> Option<(usize, usize)> {
        let index = self.order.iter().position(|item| *item == selected)?;
        let target = if forward {
            index.checked_add(1)?
        } else {
            index.checked_sub(1)?
        };
        (target < self.order.len()).then_some((index, target))
    }
    fn ordered_annotations(&self) -> Vec<app_core::DrawAnnotation> {
        self.order
            .iter()
            .map(|selected| match *selected {
                Selected::Pen(i) => app_core::DrawAnnotation::Pen(self.pens[i].clone()),
                Selected::Highlight(i) => app_core::DrawAnnotation::Highlight(self.highlights[i]),
                Selected::Frame(i) => app_core::DrawAnnotation::Frame(self.frames[i]),
                Selected::Arrow(i) => app_core::DrawAnnotation::Arrow(self.arrows[i]),
                Selected::Ellipse(i) => app_core::DrawAnnotation::Ellipse(self.ellipses[i]),
                Selected::Text(i) => {
                    let mut stamp = self.texts[i].asset.stamp.clone();
                    stamp.area = self.texts[i].area;
                    match self.texts[i].balloon() {
                        Some(balloon) => app_core::DrawAnnotation::Balloon(balloon, stamp),
                        None => app_core::DrawAnnotation::Text(stamp),
                    }
                }
                Selected::Lens(i) => app_core::DrawAnnotation::Lens(self.lenses[i]),
                Selected::Picture(i) => {
                    app_core::DrawAnnotation::Picture(app_core::PictureAnnotation {
                        area: self.pictures[i].area,
                        pixels: self.pictures[i].asset.pixels.clone(),
                    })
                }
                _ => unreachable!("source effects and redactions have fixed layers"),
            })
            .collect()
    }
    fn color(&self, selected: Selected) -> Option<u32> {
        match selected {
            Selected::Pen(i) => self.pens.get(i).map(|pen| pen.color),
            Selected::Highlight(i) => self.highlights.get(i).map(|mark| mark.color),
            Selected::Frame(i) => self.frames.get(i).map(|mark| mark.color),
            Selected::Arrow(i) => self.arrows.get(i).map(|mark| mark.color),
            Selected::Ellipse(i) => self.ellipses.get(i).map(|mark| mark.color),
            Selected::Lens(i) => self.lens_with_frame(i).map(|mark| mark.color),
            Selected::Picture(_)
            | Selected::Cut(_)
            | Selected::Redaction(_)
            | Selected::Pixelation(_)
            | Selected::Blur(_)
            | Selected::Text(_) => None,
        }
    }
    fn handle_at(
        &self,
        selected: Selected,
        point: [f32; 2],
        tolerance: f32,
    ) -> Option<ResizeHandle> {
        self.handles(selected)
            .into_iter()
            .map(|(handle, position)| {
                (
                    handle,
                    (position[0] - point[0]).hypot(position[1] - point[1]),
                )
            })
            .filter(|(_, distance)| *distance <= tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(handle, _)| handle)
    }
    fn handles(&self, selected: Selected) -> Vec<(ResizeHandle, [f32; 2])> {
        if let Selected::Pen(i) = selected
            && let Some(pen) = self.pens.get(i).filter(|pen| pen.points.len() == 2)
        {
            return [ResizeHandle::StrokeStart, ResizeHandle::StrokeEnd]
                .into_iter()
                .zip(pen.positions())
                .collect();
        }
        if let Selected::Arrow(i) = selected {
            return self.arrows.get(i).map_or_else(Vec::new, |arrow| {
                vec![
                    (
                        ResizeHandle::ArrowStart,
                        arrow.start.map(|v| v as f32 + 0.5),
                    ),
                    (ResizeHandle::ArrowEnd, arrow.end.map(|v| v as f32 + 0.5)),
                ]
            });
        }
        let tip = match selected {
            Selected::Text(i) => self.texts.get(i).and_then(|text| text.balloon),
            _ => None,
        }
        .map(|balloon| (ResizeHandle::BalloonTip, balloon.tip.map(|v| v as f32 + 0.5)));
        self.bounds(selected).map_or_else(Vec::new, |area| {
            [[false, false], [true, false], [true, true], [false, true]]
                .map(|corner| {
                    (
                        ResizeHandle::Corner(corner),
                        [
                            (area.x + if corner[0] { area.width } else { 0 }) as f32,
                            (area.y + if corner[1] { area.height } else { 0 }) as f32,
                        ],
                    )
                })
                .into_iter()
                .chain(tip)
                .collect()
        })
    }
    fn resize(
        &mut self,
        selected: Selected,
        handle: ResizeHandle,
        delta: [f32; 2],
        image: [u32; 2],
    ) -> bool {
        if image.contains(&0) || delta.iter().any(|v| !v.is_finite()) {
            return false;
        }
        if let Selected::Pen(i) = selected
            && matches!(handle, ResizeHandle::StrokeStart | ResizeHandle::StrokeEnd)
        {
            let Some(pen) = self.pens.get(i).filter(|pen| pen.points.len() == 2) else {
                return false;
            };
            let mut endpoints = [[0u32; 2]; 2];
            for (output, point) in endpoints.iter_mut().zip(pen.positions()) {
                *output = std::array::from_fn(|axis| {
                    (point[axis] - 0.5)
                        .round()
                        .clamp(0.0, (image[axis] - 1) as f32) as u32
                });
            }
            let moving = if handle == ResizeHandle::StrokeStart {
                0
            } else {
                1
            };
            let next = std::array::from_fn(|axis| {
                i64::from(endpoints[moving][axis])
                    .saturating_add(delta[axis].round() as i64)
                    .clamp(0, i64::from(image[axis]) - 1) as u32
            });
            if next == endpoints[moving] || next == endpoints[1 - moving] {
                return false;
            }
            endpoints[moving] = next;
            let Some(mut updated) = app_core::PenAnnotation::from_trace(&endpoints, pen.color)
            else {
                return false;
            };
            updated.width = pen.width;
            self.pens[i] = updated;
            return true;
        }
        if let Selected::Arrow(i) = selected {
            let Some(arrow) = self.arrows.get_mut(i) else {
                return false;
            };
            let (point, opposite) = match handle {
                ResizeHandle::ArrowStart => (&mut arrow.start, arrow.end),
                ResizeHandle::ArrowEnd => (&mut arrow.end, arrow.start),
                _ => return false,
            };
            let next = std::array::from_fn(|axis| {
                i64::from(point[axis])
                    .saturating_add(delta[axis].round() as i64)
                    .clamp(0, i64::from(image[axis]) - 1) as u32
            });
            if next == opposite || next == *point {
                return false;
            }
            *point = next;
            return true;
        }
        if let Selected::Text(i) = selected
            && handle == ResizeHandle::BalloonTip
        {
            let Some(balloon) = self.texts.get_mut(i).and_then(|text| text.balloon.as_mut())
            else {
                return false;
            };
            let next = std::array::from_fn(|axis| {
                i64::from(balloon.tip[axis])
                    .saturating_add(delta[axis].round() as i64)
                    .clamp(0, i64::from(image[axis]) - 1) as u32
            });
            return std::mem::replace(&mut balloon.tip, next) != next;
        }
        let ResizeHandle::Corner(corner) = handle else {
            return false;
        };
        let Some(area) = self.bounds(selected) else {
            return false;
        };
        let mut next = area;
        for axis in 0..2 {
            let (origin, extent) = if axis == 0 {
                (area.x, area.width)
            } else {
                (area.y, area.height)
            };
            let fixed = if corner[axis] {
                origin
            } else {
                origin + extent
            };
            let moving = if corner[axis] {
                origin + extent
            } else {
                origin
            };
            let target = i64::from(moving) + delta[axis].round() as i64;
            let target = if corner[axis] {
                target.clamp(i64::from(fixed) + 1, i64::from(image[axis]))
            } else {
                target.clamp(0, i64::from(fixed) - 1)
            } as u32;
            let (start, length) = (fixed.min(target), fixed.abs_diff(target));
            if axis == 0 {
                next.x = start;
                next.width = length;
            } else {
                next.y = start;
                next.height = length;
            }
        }
        if let Some(proportion) = self.proportion(selected) {
            next = keep_proportion(area, next, corner, proportion, image);
        }
        if let Selected::Cut(i) = selected {
            next = Cut::new(self.cuts[i].vertical, next, image).area;
        }
        if next == area {
            return false;
        }
        match selected {
            Selected::Lens(i) => self.lenses[i].area = next,
            Selected::Picture(i) => self.pictures[i].area = next,
            Selected::Cut(i) => self.cuts[i].area = next,
            Selected::Redaction(i) => self.regions[i] = next,
            Selected::Pixelation(i) => self.pixelations[i] = next,
            Selected::Blur(i) => self.blurs[i] = next,
            Selected::Text(i) => self.texts[i].area = next,
            Selected::Frame(i) => self.frames[i].area = next,
            Selected::Highlight(i) => self.highlights[i].area = next,
            Selected::Pen(i) => self.pens[i].area = next,
            Selected::Ellipse(i) => self.ellipses[i].area = next,
            Selected::Arrow(_) => unreachable!(),
        }
        true
    }
    fn transform(
        &mut self,
        selected: Selected,
        handle: Option<ResizeHandle>,
        delta: [f32; 2],
        image: [u32; 2],
    ) -> bool {
        match handle {
            Some(handle) => self.resize(selected, handle, delta, image),
            None => self.translate(selected, delta, image),
        }
    }
    fn bounds(&self, selected: Selected) -> Option<PixelRegion> {
        match selected {
            Selected::Redaction(i) => self.regions.get(i).copied(),
            Selected::Pixelation(i) => self.pixelations.get(i).copied(),
            Selected::Blur(i) => self.blurs.get(i).copied(),
            Selected::Text(i) => self.texts.get(i).map(|text| text.area),
            Selected::Frame(i) => self.frames.get(i).map(|item| item.area),
            Selected::Highlight(i) => self.highlights.get(i).map(|item| item.area),
            Selected::Pen(i) => self.pens.get(i).map(|pen| pen.area),
            Selected::Ellipse(i) => self.ellipses.get(i).map(|item| item.area),
            Selected::Lens(i) => self.lenses.get(i).map(|item| item.area),
            Selected::Picture(i) => self.pictures.get(i).map(|item| item.area),
            Selected::Cut(i) => self.cuts.get(i).map(|item| item.area),
            Selected::Arrow(i) => self.arrows.get(i).map(|item| PixelRegion {
                x: item.start[0].min(item.end[0]),
                y: item.start[1].min(item.end[1]),
                width: item.start[0].abs_diff(item.end[0]) + 1,
                height: item.start[1].abs_diff(item.end[1]) + 1,
            }),
        }
    }
    fn pick(&self, point: [f32; 2], tolerance: f32) -> Option<Selected> {
        // Match the existing paint order, checking the visible foreground first.
        let candidates = (0..self.cuts.len())
            .rev()
            .map(Selected::Cut)
            .chain((0..self.regions.len()).rev().map(Selected::Redaction))
            .chain(self.order.iter().rev().copied())
            .chain((0..self.pixelations.len()).rev().map(Selected::Pixelation))
            .chain((0..self.blurs.len()).rev().map(Selected::Blur));
        candidates.into_iter().find(|selected| {
            let area = self.bounds(*selected).unwrap();
            let x = point[0] - area.x as f32;
            let y = point[1] - area.y as f32;
            let w = area.width as f32;
            let h = area.height as f32;
            let margin = tolerance
                + match *selected {
                    Selected::Pen(index) => f32::from(self.pens[index].width) / 2.0,
                    Selected::Arrow(index) => f32::from(self.arrows[index].width) * 7.0 / 3.0,
                    Selected::Text(index) => self.texts[index].padding(),
                    _ => 0.0,
                };
            if x < -margin || y < -margin || x > w + margin || y > h + margin {
                return false;
            }
            match *selected {
                Selected::Pen(i) => {
                    self.pens[i].distance(point) <= f32::from(self.pens[i].width) / 2.0 + tolerance
                }
                Selected::Redaction(_)
                | Selected::Pixelation(_)
                | Selected::Blur(_)
                | Selected::Lens(_)
                | Selected::Picture(_)
                | Selected::Cut(_)
                | Selected::Highlight(_) => x >= 0.0 && y >= 0.0 && x < w && y < h,
                Selected::Text(i) => {
                    let pad = self.texts[i].padding();
                    x >= -pad && y >= -pad && x < w + pad && y < h + pad
                }
                Selected::Frame(i) => {
                    if self.frames[i].filled {
                        x >= 0.0 && y >= 0.0 && x < w && y < h
                    } else {
                        x.min(w - x).min(y.min(h - y))
                            <= f32::from(self.frames[i].width) + tolerance
                    }
                }
                Selected::Ellipse(i) => {
                    let width = f32::from(self.ellipses[i].width);
                    let rx = w / 2.0;
                    let ry = h / 2.0;
                    let outer = ((x - rx) / (rx + tolerance)).powi(2)
                        + ((y - ry) / (ry + tolerance)).powi(2);
                    let inner = if !self.ellipses[i].filled
                        && rx > width + tolerance
                        && ry > width + tolerance
                    {
                        ((x - rx) / (rx - width - tolerance)).powi(2)
                            + ((y - ry) / (ry - width - tolerance)).powi(2)
                    } else {
                        2.0
                    };
                    outer <= 1.0 && inner >= 1.0
                }
                Selected::Arrow(i) => self.arrows[i].hit_test(point, tolerance),
            }
        })
    }
    fn translate(&mut self, selected: Selected, delta: [f32; 2], image: [u32; 2]) -> bool {
        let Some(area) = self.bounds(selected) else {
            return false;
        };
        let delta: [i64; 2] = std::array::from_fn(|axis| {
            let (origin, extent) = if axis == 0 {
                (area.x, area.width)
            } else {
                (area.y, area.height)
            };
            (delta[axis].round() as i64).clamp(
                -i64::from(origin),
                i64::from(image[axis]) - i64::from(origin) - i64::from(extent),
            )
        });
        if delta == [0, 0] {
            return false;
        }
        let shift = |value: u32, axis: usize| (i64::from(value) + delta[axis]) as u32;
        match selected {
            Selected::Arrow(i) => {
                let arrow = &mut self.arrows[i];
                for point in [&mut arrow.start, &mut arrow.end] {
                    *point = [shift(point[0], 0), shift(point[1], 1)];
                }
            }
            _ => {
                let area = match selected {
                    Selected::Redaction(i) => &mut self.regions[i],
                    Selected::Pixelation(i) => &mut self.pixelations[i],
                    Selected::Blur(i) => &mut self.blurs[i],
                    Selected::Text(i) => &mut self.texts[i].area,
                    Selected::Frame(i) => &mut self.frames[i].area,
                    Selected::Highlight(i) => &mut self.highlights[i].area,
                    Selected::Pen(i) => &mut self.pens[i].area,
                    Selected::Ellipse(i) => &mut self.ellipses[i].area,
                    Selected::Lens(i) => &mut self.lenses[i].area,
                    Selected::Picture(i) => &mut self.pictures[i].area,
                    Selected::Cut(i) => &mut self.cuts[i].area,
                    _ => unreachable!(),
                };
                area.x = shift(area.x, 0);
                area.y = shift(area.y, 1);
            }
        }
        true
    }
}
impl RectEdits {
    fn duplicate(&mut self, selected: Selected, image: [u32; 2]) -> Result<Selected, &'static str> {
        let target = self.duplicate_target(selected)?;
        let area = self.bounds(selected).unwrap();
        if area
            .x
            .checked_add(area.width)
            .is_none_or(|right| right > image[0])
            || area
                .y
                .checked_add(area.height)
                .is_none_or(|bottom| bottom > image[1])
        {
            return Err("The selected mark is outside the image.");
        }
        let delta = std::array::from_fn(|axis| {
            let (origin, extent) = if axis == 0 {
                (area.x, area.width)
            } else {
                (area.y, area.height)
            };
            let available = image[axis] - origin - extent;
            if available >= 10 {
                10.0
            } else if origin >= 10 {
                -10.0
            } else {
                available as f32
            }
        });
        self.checkpoint();
        match selected {
            Selected::Pen(i) => {
                let copy = self.pens[i].clone();
                self.pens.push(copy);
            }
            Selected::Text(i) => {
                let copy = self.texts[i].clone();
                self.texts.push(copy);
            }
            Selected::Frame(i) => {
                let copy = self.frames[i];
                self.frames.push(copy);
            }
            Selected::Arrow(i) => {
                let copy = self.arrows[i];
                self.arrows.push(copy);
            }
            Selected::Ellipse(i) => {
                let copy = self.ellipses[i];
                self.ellipses.push(copy);
            }
            Selected::Highlight(i) => {
                let copy = self.highlights[i];
                self.highlights.push(copy);
            }
            Selected::Redaction(i) => {
                let copy = self.regions[i];
                self.regions.push(copy);
            }
            Selected::Blur(i) => {
                let copy = self.blurs[i];
                self.blurs.push(copy);
            }
            Selected::Pixelation(i) => {
                let copy = self.pixelations[i];
                self.pixelations.push(copy);
            }
            Selected::Lens(i) => {
                let copy = self.lenses[i];
                self.lenses.push(copy);
            }
            Selected::Picture(i) => {
                let copy = self.pictures[i].clone();
                self.pictures.push(copy);
            }
            Selected::Cut(i) => {
                let copy = self.cuts[i];
                self.cuts.push(copy);
            }
        }
        if self.order.contains(&selected) {
            self.order.push(target);
        }
        self.current.translate(target, delta, image);
        Ok(target)
    }
    fn add_pen(&mut self, pen: app_core::PenAnnotation) -> bool {
        if self.marks()
            < 100
            && self.pen_points() + pen.points.len() <= app_core::MAX_DOCUMENT_PEN_POINTS
        {
            self.checkpoint();
            let index = self.pens.len();
            self.order.push(Selected::Pen(index));
            self.pens.push(pen);
            true
        } else {
            false
        }
    }
    fn add_highlight(&mut self, highlight: HighlightAnnotation) {
        if self.marks() < 100 {
            self.checkpoint();
            let index = self.highlights.len();
            self.order.push(Selected::Highlight(index));
            self.highlights.push(highlight);
        }
    }
    fn shift_layer(&mut self, selected: Selected, forward: bool) {
        if let Some((from, to)) = self.layer_target(selected, forward) {
            self.checkpoint();
            self.order.swap(from, to);
        }
    }
    fn set_highlight_opacity(&mut self, selected: Selected, opacity: u8) {
        let Selected::Highlight(index) = selected else {
            return;
        };
        if opacity == 0
            || self
                .highlights
                .get(index)
                .is_none_or(|mark| mark.opacity == opacity)
        {
            return;
        }
        self.checkpoint();
        self.highlights[index].opacity = opacity;
    }
    fn set_filled(&mut self, selected: Selected, filled: bool) {
        if self
            .filled(selected)
            .is_none_or(|previous| previous == filled)
        {
            return;
        }
        self.checkpoint();
        match selected {
            Selected::Frame(i) => self.frames[i].filled = filled,
            Selected::Ellipse(i) => self.ellipses[i].filled = filled,
            _ => unreachable!(),
        }
    }
    fn set_style(&mut self, selected: Selected, style: MarkStyle) {
        if self.style(selected).is_none_or(|previous| previous == style) {
            return;
        }
        self.checkpoint();
        match selected {
            Selected::Pen(i) => self.pens[i].style = style,
            Selected::Frame(i) => self.frames[i].style = style,
            Selected::Ellipse(i) => self.ellipses[i].style = style,
            Selected::Arrow(i) => self.arrows[i].style = style,
            _ => unreachable!(),
        }
    }
    fn set_stroke_width(&mut self, selected: Selected, width: u8) {
        let most = if matches!(selected, Selected::Pen(_)) { app_core::MAX_PEN_WIDTH } else { 12 };
        if !(1..=most).contains(&width)
            || self
                .stroke_width(selected)
                .is_none_or(|previous| previous == width)
        {
            return;
        }
        self.checkpoint();
        match selected {
            Selected::Pen(i) => self.pens[i].width = width,
            Selected::Frame(i) => self.frames[i].width = width,
            Selected::Ellipse(i) => self.ellipses[i].width = width,
            Selected::Arrow(i) => self.arrows[i].width = width,
            Selected::Lens(i) => self.lenses[i].width = width,
            _ => unreachable!(),
        }
    }
    fn set_text(&mut self, text: Caption, index: Option<usize>) -> bool {
        let replaced_bytes = index
            .and_then(|i| self.texts.get(i))
            .map_or(0, |text| text.asset.stamp.mask.len());
        if self.text_mask_bytes() - replaced_bytes + text.asset.stamp.mask.len() > 4 * 1024 * 1024 {
            return false;
        }
        if let Some(index) = index {
            if index >= self.texts.len() {
                return false;
            }
            self.checkpoint();
            self.texts[index] = text;
        } else if self.marks() < 100 {
            self.checkpoint();
            let index = self.texts.len();
            self.order.push(Selected::Text(index));
            self.texts.push(text);
        } else {
            return false;
        }
        true
    }
    fn add_number(&mut self, caption: Caption) -> bool {
        let Some(number) = self.last_number.checked_add(1) else {
            return false;
        };
        if self.marks() >= 100 {
            return false;
        }
        if !self.set_text(caption, None) {
            return false;
        }
        self.last_number = number;
        true
    }
    fn restart_numbers(&mut self) {
        if self.last_number != 0 {
            self.checkpoint();
            self.last_number = 0;
        }
    }
    /// `same_change` belongs to the color before it, so one undo takes both back.
    fn set_color(&mut self, selected: Selected, color: u32, same_change: bool) {
        let Some(previous) = self.color(selected) else {
            return;
        };
        if previous == color || color > 0xffffff {
            return;
        }
        if !same_change {
            self.checkpoint();
        }
        match selected {
            Selected::Frame(i) => self.frames[i].color = color,
            Selected::Highlight(i) => self.highlights[i].color = color,
            Selected::Pen(i) => self.pens[i].color = color,
            Selected::Arrow(i) => self.arrows[i].color = color,
            Selected::Ellipse(i) => self.ellipses[i].color = color,
            Selected::Lens(i) => self.lenses[i].color = color,
            Selected::Picture(_)
            | Selected::Cut(_)
            | Selected::Redaction(_)
            | Selected::Pixelation(_)
            | Selected::Blur(_)
            | Selected::Text(_) => unreachable!(),
        }
    }
    fn snapshot(&self) -> EditState {
        self.current.clone()
    }
    fn checkpoint(&mut self) {
        if self.past.len() == 100 {
            self.past.remove(0);
        }
        self.past.push(self.snapshot());
        self.undone.clear();
    }
    fn restore(&mut self, state: EditState) {
        self.current = state;
    }
    fn transform_selected(
        &mut self,
        selected: Selected,
        handle: Option<ResizeHandle>,
        delta: [f32; 2],
        image: [u32; 2],
    ) {
        let mut next = self.snapshot();
        if next.transform(selected, handle, delta, image) {
            self.checkpoint();
            self.current = next;
        }
    }
    fn delete_selected(&mut self, selected: Selected) {
        if self.bounds(selected).is_none() {
            return;
        }
        self.checkpoint();
        self.order.retain(|item| *item != selected);
        for item in &mut self.order {
            *item = match (*item, selected) {
                (Selected::Pen(i), Selected::Pen(removed)) if i > removed => Selected::Pen(i - 1),
                (Selected::Highlight(i), Selected::Highlight(removed)) if i > removed => {
                    Selected::Highlight(i - 1)
                }
                (Selected::Frame(i), Selected::Frame(removed)) if i > removed => {
                    Selected::Frame(i - 1)
                }
                (Selected::Arrow(i), Selected::Arrow(removed)) if i > removed => {
                    Selected::Arrow(i - 1)
                }
                (Selected::Ellipse(i), Selected::Ellipse(removed)) if i > removed => {
                    Selected::Ellipse(i - 1)
                }
                (Selected::Text(i), Selected::Text(removed)) if i > removed => {
                    Selected::Text(i - 1)
                }
                (Selected::Lens(i), Selected::Lens(removed)) if i > removed => {
                    Selected::Lens(i - 1)
                }
                (Selected::Picture(i), Selected::Picture(removed)) if i > removed => {
                    Selected::Picture(i - 1)
                }
                _ => *item,
            };
        }
        match selected {
            Selected::Redaction(i) => {
                self.regions.remove(i);
            }
            Selected::Pixelation(i) => {
                self.pixelations.remove(i);
            }
            Selected::Blur(i) => {
                self.blurs.remove(i);
            }
            Selected::Text(i) => {
                self.texts.remove(i);
            }
            Selected::Frame(i) => {
                self.frames.remove(i);
            }
            Selected::Highlight(i) => {
                self.highlights.remove(i);
            }
            Selected::Pen(i) => {
                self.pens.remove(i);
            }
            Selected::Arrow(i) => {
                self.arrows.remove(i);
            }
            Selected::Ellipse(i) => {
                self.ellipses.remove(i);
            }
            Selected::Lens(i) => {
                self.lenses.remove(i);
            }
            Selected::Picture(i) => {
                self.pictures.remove(i);
            }
            Selected::Cut(i) => {
                self.cuts.remove(i);
            }
        }
    }
    fn add(&mut self, region: PixelRegion) {
        if self.marks() < 100 {
            self.checkpoint();
            self.regions.push(region);
        }
    }
    fn add_frame(&mut self, frame: FrameAnnotation) {
        if self.marks() < 100 {
            self.checkpoint();
            let index = self.frames.len();
            self.order.push(Selected::Frame(index));
            self.frames.push(frame);
        }
    }
    fn add_arrow(&mut self, arrow: ArrowAnnotation) {
        if self.marks() < 100 {
            self.checkpoint();
            let index = self.arrows.len();
            self.order.push(Selected::Arrow(index));
            self.arrows.push(arrow);
        }
    }
    fn add_ellipse(&mut self, ellipse: FrameAnnotation) {
        if self.marks() < 100 {
            self.checkpoint();
            let index = self.ellipses.len();
            self.order.push(Selected::Ellipse(index));
            self.ellipses.push(ellipse);
        }
    }
    fn add_lens(&mut self, lens: LensAnnotation) {
        if self.marks() < 100 {
            self.checkpoint();
            let index = self.lenses.len();
            self.order.push(Selected::Lens(index));
            self.lenses.push(lens);
        }
    }
    fn add_cut(&mut self, cut: Cut) {
        if self.marks() < 100 {
            self.checkpoint();
            self.cuts.push(cut);
        }
    }
    fn set_lens_zoom(&mut self, selected: Selected, zoom: u32, image: [u32; 2]) {
        let Selected::Lens(index) = selected else {
            return;
        };
        let Some(lens) = self.lenses.get(index) else {
            return;
        };
        let area = LensAnnotation::placed(lens.source, lens.area, zoom as f32, image);
        if area != lens.area {
            self.checkpoint();
            self.lenses[index].area = area;
        }
    }
    fn add_picture(&mut self, picture: Picture) -> Option<Selected> {
        if self.marks() >= 100 {
            return None;
        }
        self.checkpoint();
        let selected = Selected::Picture(self.pictures.len());
        self.order.push(selected);
        self.pictures.push(picture);
        Some(selected)
    }
    fn add_pixelation(&mut self, area: PixelRegion) {
        if self.marks() < 100 {
            self.checkpoint();
            self.pixelations.push(area);
        }
    }
    fn add_blur(&mut self, area: PixelRegion) {
        if self.marks() < 100 {
            self.checkpoint();
            self.blurs.push(area);
        }
    }
    fn set_crop(&mut self, crop: Option<PixelRegion>) {
        if self.crop != crop {
            self.checkpoint();
            self.crop = crop;
        }
    }
    fn undo(&mut self) {
        if let Some(state) = self.past.pop() {
            self.undone.push(self.snapshot());
            self.restore(state);
        }
    }
    fn redo(&mut self) {
        if let Some(state) = self.undone.pop() {
            self.past.push(self.snapshot());
            self.restore(state);
        }
    }
    fn reset(&mut self) {
        self.orientation = BaseOrientation::default();
        self.regions.clear();
        self.frames.clear();
        self.highlights.clear();
        self.pens.clear();
        self.arrows.clear();
        self.ellipses.clear();
        self.pixelations.clear();
        self.blurs.clear();
        self.texts.clear();
        self.lenses.clear();
        self.pictures.clear();
        self.cuts.clear();
        self.order.clear();
        self.crop = None;
        self.last_number = 0;
        self.past.clear();
        self.undone.clear();
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Line,
    Spotlight,
    Number,
    Pen,
    Highlight,
    Text,
    Blur,
    Pixelate,
    Select,
    Redact,
    Crop,
    Frame,
    Arrow,
    Ellipse,
    Balloon,
    Lens,
    Picture,
    Cut,
    Copy,
    Sticker,
    Eraser,
}

// Each group shares a purpose; keep the order identical in both editors.
const TOOLBAR_TOOLS: [(Tool, &str, &str, bool); 21] = [
    (Tool::Select, "tool-select", "Select (V)", false),
    (Tool::Crop, "tool-crop", "Crop (C)", false),
    (Tool::Cut, "tool-cut", "Cut out a strip (O)", false),
    (Tool::Frame, "tool-frame", "Rectangle (R)", true),
    (Tool::Ellipse, "tool-ellipse", "Ellipse (E)", false),
    (Tool::Line, "tool-line", "Line (L)", false),
    (Tool::Arrow, "tool-arrow", "Arrow (A)", false),
    (Tool::Pen, "tool-pen", "Pen (D)", false),
    (Tool::Text, "tool-text", "Text (T)", true),
    (Tool::Balloon, "tool-balloon", "Speech balloon (U)", false),
    (Tool::Number, "tool-number", "Number (N)", false),
    (Tool::Highlight, "tool-highlight", "Highlight (H)", false),
    (Tool::Spotlight, "tool-spotlight", "Spotlight (S)", false),
    (Tool::Lens, "tool-lens", "Magnify (M)", false),
    (Tool::Copy, "tool-copy", "Copy a part (K)", false),
    (Tool::Picture, "tool-picture", "Insert image (I)", false),
    (Tool::Sticker, "tool-sticker", "Mouse pointer and emoji (G)", false),
    (Tool::Redact, "tool-redact", "Redact (X)", true),
    (Tool::Pixelate, "tool-pixelate", "Pixelate (P)", false),
    (Tool::Blur, "tool-blur", "Blur (B)", false),
    (Tool::Eraser, "tool-eraser", "Smart eraser (J)", false),
];

/// Tools of one kind share a place in the toolbar; the row below offers the others.
const FAMILIES: [&[Tool]; 4] = [
    &[Tool::Frame, Tool::Ellipse],
    &[Tool::Arrow, Tool::Line],
    &[Tool::Lens, Tool::Copy],
    &[Tool::Redact, Tool::Pixelate, Tool::Blur, Tool::Eraser],
];

fn family(tool: Tool) -> Option<usize> {
    FAMILIES.iter().position(|family| family.contains(&tool))
}

fn tool_icon(cx: &App, tool: Tool) -> crate::ui::Icon {
    let id = TOOLBAR_TOOLS
        .iter()
        .find(|(candidate, _, _, _)| *candidate == tool)
        .map(|(_, id, _, _)| *id)
        .unwrap_or("tool-select");
    crate::workspace::ui_icon(cx, id, 18.)
}

impl Tool {
    /// Drawn point by point instead of from one corner to the other.
    fn freehand(self) -> bool {
        matches!(self, Self::Pen | Self::Eraser)
    }
    fn shortcut(key: &str) -> Option<Self> {
        match key {
            "l" => Some(Self::Line),
            "v" => Some(Self::Select),
            "x" => Some(Self::Redact),
            "c" => Some(Self::Crop),
            "r" => Some(Self::Frame),
            "a" => Some(Self::Arrow),
            "e" => Some(Self::Ellipse),
            "p" => Some(Self::Pixelate),
            "b" => Some(Self::Blur),
            "t" => Some(Self::Text),
            "n" => Some(Self::Number),
            "h" => Some(Self::Highlight),
            "s" => Some(Self::Spotlight),
            "d" => Some(Self::Pen),
            "u" => Some(Self::Balloon),
            "m" => Some(Self::Lens),
            "i" => Some(Self::Picture),
            "o" => Some(Self::Cut),
            "k" => Some(Self::Copy),
            "g" => Some(Self::Sticker),
            "j" => Some(Self::Eraser),
            _ => None,
        }
    }
}
pub(super) fn nudge_delta(key: &str, shift: bool) -> Option<[f32; 2]> {
    let step = if shift { 10.0 } else { 1.0 };
    match key {
        "left" => Some([-step, 0.0]),
        "right" => Some([step, 0.0]),
        "up" => Some([0.0, -step]),
        "down" => Some([0.0, step]),
        _ => None,
    }
}

/// Where the pixels come from decides the surroundings and what an unchanged image may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditorOrigin {
    /// A copy of an image that already exists elsewhere.
    Image,
    /// A new capture in its own window; nothing is saved or copied yet.
    Capture(CaptureOutputProfile),
    /// A frozen display inside the capture overlay.
    Overlay(OverlaySession),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OverlaySession {
    pub generation: (u64, u64),
    pub profile: CaptureOutputProfile,
    /// Choosing the area finishes the capture, with whatever was drawn before.
    pub instant: bool,
    /// Exactly one display carries the tools; the others only show their dimmed image.
    pub lead: bool,
}

/// Tool choice that follows the pointer to another display.
pub(super) struct ToolState {
    family_tools: [Tool; FAMILIES.len()],
    instant: bool,
    toolbar_bottom: bool,
    tool: Tool,
    frame_color: u32,
    highlight_opacity: u8,
    spotlight_color: u32,
    spotlight_opacity: u8,
    stroke_width: u8,
    shape_filled: bool,
    mark_style: MarkStyle,
    number_style: NumberStyle,
    eraser_width: u8,
    sticker: usize,
    text_font: Option<gpui::SharedString>,
    text_size: u32,
    text_bold: bool,
    text_italic: bool,
    lens_zoom: u32,
}

pub(super) struct RedactionEditor {
    pub source: CapturedImage,
    original_geometry: Option<app_core::DisplayGeometry>,
    prepared_orientation: BaseOrientation,
    orientation_loading: bool,
    orientation_error: Option<String>,
    pub render_image: Arc<gpui::RenderImage>,
    focus: FocusHandle,
    owner: gpui::WeakEntity<CaptureWorkspace>,
    origin: EditorOrigin,
    /// The pointer is here while another display is being edited.
    pub(super) elsewhere: bool,
    /// Part of an area that is being dragged on another display.
    #[cfg(target_os = "windows")]
    reach: Option<PixelRegion>,
    /// Size of the dragged area while it covers other displays too.
    #[cfg(target_os = "windows")]
    spanning: Option<[u32; 2]>,
    /// Outlined area under the pointer; what Enter or a click would take.
    offered: Option<PixelRegion>,
    upload_available: bool,
    toolbar_bottom: bool,
    toolbar_height: std::rc::Rc<std::cell::Cell<f32>>,
    edits: RectEdits,
    drag: Option<[f32; 2]>,
    press: crate::selection::Press,
    end: [f32; 2],
    /// Space is held while an area is drawn: the area moves instead of growing.
    carrying: bool,
    crop_grip: Option<crate::selection::Grip>,
    hovered_grip: Option<crate::selection::Grip>,
    pointer: Option<gpui::Point<gpui::Pixels>>,
    pick_targets: Vec<PixelRegion>,
    layout: Option<[f32; 2]>,
    tool: Tool,
    /// The one of each family that was used last.
    family_tools: [Tool; FAMILIES.len()],
    /// Open below the toolbar while a color is mixed.
    color_picker: Option<(gpui::Entity<crate::workspace::ColorPicker>, gpui::Subscription)>,
    font_picker: Option<stickers::FontPicker>,
    selected: Option<Selected>,
    resize_handle: Option<ResizeHandle>,
    frame_color: u32,
    highlight_opacity: u8,
    spotlight_color: u32,
    spotlight_opacity: u8,
    stroke_width: u8,
    shape_filled: bool,
    mark_style: MarkStyle,
    number_style: NumberStyle,
    zoom: Option<f32>,
    pan: [f32; 2],
    pixelation: Option<(Arc<app_core::PixelationGrid>, Arc<gpui::RenderImage>)>,
    effects_cancel: Arc<std::sync::atomic::AtomicBool>,
    pixelation_loading: bool,
    pixelation_error: Option<String>,
    blur: Option<Arc<gpui::RenderImage>>,
    blur_loading: bool,
    blur_error: Option<String>,
    pending_effect: Option<Tool>,
    text_draft: Option<TextDraft>,
    text_assets: Vec<Arc<TextAsset>>,
    /// `None` is the usual font of the system.
    text_font: Option<gpui::SharedString>,
    text_size: u32,
    text_bold: bool,
    text_italic: bool,
    text_loading: bool,
    /// The right button was pressed to cancel; see `right_released`.
    close_on_release: bool,
    text_error: Option<String>,
    text_job: u64,
    text_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    lens_zoom: u32,
    eraser_width: u8,
    /// 0 is the mouse pointer, then the emoji in their order.
    sticker: usize,
    picture_loading: bool,
    picture_assets: Vec<Arc<PictureAsset>>,
    pen_trace: Vec<[u32; 2]>,
    pen_limit_hit: bool,
    pen_capacity: usize,
}
#[derive(Clone)]
struct Caption {
    area: PixelRegion,
    asset: Arc<TextAsset>,
    balloon: Option<app_core::BalloonAnnotation>,
}
impl Caption {
    /// The body follows the label; the tip stays where it points.
    fn balloon(&self) -> Option<app_core::BalloonAnnotation> {
        self.balloon.map(|balloon| app_core::BalloonAnnotation {
            area: self.area,
            ..balloon
        })
    }
    fn padding(&self) -> f32 {
        self.balloon.map_or(0.0, |balloon| balloon.padding as f32)
    }
}
/// Pixels are shared by the preview, the export, copies and undo.
struct PictureAsset {
    pixels: Arc<image::RgbaImage>,
    preview: Arc<gpui::RenderImage>,
}
#[derive(Clone)]
struct Picture {
    area: PixelRegion,
    asset: Arc<PictureAsset>,
}
/// A band the finished picture leaves out; until then it stays visible and can be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cut {
    vertical: bool,
    area: PixelRegion,
}
impl Cut {
    fn new(vertical: bool, area: PixelRegion, image: [u32; 2]) -> Self {
        let area = if vertical {
            PixelRegion { y: 0, height: image[1], ..area }
        } else {
            PixelRegion { x: 0, width: image[0], ..area }
        };
        Self { vertical, area }
    }
    /// The longer direction of the drag is the one that gets shorter.
    fn dragged(area: PixelRegion, image: [u32; 2]) -> Self {
        Self::new(area.width > area.height, area, image)
    }
    fn band(self) -> app_core::ImageCut {
        let (start, length) = if self.vertical {
            (self.area.x, self.area.width)
        } else {
            (self.area.y, self.area.height)
        };
        app_core::ImageCut { vertical: self.vertical, start, length }
    }
}
fn paint_cut(cut: Cut, bounds: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    window.paint_quad(gpui::fill(bounds, rgba(0x000000b0)));
    let edge = px(2.);
    let (width, height) = (bounds.size.width, bounds.size.height);
    let (size, far) = if cut.vertical {
        (gpui::size(edge, height), gpui::point(width - edge, px(0.)))
    } else {
        (gpui::size(width, edge), gpui::point(px(0.), height - edge))
    };
    for origin in [bounds.origin, bounds.origin + far] {
        window.paint_quad(gpui::fill(gpui::Bounds { origin, size }, rgb(0xef4444)));
    }
}
enum PictureSource {
    File(std::path::PathBuf),
    Clipboard(
        app_core::NativeClipboardBackend,
        Option<gpui::Task<Result<gpui::Image, gpui::ClipboardReadError>>>,
    ),
}
const MAX_PICTURE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PICTURES_BYTES: usize = 32 * 1024 * 1024;

/// Decoded once, and never larger than the edited image can show.
fn prepare_picture(
    pixels: Arc<image::RgbaImage>,
    image: [u32; 2],
    cancelled: impl Fn() -> bool,
) -> Result<PictureAsset, String> {
    let (width, height) = pixels.dimensions();
    let fit = (f64::from(image[0]) / f64::from(width))
        .min(f64::from(image[1]) / f64::from(height))
        .min((MAX_PICTURE_BYTES as f64 / (f64::from(width) * f64::from(height) * 4.0)).sqrt());
    let pixels = if fit < 1.0 {
        let size = [width, height].map(|side| (f64::from(side) * fit).floor().max(1.0) as u32);
        Arc::new(
            app_core::scale_picture(&pixels, size, cancelled).map_err(|error| error.to_string())?,
        )
    } else {
        pixels
    };
    let preview = Arc::new(gpui::RenderImage::from_shared_rgba(pixels.clone()));
    Ok(PictureAsset { pixels, preview })
}

fn keep_proportion(
    area: PixelRegion,
    wanted: PixelRegion,
    corner: [bool; 2],
    proportion: [u32; 2],
    image: [u32; 2],
) -> PixelRegion {
    let origin = [area.x, area.y];
    let end = [area.x + area.width, area.y + area.height];
    let room: [u32; 2] = std::array::from_fn(|axis| {
        if corner[axis] { image[axis] - origin[axis] } else { end[axis] }
    });
    let ratio = |sides: [u32; 2]| {
        [0, 1].map(|axis| f64::from(sides[axis]) / f64::from(proportion[axis].max(1)))
    };
    let [across, down] = ratio([wanted.width, wanted.height]);
    let [most_across, most_down] = ratio(room);
    let scale = across.max(down).min(most_across).min(most_down);
    let size: [u32; 2] = std::array::from_fn(|axis| {
        ((f64::from(proportion[axis]) * scale).round() as u32).clamp(1, room[axis])
    });
    let start: [u32; 2] = std::array::from_fn(|axis| {
        if corner[axis] { origin[axis] } else { end[axis] - size[axis] }
    });
    PixelRegion {
        x: start[0],
        y: start[1],
        width: size[0],
        height: size[1],
    }
}

fn paint_balloon(
    balloon: &app_core::BalloonAnnotation,
    origin: gpui::Point<gpui::Pixels>,
    scale: f32,
    window: &mut Window,
) {
    let mut path = gpui::PathBuilder::fill();
    let outline = balloon.outline();
    let map = |point: [f32; 2]| {
        gpui::point(origin.x + px(point[0] * scale), origin.y + px(point[1] * scale))
    };
    path.move_to(map(outline[0]));
    for point in outline.iter().skip(1).chain([&outline[0]]) {
        path.line_to(map(*point));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(balloon.color));
    }
}

/// An image under the editor's marks: its pixels, then blurred, pixelated and redacted areas.
struct Underlay {
    image: Arc<gpui::RenderImage>,
    effects: [(Option<Arc<gpui::RenderImage>>, Vec<PixelRegion>); 2],
    redactions: Vec<PixelRegion>,
    size: [u32; 2],
    background: u32,
}
impl Underlay {
    /// The same hidden places as in the export, enlarged from `source` into `target`.
    fn paint_detail(
        &self,
        source: PixelRegion,
        target: gpui::Bounds<gpui::Pixels>,
        window: &mut Window,
    ) {
        let zoom = [
            f32::from(target.size.width) / source.width as f32,
            f32::from(target.size.height) / source.height as f32,
        ];
        let map = |area: PixelRegion| gpui::Bounds {
            origin: target.origin
                + gpui::point(
                    px((area.x as f32 - source.x as f32) * zoom[0]),
                    px((area.y as f32 - source.y as f32) * zoom[1]),
                ),
            size: gpui::size(px(area.width as f32 * zoom[0]), px(area.height as f32 * zoom[1])),
        };
        let whole = map(PixelRegion {
            x: 0,
            y: 0,
            width: self.size[0],
            height: self.size[1],
        });
        window.with_content_mask(Some(gpui::ContentMask { bounds: target }), |window| {
            window
                .paint_image(whole, whole, Default::default(), self.image.clone(), 0, false)
                .ok();
            for (render, areas) in &self.effects {
                let Some(render) = render else {
                    continue;
                };
                for area in areas.iter().filter_map(|area| area.intersection(source)) {
                    let clip = map(area);
                    window.paint_quad(gpui::fill(clip, rgb(self.background)));
                    window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                        window
                            .paint_image(whole, whole, Default::default(), render.clone(), 0, false)
                            .ok();
                    });
                }
            }
            for area in self.redactions.iter().filter_map(|area| area.intersection(source)) {
                window.paint_quad(gpui::fill(map(area), rgb(0)));
            }
        });
    }
}
struct TextDraft {
    position: [u32; 2],
    editing: Option<usize>,
    /// What a speech balloon points at.
    tip: Option<[u32; 2]>,
    input: gpui::Entity<CaptionInput>,
}
impl Drop for RedactionEditor {
    fn drop(&mut self) {
        self.effects_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl RedactionEditor {
    fn base_transform_available(&self) -> bool {
        !self.orientation_loading
            && !self.text_loading
            && !self.blur_loading
            && !self.pixelation_loading
            && self.text_draft.is_none()
            && self.drag.is_none()
            && self.edits.crop.is_none()
            && self.edits.order.is_empty()
            && self.edits.regions.is_empty()
            && self.edits.pixelations.is_empty()
            && self.edits.blurs.is_empty()
            && self.edits.cuts.is_empty()
            && self.edits.frames.is_empty()
            && self.edits.arrows.is_empty()
            && self.edits.ellipses.is_empty()
            && self.edits.texts.is_empty()
            && self.edits.pens.is_empty()
            && self.edits.highlights.is_empty()
    }

    fn transform_base(
        &mut self,
        orientation: BaseOrientation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.base_transform_available() {
            return;
        }
        self.edits.checkpoint();
        self.edits.orientation = orientation;
        self.sync_orientation(window, cx);
    }

    fn change_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.orientation_loading
            || self.text_loading
            || self.text_draft.is_some()
            || self.pixelation_loading
            || self.blur_loading
        {
            return;
        }
        if redo {
            self.edits.redo();
        } else {
            self.edits.undo();
        }
        self.color_picker = None;
        self.font_picker = None;
        self.selected = None;
        self.drag = None;
        self.sync_orientation(window, cx);
        cx.notify();
    }

    fn sync_orientation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let orientation = self.edits.orientation;
        if orientation == self.prepared_orientation {
            return;
        }
        self.orientation_loading = true;
        self.orientation_error = None;
        self.selected = None;
        self.drag = None;
        self.zoom = None;
        self.pan = [0.; 2];
        self.tool = Tool::Select;
        self.pending_effect = None;
        if let Some((_, image)) = self.pixelation.take() {
            window.drop_image(image).ok();
        }
        if let Some(image) = self.blur.take() {
            window.drop_image(image).ok();
        }
        let source = self.source.clone();
        let relative = orientation.relative_to(self.prepared_orientation);
        let cancelled = self.effects_cancel.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let source = oriented_source(&source, relative, || {
                        cancelled.load(std::sync::atomic::Ordering::Relaxed)
                    })?;
                    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err("Image transformation canceled".into());
                    }
                    let render = crate::render_frame(&source);
                    Ok::<_, String>((source, render))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                    if this
                        .effects_cancel
                        .load(std::sync::atomic::Ordering::Relaxed)
                    {
                        return;
                    }
                    this.orientation_loading = false;
                    match result {
                        Ok((mut source, render)) => {
                            source.display_geometry = if orientation == BaseOrientation::default() {
                                this.original_geometry
                            } else {
                                None
                            };
                            this.source = source;
                            let previous = std::mem::replace(&mut this.render_image, render);
                            window.drop_image(previous).ok();
                            this.prepared_orientation = orientation;
                        }
                        Err(error) => this.orientation_error = Some(error),
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
        cx.notify();
    }
    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn prepare_toolbar_probe(&mut self, cx: &mut Context<Self>) {
        if self.edits.frames.is_empty() {
            // Around the meeting point on the sample map, or across the plain test picture.
            let (area, from, to) = if crate::ui_gallery::samples().is_some() {
                (PixelRegion { x: 528, y: 472, width: 184, height: 62 }, [400., 370.], [518., 466.])
            } else {
                (PixelRegion { x: 270, y: 135, width: 920, height: 120 }, [480., 370.], [300., 220.])
            };
            self.edits.add_frame(FrameAnnotation {
                style: Default::default(),
                area,
                color: 0xef4444,
                width: 3,
                filled: false,
            });
            self.edits.add_arrow(
                ArrowAnnotation::from_drag(
                    from,
                    to,
                    [1280., 720.],
                    [1280, 720],
                    0xef4444,
                )
                .unwrap(),
            );
        }
        self.select_tool(Tool::Frame, cx);
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn prepare_direct_probe(
        &mut self,
        stage: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match stage {
            0 => self.pointer = Some(gpui::point(px(700.), px(330.))),
            1 => {
                // The window on the sample desktop, or a little more than the test target.
                self.edits.crop = Some(if crate::ui_gallery::samples().is_some() {
                    PixelRegion { x: 270, y: 110, width: 930, height: 480 }
                } else {
                    PixelRegion { x: 250, y: 90, width: 960, height: 480 }
                })
            }
            2 => {
                self.keep_open();
                self.prepare_toolbar_probe(cx)
            }
            3 => {
                self.select_tool(Tool::Text, cx);
                self.begin_text([420, 420], None, None, window, cx);
            }
            4 => {
                self.cancel_text(window, cx);
                self.reset_edits(window, cx);
                self.select_tool(Tool::Crop, cx);
                if let EditorOrigin::Overlay(session) = &mut self.origin {
                    session.instant = true;
                }
                self.pointer = None;
            }
            5 => self.set_lead(false, window, cx),
            6 => self.set_elsewhere(true, cx),
            7 => {
                self.set_elsewhere(false, cx);
                self.set_reach(Some(PixelRegion { x: 0, y: 120, width: 420, height: 300 }), cx);
            }
            8 => {
                self.set_lead(true, window, cx);
                self.edits.add(PixelRegion { x: 330, y: 250, width: 60, height: 14 });
                let lens = self.lens(PixelRegion { x: 290, y: 230, width: 160, height: 80 });
                self.edits.add_lens(lens);
                self.edits.translate(Selected::Lens(0), [0., 220.], [1280, 720]);
                let picture = image::RgbaImage::from_fn(240, 160, |x, y| {
                    let inside = (x as f32 - 120.).hypot(y as f32 - 80.) < 78.;
                    image::Rgba([240, 160, 30, if inside { 255 } else { 0 }])
                });
                self.insert_for_test(picture, cx);
                let cut = PixelRegion { x: 0, y: 610, width: 9, height: 40 };
                self.edits.add_cut(Cut::dragged(cut, [1280, 720]));
                self.begin_text([900, 330], None, Some([760, 480]), window, cx);
                self.prepare_text("Look here,\ntwo lines".into(), [900, 330], None, window, cx);
            }
            9 => {
                self.selected = Some(Selected::Text(0));
                let shot = app_core::render_ordered_snapshot(
                    &self.source,
                    &self.edits.regions,
                    None,
                    &self.edits.ordered_annotations(),
                    &[],
                    None,
                    &[],
                )
                .unwrap();
                shot.pixels
                    .save(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../../target/ui-preview/gallery/callouts-export.png"
                    ))
                    .unwrap();
            }
            _ => self.selected = Some(Selected::Lens(0)),
        }
        cx.notify();
    }

    fn select_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if tool == Tool::Picture {
            self.choose_picture(cx);
            return;
        }
        self.tool = tool;
        if let Some(family) = family(tool) {
            self.family_tools[family] = tool;
        }
        self.color_picker = None;
        self.font_picker = None;
        self.offered = None;
        self.pen_trace.clear();
        self.pen_limit_hit = false;
        self.drag = None;
        self.resize_handle = None;
        if tool == Tool::Pixelate {
            self.prepare_pixelation(cx);
        }
        if tool == Tool::Blur {
            self.prepare_blur(cx);
        }
        cx.notify();
    }
    fn cancel_pen(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.pen_trace.clear();
        self.pen_limit_hit = false;
        cx.notify();
    }
    fn sample_pen(&mut self, point: [u32; 2], force: bool) -> bool {
        if let Some(last) = self.pen_trace.last() {
            let dx = u64::from(last[0].abs_diff(point[0]));
            let dy = u64::from(last[1].abs_diff(point[1]));
            if *last == point || (!force && dx * dx + dy * dy < 4) {
                return false;
            }
        }
        if self.pen_trace.len() >= self.pen_capacity {
            let changed = !self.pen_limit_hit;
            self.pen_limit_hit = true;
            return changed;
        }
        self.pen_trace.push(point);
        true
    }
    fn begin_pen(
        &mut self,
        position: [f32; 2],
        scale: f32,
        image: [u32; 2],
        cx: &mut Context<Self>,
    ) {
        self.pen_trace.clear();
        self.pen_limit_hit = false;
        self.pen_capacity = app_core::MAX_PEN_POINTS
            .min(app_core::MAX_DOCUMENT_PEN_POINTS.saturating_sub(self.edits.pen_points()));
        if self.pen_capacity == 0
            || self.edits.order.len()
                + self.edits.regions.len()
                + self.edits.blurs.len()
                + self.edits.pixelations.len()
                >= 100
        {
            self.pen_limit_hit = true;
            cx.notify();
            return;
        }
        self.drag = Some(position);
        self.end = position;
        self.sample_pen(pen_point(position, scale, image), true);
        cx.notify();
    }
    /// The eraser paints with the color of the image where it was put down.
    fn freehand_stroke(&self) -> Option<app_core::PenAnnotation> {
        let (color, width) = if self.tool == Tool::Eraser {
            let [x, y] = *self.pen_trace.first()?;
            let [red, green, blue, _] = self.source.pixels.get_pixel_checked(x, y)?.0;
            (u32::from_be_bytes([0, red, green, blue]), self.eraser_width)
        } else {
            (self.frame_color, self.stroke_width)
        };
        let mut pen = app_core::PenAnnotation::from_trace(&self.pen_trace, color)?;
        pen.width = width;
        if self.tool != Tool::Eraser {
            pen.style = self.mark_style;
        }
        Some(pen)
    }
    fn finish_pen(
        &mut self,
        position: [f32; 2],
        scale: f32,
        image: [u32; 2],
        cx: &mut Context<Self>,
    ) {
        if !self.tool.freehand() || self.drag.is_none() {
            return;
        }
        self.sample_pen(pen_point(position, scale, image), true);
        self.drag = None;
        if let Some(pen) = self.freehand_stroke() {
            let index = self.edits.pens.len();
            if self.edits.add_pen(pen) {
                self.selected = Some(Selected::Pen(index));
            }
        }
        self.pen_trace.clear();
        cx.notify();
    }
    fn move_layer(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.tool != Tool::Select
            || self.drag.is_some()
            || self.text_draft.is_some()
            || self.text_loading
        {
            return;
        }
        if let Some(selected) = self.selected {
            self.edits.shift_layer(selected, forward);
            cx.notify();
        }
    }
    fn begin_text(
        &mut self,
        position: [u32; 2],
        editing: Option<usize>,
        tip: Option<[u32; 2]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text_draft.is_some() || self.text_loading {
            return;
        }
        let tip = editing
            .and_then(|index| self.edits.texts.get(index)?.balloon)
            .map(|balloon| balloon.tip)
            .or(tip);
        if editing.is_none()
            && self.edits.marks()
                >= 100
        {
            self.text_error = Some("The document already has 100 marks".into());
            cx.notify();
            return;
        }
        let content = editing
            .and_then(|index| self.edits.texts.get(index))
            .map(|text| {
                self.text_font = text.asset.font.clone();
                self.text_size = text.asset.font_size;
                self.text_bold = text.asset.bold;
                self.text_italic = text.asset.italic;
                self.frame_color =
                    text.balloon.map_or(text.asset.stamp.color, |balloon| balloon.color);
                text.asset.text.clone()
            })
            .unwrap_or_default();
        let owner = cx.entity().downgrade();
        let input = cx.new(|cx| CaptionInput::new(content, owner, cx));
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.text_draft = Some(TextDraft {
            position,
            editing,
            tip,
            input,
        });
        self.drag = None;
        self.color_picker = None;
        self.font_picker = None;
        self.text_error = None;
        self.tool = if tip.is_some() { Tool::Balloon } else { Tool::Text };
        cx.notify();
    }
    pub(super) fn cancel_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cancelled) = &self.text_cancel {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.text_job = self.text_job.wrapping_add(1);
        self.text_draft = None;
        self.text_error = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }
    pub(super) fn commit_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_loading || self.pixelation_loading || self.blur_loading {
            return;
        }
        let Some(draft) = &self.text_draft else {
            return;
        };
        let (text, position, editing) = (
            draft.input.read(cx).content.clone(),
            draft.position,
            draft.editing,
        );
        self.prepare_text(text, position, editing, window, cx);
    }
    fn begin_number(&mut self, position: [u32; 2], window: &mut Window, cx: &mut Context<Self>) {
        if self.text_draft.is_some() || self.text_loading {
            return;
        }
        if self.pixelation_loading || self.blur_loading {
            self.text_error =
                Some("Wait for the current preview preparation, then click again.".into());
            cx.notify();
            return;
        }
        let Some(number) = self.edits.last_number.checked_add(1) else {
            self.text_error = Some("Number limit reached. Choose Restart at 1.".into());
            cx.notify();
            return;
        };
        if self.edits.marks() >= 100 {
            self.text_error = Some("The document already has 100 marks".into());
            cx.notify();
            return;
        }
        self.tool = Tool::Number;
        self.drag = None;
        self.prepare_text(format!("{}.", self.number_style.label(number)), position, None, window, cx);
    }
    fn prepare_text(
        &mut self,
        text: String,
        position: [u32; 2],
        editing: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(fonts) = cx.try_global::<CaptionFonts>().map(|fonts| fonts.0.clone()) else {
            self.text_error = Some("Native text renderer is unavailable".into());
            cx.notify();
            return;
        };
        let number = self.tool == Tool::Number && self.text_draft.is_none();
        let font_size = self.text_size;
        let mut color = self.frame_color;
        let balloon = self.text_draft.as_ref().and_then(|draft| draft.tip).map(|tip| {
            let fill = color;
            color = app_core::BalloonAnnotation::ink(fill);
            app_core::BalloonAnnotation {
                area: PixelRegion { x: 0, y: 0, width: 1, height: 1 },
                padding: font_size / 2,
                tip,
                color: fill,
            }
        });
        let style = crate::caption::TextStyle {
            font: self.text_font.clone(),
            size: font_size,
            color,
            bold: self.text_bold,
            italic: self.text_italic,
        };
        self.font_picker = None;
        let cancelled = self.effects_cancel.clone();
        let text_cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.text_cancel = Some(text_cancel.clone());
        self.text_job = self.text_job.wrapping_add(1);
        let job = self.text_job;
        if let Some(draft) = &self.text_draft {
            draft.input.update(cx, |input, cx| {
                input.enabled = false;
                cx.notify();
            });
        }
        self.text_loading = true;
        self.text_error = None;
        cx.notify();
        cx.spawn_in(window,async move|this,cx|{
            let result=cx.background_spawn(async move{crate::caption::rasterize(fonts.as_ref(),text,style,||cancelled.load(std::sync::atomic::Ordering::Relaxed)||text_cancel.load(std::sync::atomic::Ordering::Relaxed))}).await;
            this.update_in(cx,|this,window,cx|{
                this.text_loading=false;
                this.text_cancel=None;
                if this.effects_cancel.load(std::sync::atomic::Ordering::Relaxed){return;}
                if this.text_job!=job {this.prepare_pending_effect(cx);cx.notify();return;}
                if let Some(draft)=&this.text_draft {draft.input.update(cx,|input,cx|{input.enabled=true;cx.notify();});}
                match result {
                    Ok(asset)=>{
                        this.text_assets.retain(|cached| {
                            if Arc::strong_count(cached)==1 {window.drop_image(cached.preview.clone()).ok();false}else{true}
                        });
                        if this.text_assets.len()>=200 || this.text_assets.iter().map(|asset|asset.bytes()).sum::<usize>()+asset.bytes()>4*1024*1024 {
                            this.text_error=Some("Text memory limit reached. Use shorter labels or Reset to clear this document.".into());
                        } else if editing.is_some_and(|index|index>=this.edits.texts.len()) {
                            this.text_error=Some("Selected label changed. Cancel and select it again.".into());
                        } else if asset.stamp.width>this.source.width || asset.stamp.height>this.source.height {
                            this.text_error=Some("Text does not fit this image. Choose a smaller size or shorter text.".into());
                        } else {
                            let natural=asset.stamp.area;
                            let width=natural.width.min(this.source.width);let height=natural.height.min(this.source.height);
                            // A new balloon is centered where the drag ended and keeps its edge visible.
                            let center=balloon.is_some() && editing.is_none();
                            let place=|at:u32,size:u32,limit:u32|{let pad=balloon.map_or(0,|balloon|balloon.padding).min((limit-size)/2);(if center {at.saturating_sub(size/2)} else {at}).clamp(pad,limit-size-pad)};
                            let area=PixelRegion{x:place(position[0],width,this.source.width),y:place(position[1],height,this.source.height),width,height};
                            let asset=Arc::new(asset);
                            let selected=editing.unwrap_or(this.edits.texts.len());
                            if number {
                                if !this.edits.add_number(Caption{area,asset:asset.clone(),balloon}) {
                                    this.text_error=Some("The document cannot accept another number".into());
                                    this.prepare_pending_effect(cx);cx.notify();return;
                                }
                            } else if !this.edits.set_text(Caption{area,asset:asset.clone(),balloon},editing) {
                                this.text_error=Some("The document mark or text export limit is reached. Remove a mark or use shorter text.".into());
                                this.prepare_pending_effect(cx);cx.notify();return;
                            }
                            this.text_assets.push(asset);this.text_draft=None;this.selected=Some(Selected::Text(selected));if matches!(this.tool,Tool::Text|Tool::Balloon) {this.tool=Tool::Select;}window.focus(&this.focus,cx);
                        }
                    }
                    Err(error)=>this.text_error=Some(error),
                }
                this.prepare_pending_effect(cx);cx.notify();
            }).ok();
        }).detach();
    }
    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn source_effects_probe(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        if let Some(error) = self.pixelation_error.as_ref().or(self.blur_error.as_ref()) {
            return Err(error.clone());
        }
        if self.pixelation.is_none()
            && !self.pixelation_loading
            && self.blur.is_none()
            && !self.blur_loading
        {
            self.tool = Tool::Pixelate;
            self.edits.add_pixelation(PixelRegion {
                x: 0,
                y: 0,
                width: self.source.width.min(128),
                height: self.source.height.min(128),
            });
            self.prepare_pixelation(cx);
            self.tool = Tool::Blur;
            self.edits.add_blur(PixelRegion {
                x: 0,
                y: 0,
                width: self.source.width.min(64),
                height: self.source.height.min(64),
            });
            self.prepare_blur(cx);
            if self.blur_loading || self.pending_effect != Some(Tool::Blur) {
                return Err("Source effect preparations ran concurrently".into());
            }
        }
        if let Some(error) = &self.text_error {
            return Err(error.clone());
        }
        if self.pixelation.is_some()
            && self.blur.is_some()
            && self.edits.texts.is_empty()
            && !self.text_loading
            && self.text_draft.is_none()
        {
            self.begin_text([10, 10], None, None, window, cx);
            let input = self.text_draft.as_ref().unwrap().input.clone();
            input.update(cx, |input, cx| {
                gpui::EntityInputHandler::replace_text_in_range(
                    input,
                    None,
                    "Hello Grüße العربية\r\n\r\n中文 😀",
                    window,
                    cx,
                )
            });
        }
        if !self.text_loading
            && self.text_draft.is_none()
            && self
                .edits
                .texts
                .first()
                .is_some_and(|text| text.asset.text != "😀")
        {
            self.begin_text([10, 10], Some(0), None, window, cx);
            if self.text_bold || self.text_italic {
                return Err("Editing a regular label did not restore its font style".into());
            }
            self.text_bold = true;
            self.text_italic = true;
            let input = self.text_draft.as_ref().unwrap().input.clone();
            input.update(cx, |input, cx| {
                gpui::EntityInputHandler::replace_text_in_range(input, None, "😀", window, cx)
            });
        }
        if !self.text_loading
            && self
                .text_draft
                .as_ref()
                .is_some_and(|draft| draft.input.read(cx).has_current_layout())
        {
            let input = self.text_draft.as_ref().unwrap().input.clone();
            if input.read(cx).content.contains('\n') {
                input.update(cx, |input, cx| input.verify_multiline_input(window, cx))?;
            }
            self.commit_text(window, cx);
        }
        if !self.text_loading
            && self.edits.pens.is_empty()
            && self
                .edits
                .texts
                .first()
                .is_some_and(|text| text.asset.text == "😀")
        {
            if !self.edits.texts[0]
                .asset
                .stamp
                .mask
                .iter()
                .any(|alpha| *alpha > 0)
            {
                return Err("Native monochrome emoji mask is empty".into());
            }
            self.edits.undo();
            if self.edits.texts[0].asset.bold || self.edits.texts[0].asset.italic {
                return Err("Text style undo did not restore the regular asset".into());
            }
            if self.edits.texts[0].asset.text != "Hello Grüße العربية\n\n中文 😀" {
                return Err("Text edit did not preserve undo".into());
            }
            self.edits.redo();
            if !self.edits.texts[0].asset.bold || !self.edits.texts[0].asset.italic {
                return Err("Text style redo did not restore the bold italic asset".into());
            }
            let area = PixelRegion {
                x: 0,
                y: 0,
                width: self.source.width.min(64),
                height: self.source.height.min(64),
            };
            self.edits.add_frame(FrameAnnotation {
                style: Default::default(),
                filled: false,
                width: 3,
                area,
                color: 0x22c55e,
            });
            self.edits.add_ellipse(FrameAnnotation {
                style: Default::default(),
                filled: false,
                width: 3,
                area,
                color: 0xef4444,
            });
            self.edits.shift_layer(Selected::Text(0), true);
            for selected in [Selected::Frame(0), Selected::Ellipse(0)] {
                self.edits.set_filled(selected, true);
                self.edits.undo();
                if self.edits.filled(selected) != Some(false) {
                    return Err("Shape fill undo failed".into());
                }
                self.edits.redo();
                if self.edits.filled(selected) != Some(true) {
                    return Err("Shape fill redo failed".into());
                }
            }
            self.edits.shift_layer(Selected::Text(0), true);
            if self.edits.order.last() != Some(&Selected::Text(0)) {
                return Err("Text did not move above the vector layers".into());
            }
            self.edits.add_highlight(HighlightAnnotation {
                outside: false,
                opacity: 85,
                area,
                color: 0xfacc15,
            });
            self.edits.shift_layer(Selected::Highlight(0), false);
            self.edits
                .set_highlight_opacity(Selected::Highlight(0), 128);
            self.edits.undo();
            if self.edits.highlights[0].opacity != 85 {
                return Err("Highlight opacity undo failed".into());
            }
            self.edits.redo();
            if self.edits.highlights[0].opacity != 128 {
                return Err("Highlight opacity redo failed".into());
            }
            if self.edits.order.last() != Some(&Selected::Text(0)) {
                return Err("Highlight did not move below text".into());
            }
            self.edits.add_arrow(ArrowAnnotation {
                style: Default::default(),
                start: [0, 0],
                end: [
                    self.source.width.min(128) - 1,
                    self.source.height.min(64) - 1,
                ],
                color: 0x22c55e,
                width: 3,
            });
            self.edits.add_highlight(HighlightAnnotation {
                area,
                color: 0,
                opacity: 191,
                outside: true,
            });
            self.edits
                .set_highlight_opacity(Selected::Highlight(1), 128);
            self.edits.undo();
            if !self.edits.highlights[1].outside || self.edits.highlights[1].opacity != 191 {
                return Err("Spotlight opacity undo lost its outside fill".into());
            }
            self.edits.redo();
            for selected in [Selected::Frame(0), Selected::Ellipse(0), Selected::Arrow(0)] {
                self.edits.set_stroke_width(selected, 12);
                self.edits.undo();
                if self.edits.stroke_width(selected) != Some(3) {
                    return Err("Shape width undo failed".into());
                }
                self.edits.redo();
                if self.edits.stroke_width(selected) != Some(12) {
                    return Err("Shape width redo failed".into());
                }
            }
            self.tool = Tool::Pen;
            self.stroke_width = 12;
            let dimensions = [self.source.width, self.source.height];
            self.begin_pen([16.0, 16.0], 1.0, dimensions, cx);
            self.sample_pen([32, 40], false);
            self.finish_pen([48.0, 16.0], 1.0, dimensions, cx);
            if self
                .edits
                .pens
                .first()
                .is_none_or(|pen| pen.points.len() != 3 || pen.width != 12)
            {
                return Err("Pen gesture was not committed once".into());
            }
            self.edits.set_stroke_width(Selected::Pen(0), 6);
            self.edits.undo();
            if self.edits.pens[0].width != 12 {
                return Err("Pen width undo failed".into());
            }
            self.edits.redo();
            if self.edits.pens[0].width != 6 {
                return Err("Pen width redo failed".into());
            }
            self.begin_pen([16.0, 16.0], 1.0, dimensions, cx);
            for index in 0..1100 {
                self.sample_pen([20 + (index % 32) * 2, 20 + (index / 32 % 32) * 2], false);
            }
            if self.pen_trace.len() != app_core::MAX_PEN_POINTS || !self.pen_limit_hit {
                return Err("Pen sampling exceeded its limit or omitted the limit status".into());
            }
            self.cancel_pen(cx);
            if self.edits.pens.len() != 1 {
                return Err("Canceled pen gesture changed the document".into());
            }
            let line = line_from_drag(
                [64.0, 64.0],
                [120.0, 68.0],
                [dimensions[0] as f32, dimensions[1] as f32],
                dimensions,
                0x22c55e,
                6,
                true,
            )
            .ok_or("Line geometry unavailable")?;
            if !self.edits.add_pen(line) {
                return Err("Line admission failed".into());
            }
            self.edits.undo();
            self.edits.redo();
            if self.edits.pens.len() != 2
                || self.edits.pens[1].points.len() != 2
                || self.edits.pens[1].width != 6
            {
                return Err("Line metadata undo failed".into());
            }
            self.edits.transform_selected(
                Selected::Pen(1),
                Some(ResizeHandle::StrokeEnd),
                [10.0, 20.0],
                dimensions,
            );
            self.edits.undo();
            self.edits.redo();
            if self.edits.pens[1].positions().collect::<Vec<_>>()
                != vec![[64.5, 64.5], [130.5, 84.5]]
            {
                return Err("Line endpoint undo failed".into());
            }
            self.selected = Some(Selected::Pen(1));
            self.tool = Tool::Select;
            cx.notify();
        }
        let ready = self.pixelation.is_some()
            && self.blur.is_some()
            && self
                .edits
                .texts
                .first()
                .is_some_and(|text| text.asset.text == "😀")
            && !self.text_loading;
        if !ready {
            return Ok(false);
        }
        match self.edits.last_number {
            0 => {
                self.text_bold = false;
                self.text_italic = true;
                self.begin_number([100, 100], window, cx);
                Ok(false)
            }
            1 => {
                if self
                    .edits
                    .texts
                    .last()
                    .is_none_or(|text| text.asset.bold || !text.asset.italic)
                {
                    return Err("First number did not keep its italic style".into());
                }
                if self
                    .edits
                    .texts
                    .last()
                    .is_none_or(|text| text.asset.text != "1.")
                {
                    return Err("First step number was not prepared".into());
                }
                self.edits.undo();
                if self.edits.last_number != 0 || self.edits.texts.len() != 1 {
                    return Err("Number undo did not restore the sequence".into());
                }
                self.edits.redo();
                if self.edits.last_number != 1 || self.edits.texts.len() != 2 {
                    return Err("Number redo did not restore the sequence".into());
                }
                self.text_bold = true;
                self.text_italic = false;
                self.begin_number([self.source.width, self.source.height], window, cx);
                Ok(false)
            }
            2 => {
                let label = self.edits.texts.last().unwrap();
                if !label.asset.bold || label.asset.italic {
                    return Err("Second number did not keep its bold style".into());
                }
                if label.asset.text != "2."
                    || label.area.x + label.area.width != self.source.width
                    || label.area.y + label.area.height != self.source.height
                    || !label.asset.stamp.mask.iter().any(|alpha| *alpha > 0)
                {
                    return Err("Number placement did not clamp at the image edge".into());
                }
                self.edits.add(PixelRegion {
                    x: 1,
                    y: 1,
                    width: 4,
                    height: 4,
                });
                self.tool = Tool::Select;
                for selected in [
                    Selected::Text(2),
                    Selected::Pen(0),
                    Selected::Frame(0),
                    Selected::Arrow(0),
                    Selected::Ellipse(0),
                    Selected::Highlight(0),
                    Selected::Highlight(1),
                    Selected::Blur(0),
                    Selected::Pixelation(0),
                    Selected::Redaction(0),
                ] {
                    self.selected = Some(selected);
                    let history = self.edits.past.len();
                    self.duplicate_selection(cx);
                    let copy = self.selected.ok_or("Duplicate did not select a copy")?;
                    if copy == selected || self.edits.past.len() != history + 1 {
                        return Err("Duplicate did not create one undo step".into());
                    }
                    self.edits.undo();
                    if self.edits.bounds(copy).is_some() || self.edits.bounds(selected).is_none() {
                        return Err("Duplicate undo changed the original".into());
                    }
                    self.edits.redo();
                    if self.edits.bounds(copy).is_none() || self.edits.last_number != 2 {
                        return Err(
                            "Duplicate redo changed the number sequence or lost a mark".into()
                        );
                    }
                }
                cx.notify();
                Ok(true)
            }
            _ => Err("Unexpected numbering state".into()),
        }
    }
    pub(super) fn release_images(&self, window: &mut Window) {
        self.effects_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        window.drop_image(self.render_image.clone()).ok();
        if let Some((_, image)) = &self.pixelation {
            window.drop_image(image.clone()).ok();
        }
        if let Some(image) = &self.blur {
            window.drop_image(image.clone()).ok();
        }
        for asset in &self.text_assets {
            window.drop_image(asset.preview.clone()).ok();
        }
        for asset in &self.picture_assets {
            window.drop_image(asset.preview.clone()).ok();
        }
    }
    fn balloon_sketch(&self, tip: [u32; 2], center: [u32; 2]) -> app_core::BalloonAnnotation {
        let size = [self.text_size * 4, self.text_size * 4 / 3];
        app_core::BalloonAnnotation {
            area: PixelRegion {
                x: center[0].saturating_sub(size[0] / 2),
                y: center[1].saturating_sub(size[1] / 2),
                width: size[0],
                height: size[1],
            },
            padding: self.text_size / 2,
            tip,
            color: self.frame_color,
        }
    }
    /// The drag starts at what the balloon is about and ends where its text goes.
    fn begin_balloon(
        &mut self,
        start: [f32; 2],
        end: [f32; 2],
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let image = [self.source.width, self.source.height];
        let tip = pen_point(start, scale, image);
        let travel = (end[0] - start[0]).abs().max((end[1] - start[1]).abs());
        let at = if travel >= crate::selection::CLICK_DISTANCE {
            pen_point(end, scale, image)
        } else {
            // A click: above the place, or below it at the top of the image.
            let distance = self.text_size * 3;
            [
                tip[0],
                tip[1].checked_sub(distance).unwrap_or((tip[1] + distance).min(image[1] - 1)),
            ]
        };
        self.begin_text(at, None, Some(tip), window, cx);
    }
    fn lens(&self, source: PixelRegion) -> LensAnnotation {
        LensAnnotation {
            source,
            area: LensAnnotation::placed(
                source,
                source,
                self.lens_zoom as f32,
                [self.source.width, self.source.height],
            ),
            color: self.frame_color,
            width: self.stroke_width,
        }
    }
    fn picture_blocked(&self) -> bool {
        self.picture_loading || self.text_draft.is_some() || self.text_loading
    }
    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        if self.picture_blocked() {
            return;
        }
        // A file dialog would open behind a selection that covers the display.
        if self.in_overlay() && !cfg!(target_os = "windows") {
            self.text_error = Some("Copy an image first, then paste it here.".into());
            cx.notify();
            return;
        }
        self.picture_loading = true;
        self.text_error = None;
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Insert a PNG, JPEG or WebP image")),
        });
        cx.spawn(async move |this, cx| {
            let chosen = dialog.await;
            this.update(cx, |this, cx| {
                this.picture_loading = false;
                match chosen {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            this.insert_picture(PictureSource::File(path), cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(_)) | Err(_) => {
                        this.text_error = Some("Could not select an image.".into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
    fn paste_picture(&mut self, cx: &mut Context<Self>) {
        if self.picture_blocked() {
            return;
        }
        let read = cx.read_image_from_clipboard_async();
        #[cfg(target_os = "linux")]
        let backend = crate::focused_clipboard_backend(read.is_some(), cx.compositor_name());
        #[cfg(not(target_os = "linux"))]
        let backend = app_core::NativeClipboardBackend::Automatic;
        self.insert_picture(PictureSource::Clipboard(backend, read), cx);
    }
    fn insert_picture(&mut self, source: PictureSource, cx: &mut Context<Self>) {
        self.picture_loading = true;
        self.text_error = None;
        let cancel = self.effects_cancel.clone();
        let image = [self.source.width, self.source.height];
        cx.spawn(async move |this, cx| {
            let source = match source {
                PictureSource::Clipboard(_, Some(read)) => {
                    read.await.map(|image| Ok(image.bytes)).map_err(|error| error.to_string())
                }
                source => Ok(Err(source)),
            };
            let result = match source {
                Err(error) => Err(error),
                Ok(source) => {
                    cx.background_spawn(async move {
                        let cancelled = || cancel.load(std::sync::atomic::Ordering::Relaxed);
                        let pixels = match source {
                            Ok(bytes) => {
                                app_core::decode_editor_image_bytes_with_backing_and_cancel(
                                    &bytes,
                                    bytes.capacity(),
                                    &cancelled,
                                )
                                .map(Arc::new)
                                .map_err(|error| format!("{error:#}"))?
                            }
                            Err(PictureSource::File(path)) => {
                                app_core::load_editor_image_with_cancel(&path, &cancelled)
                                    .map(Arc::new)
                                    .map_err(|error| format!("{error:#}"))?
                            }
                            Err(PictureSource::Clipboard(backend, _)) => {
                                app_core::capture_clipboard_image_with_cancel(backend, &|| {
                                    if cancelled() {
                                        Err(app_core::CaptureError::Canceled)
                                    } else {
                                        Ok(())
                                    }
                                })
                                .map(|image| image.pixels)
                                .map_err(|error| format!("{error:#}"))?
                            }
                        };
                        prepare_picture(pixels, image, cancelled)
                    })
                    .await
                }
            };
            this.update(cx, |this, cx| this.place_picture(result, None, cx)).ok();
        })
        .detach();
        cx.notify();
    }
    /// Without an `area` it is shown in the middle, small enough to see what is around it.
    fn place_picture(
        &mut self,
        result: Result<PictureAsset, String>,
        area: Option<PixelRegion>,
        cx: &mut Context<Self>,
    ) {
        self.picture_loading = false;
        cx.notify();
        if self.effects_cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let asset = match result {
            Ok(asset) => asset,
            Err(error) => {
                self.text_error = Some(format!("Could not load image: {error}"));
                return;
            }
        };
        // Copies left only in this list are neither shown nor reachable by undo.
        self.picture_assets.retain(|cached| {
            let used = Arc::strong_count(cached) > 1;
            if !used {
                cx.drop_image(cached.preview.clone(), None);
            }
            used
        });
        let used = self.picture_assets.iter().map(|asset| asset.pixels.len()).sum::<usize>();
        if used + asset.pixels.len() > MAX_PICTURES_BYTES {
            self.text_error =
                Some("Image memory limit reached. Remove all changes to insert more.".into());
            return;
        }
        let image = [self.source.width, self.source.height];
        let around = self.edits.crop.unwrap_or(PixelRegion {
            x: 0,
            y: 0,
            width: image[0],
            height: image[1],
        });
        let (width, height) = asset.pixels.dimensions();
        let natural = PixelRegion { x: 0, y: 0, width, height };
        let zoom = (around.width as f32 * 0.6 / width as f32)
            .min(around.height as f32 * 0.6 / height as f32)
            .min(1.0);
        let asset = Arc::new(asset);
        let area = area.unwrap_or_else(|| LensAnnotation::placed(natural, around, zoom, image));
        match self.edits.add_picture(Picture { area, asset: asset.clone() }) {
            Some(selected) => {
                self.picture_assets.push(asset);
                self.select_tool(Tool::Select, cx);
                self.selected = Some(selected);
            }
            None => self.text_error = Some("The document already has 100 marks".into()),
        }
    }
    fn prepare_pending_effect(&mut self, cx: &mut Context<Self>) {
        if self
            .effects_cancel
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.pending_effect = None;
            return;
        }
        match self.pending_effect.take() {
            Some(Tool::Blur) if self.tool == Tool::Blur => self.prepare_blur(cx),
            Some(Tool::Pixelate) if self.tool == Tool::Pixelate => self.prepare_pixelation(cx),
            _ => {}
        }
    }
    fn prepare_blur(&mut self, cx: &mut Context<Self>) {
        if self.blur.is_some() || self.blur_loading {
            return;
        }
        if self.pixelation_loading || self.text_loading {
            self.pending_effect = Some(Tool::Blur);
            return;
        }
        self.blur_loading = true;
        self.blur_error = None;
        let source = self.source.pixels.clone();
        let cancelled = self.effects_cancel.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    app_core::blur_preview_bgra(&source, || {
                        cancelled.load(std::sync::atomic::Ordering::Relaxed)
                    })
                    .map(|preview| {
                        Arc::new(gpui::RenderImage::new(vec![image::Frame::new(preview)]))
                    })
                    .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |this, cx| {
                this.blur_loading = false;
                match result {
                    Ok(preview) => this.blur = Some(preview),
                    Err(error) => this.blur_error = Some(error),
                }
                this.prepare_pending_effect(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
    fn prepare_pixelation(&mut self, cx: &mut Context<Self>) {
        if self.pixelation.is_some() || self.pixelation_loading {
            return;
        }
        if self.blur_loading || self.text_loading {
            self.pending_effect = Some(Tool::Pixelate);
            return;
        }
        self.pixelation_loading = true;
        self.pixelation_error = None;
        let source = self.source.pixels.clone();
        let cancelled = self.effects_cancel.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let is_cancelled = || cancelled.load(std::sync::atomic::Ordering::Relaxed);
                    let grid = app_core::PixelationGrid::prepare(&source, is_cancelled)
                        .map_err(|e| e.to_string())?;
                    let preview = grid.preview_bgra(is_cancelled).map_err(|e| e.to_string())?;
                    Ok::<_, String>((
                        Arc::new(grid),
                        Arc::new(gpui::RenderImage::new(vec![image::Frame::new(preview)])),
                    ))
                })
                .await;
            this.update(cx, |this, cx| {
                this.pixelation_loading = false;
                match result {
                    Ok(prepared) => this.pixelation = Some(prepared),
                    Err(error) => this.pixelation_error = Some(error),
                }
                this.prepare_pending_effect(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
    fn finish_selection_drag(
        &mut self,
        position: [f32; 2],
        scale: f32,
        image: [u32; 2],
        cx: &mut Context<Self>,
    ) {
        if self.tool != Tool::Select {
            return;
        }
        if let (Some(start), Some(selected)) = (self.drag.take(), self.selected) {
            self.edits.transform_selected(
                selected,
                self.resize_handle,
                [
                    (position[0] - start[0]) / scale,
                    (position[1] - start[1]) / scale,
                ],
                image,
            );
            cx.notify();
        }
    }
    fn duplicate_selection(&mut self, cx: &mut Context<Self>) {
        if self.tool != Tool::Select
            || self.drag.is_some()
            || self.text_draft.is_some()
            || self.text_loading
        {
            return;
        }
        if let Some(selected) = self.selected
            && let Ok(copy) = self
                .edits
                .duplicate(selected, [self.source.width, self.source.height])
        {
            self.selected = Some(copy);
            self.resize_handle = None;
            cx.notify();
        }
    }
    fn delete_selection(&mut self, cx: &mut Context<Self>) {
        if self.text_draft.is_some() || self.text_loading {
            return;
        }
        if self.tool == Tool::Select
            && let Some(selected) = self.selected.take()
        {
            self.color_picker = None;
            self.font_picker = None;
            self.edits.delete_selected(selected);
            self.drag = None;
            cx.notify();
        }
    }
    fn export(&self, mode: OutputMode, cx: &mut Context<Self>) {
        // Without a chosen area the outlined window is the selection, as with a click.
        self.export_area(self.edits.crop.or(self.offered), mode, cx);
    }

    /// `area` is what the user chose; without one the whole image is used but not remembered.
    fn export_area(&self, area: Option<PixelRegion>, mode: OutputMode, cx: &mut Context<Self>) {
        if self.orientation_loading || self.orientation_error.is_some() || self.output_blocked() {
            return;
        }
        let owner = self.owner.clone();
        let source = self.source.clone();
        let regions = self.edits.regions.clone();
        let session = self.session();
        let remembered =
            area.and_then(|area| app_core::RememberedRegion::from_snapshot(&source, area).ok());
        let crop = area.or_else(|| {
            (self.origin != EditorOrigin::Image || !self.edits.cuts.is_empty()).then_some(PixelRegion {
                x: 0,
                y: 0,
                width: self.source.width,
                height: self.source.height,
            })
        });
        let annotations = self.edits.ordered_annotations();
        let pixelations = self.edits.pixelations.clone();
        let blurs = self.edits.blurs.clone();
        let cuts = self.cuts();
        let pixelation = self.pixelation.as_ref().map(|(grid, _)| grid.clone());
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| {
                    if session.is_some_and(|session| {
                        !this.selection_current(session.generation, &source.display_id, cx)
                    }) {
                        return;
                    }
                    this.export_redaction(
                        source,
                        regions,
                        crop,
                        remembered,
                        annotations,
                        pixelations,
                        pixelation,
                        blurs,
                        cuts,
                        mode,
                        cx,
                    )
                })
                .ok();
        });
    }

    fn cuts(&self) -> Vec<app_core::ImageCut> {
        self.edits.cuts.iter().map(|cut| cut.band()).collect()
    }

    fn cuts_take_everything(&self) -> bool {
        let area = self.edits.crop.unwrap_or(PixelRegion {
            x: 0,
            y: 0,
            width: self.source.width,
            height: self.source.height,
        });
        !self.edits.cuts.is_empty() && !app_core::cuts_leave_something(area, &self.cuts())
    }

    fn session(&self) -> Option<OverlaySession> {
        match self.origin {
            EditorOrigin::Overlay(session) => Some(session),
            _ => None,
        }
    }

    pub(super) fn new_capture(&self) -> bool {
        self.origin != EditorOrigin::Image
    }

    pub(super) fn in_overlay(&self) -> bool {
        self.session().is_some()
    }

    pub(super) fn leads(&self) -> bool {
        self.session().is_some_and(|session| session.lead)
    }

    /// Enter and a double click do what the user configured for this kind of capture.
    fn confirm_mode(&self) -> OutputMode {
        match self.origin {
            EditorOrigin::Image => OutputMode::CopyOnly,
            EditorOrigin::Capture(profile)
            | EditorOrigin::Overlay(OverlaySession { profile, .. }) => match profile {
                CaptureOutputProfile::SaveOnly => OutputMode::SaveOnly,
                CaptureOutputProfile::SaveAndCopy => OutputMode::SaveAndCopy,
                CaptureOutputProfile::CopyOnly | CaptureOutputProfile::AnnotateFirst => {
                    OutputMode::CopyOnly
                }
            },
        }
    }

    fn confirm(&self, cx: &mut Context<Self>) {
        // Nothing drawn and nothing outlined: there is no selection to confirm yet.
        if self.in_overlay()
            && self.tool == Tool::Crop
            && self.unchanged()
            && self.offered.is_none()
        {
            return;
        }
        self.export(self.confirm_mode(), cx);
    }

    /// The first area runs the configured action; a kept one is only adjusted.
    fn finishes_on_release(&self) -> bool {
        self.session().is_some_and(|session| session.instant) && self.edits.crop.is_none()
    }

    /// From here on the capture is finished explicitly.
    fn keep_open(&mut self) {
        if let EditorOrigin::Overlay(session) = &mut self.origin {
            session.instant = false;
        }
    }

    fn finish_instantly(&self, area: PixelRegion, cx: &mut Context<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        let owner = self.owner.clone();
        let source = self.source.clone();
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| {
                    if this.selection_current(session.generation, &source.display_id, cx) {
                        this.save_selection(source, area, session.profile, cx);
                    }
                })
                .ok();
        });
    }

    #[cfg(test)]
    pub(super) fn insert_for_test(&mut self, pixels: image::RgbaImage, cx: &mut Context<Self>) {
        let image = [self.source.width, self.source.height];
        let picture = prepare_picture(Arc::new(pixels), image, || false);
        self.place_picture(picture, None, cx);
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn reached(&self) -> Option<PixelRegion> {
        self.reach
    }

    #[cfg(test)]
    pub(super) fn writes_balloon(&self) -> Option<[u32; 2]> {
        self.text_draft.as_ref()?.tip
    }

    #[cfg(test)]
    pub(super) fn contents(&self) -> (usize, Option<PixelRegion>) {
        (
            self.edits.order.len() + self.edits.regions.len(),
            self.edits.crop,
        )
    }

    /// Work on this display that must not be left behind by moving the pointer away.
    pub(super) fn engaged(&self) -> bool {
        !self.unchanged()
            || self.drag.is_some()
            || self.text_draft.is_some()
            || self.text_loading
            || self.picture_loading
            || self.orientation_loading
            || self.orientation_error.is_some()
    }

    pub(super) fn hand_over(&mut self, window: &Window, cx: &mut Context<Self>) -> ToolState {
        let instant = self.session().is_some_and(|session| session.instant);
        self.color_picker = None;
        self.font_picker = None;
        self.set_lead(false, window, cx);
        ToolState {
            instant,
            toolbar_bottom: self.toolbar_bottom,
            tool: self.tool,
            family_tools: self.family_tools,
            frame_color: self.frame_color,
            highlight_opacity: self.highlight_opacity,
            spotlight_color: self.spotlight_color,
            spotlight_opacity: self.spotlight_opacity,
            stroke_width: self.stroke_width,
            shape_filled: self.shape_filled,
            mark_style: self.mark_style,
            number_style: self.number_style,
            eraser_width: self.eraser_width,
            sticker: self.sticker,
            text_font: self.text_font.clone(),
            text_size: self.text_size,
            text_bold: self.text_bold,
            text_italic: self.text_italic,
            lens_zoom: self.lens_zoom,
        }
    }

    pub(super) fn take_over(
        &mut self,
        tools: ToolState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_lead(true, window, cx);
        if let EditorOrigin::Overlay(session) = &mut self.origin {
            session.instant = tools.instant;
        }
        self.toolbar_bottom = tools.toolbar_bottom;
        self.family_tools = tools.family_tools;
        self.frame_color = tools.frame_color;
        self.highlight_opacity = tools.highlight_opacity;
        self.spotlight_color = tools.spotlight_color;
        self.spotlight_opacity = tools.spotlight_opacity;
        self.stroke_width = tools.stroke_width;
        self.shape_filled = tools.shape_filled;
        self.mark_style = tools.mark_style;
        self.number_style = tools.number_style;
        self.eraser_width = tools.eraser_width;
        self.sticker = tools.sticker;
        self.text_font = tools.text_font;
        self.text_size = tools.text_size;
        self.text_bold = tools.text_bold;
        self.text_italic = tools.text_italic;
        self.lens_zoom = tools.lens_zoom;
        self.select_tool(tools.tool, cx);
    }

    pub(super) fn set_lead(&mut self, lead: bool, window: &Window, cx: &mut Context<Self>) {
        if let EditorOrigin::Overlay(session) = &mut self.origin {
            session.lead = lead;
        }
        self.elsewhere = false;
        self.offered = None;
        self.hovered_grip = None;
        // Only the display under the pointer shows picking aids.
        self.pointer = crate::overlay_pointer(window).filter(|_| lead);
        cx.notify();
    }

    pub(super) fn set_elsewhere(&mut self, elsewhere: bool, cx: &mut Context<Self>) {
        if self.elsewhere != elsewhere {
            self.elsewhere = elsewhere;
            cx.notify();
        }
    }

    pub(super) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// The overlay moved onto its display; a drag that began before has no meaning any more.
    pub(super) fn settle(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.crop_grip = None;
        self.pen_trace.clear();
        self.offered = None;
        self.pointer = crate::overlay_pointer(window);
        cx.notify();
    }

    fn set_zoom(&mut self, zoom: Option<f32>, current: f32, cx: &mut Context<Self>) {
        let old = self.zoom.unwrap_or(current);
        self.pan = if let Some(next) = zoom {
            self.pan.map(|offset| offset * next / old)
        } else {
            [0.0; 2]
        };
        self.zoom = zoom;
        self.drag = None;
        cx.notify();
    }
    pub fn new(
        source: CapturedImage,
        render_image: Arc<gpui::RenderImage>,
        owner: gpui::WeakEntity<CaptureWorkspace>,
        origin: EditorOrigin,
        upload_available: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            original_geometry: source.display_geometry,
            prepared_orientation: BaseOrientation::default(),
            orientation_loading: false,
            orientation_error: None,
            source,
            render_image,
            focus,
            owner,
            origin,
            elsewhere: false,
            #[cfg(target_os = "windows")]
            reach: None,
            #[cfg(target_os = "windows")]
            spanning: None,
            offered: None,
            upload_available,
            toolbar_bottom: false,
            toolbar_height: std::rc::Rc::new(std::cell::Cell::new(0.0)),
            edits: RectEdits::default(),
            drag: None,
            press: crate::selection::Press::new(),
            carrying: false,
            end: [0.0; 2],
            crop_grip: None,
            hovered_grip: None,
            pointer: None,
            pick_targets: Vec::new(),
            layout: None,
            tool: if matches!(origin, EditorOrigin::Overlay(_)) {
                Tool::Crop
            } else {
                Tool::Arrow
            },
            family_tools: FAMILIES.map(|family| family[0]),
            color_picker: None,
            font_picker: None,
            frame_color: 0xef4444,
            highlight_opacity: 85,
            spotlight_color: 0,
            spotlight_opacity: 191,
            stroke_width: 3,
            shape_filled: false,
            mark_style: MarkStyle::default(),
            number_style: NumberStyle::default(),
            selected: None,
            resize_handle: None,
            zoom: None,
            pan: [0.0; 2],
            pixelation: None,
            effects_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            pixelation_loading: false,
            pixelation_error: None,
            blur: None,
            blur_loading: false,
            blur_error: None,
            pending_effect: None,
            text_draft: None,
            text_assets: Vec::new(),
            text_font: stickers::last_font(cx),
            text_size: 24,
            text_bold: false,
            text_italic: false,
            text_loading: false,
            close_on_release: false,
            text_error: None,
            text_job: 0,
            text_cancel: None,
            lens_zoom: 2,
            eraser_width: 32,
            sticker: 0,
            picture_loading: false,
            picture_assets: Vec::new(),
            pen_trace: Vec::new(),
            pen_limit_hit: false,
            pen_capacity: app_core::MAX_PEN_POINTS,
        }
    }

    /// Start from an area picked in the capture overlay; it is not an undo step.
    pub(super) fn with_crop(mut self, crop: Option<PixelRegion>) -> Self {
        self.edits.crop = crop;
        self
    }

    pub(super) fn set_pick_targets(
        &mut self,
        windows: &[app_core::WindowInfo],
        own_process: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.pick_targets =
            crate::selection::window_targets(windows, &self.source, own_process);
        cx.notify();
    }

    /// The crop a drag from `start` to `end` produces; a frozen capture also accepts a click.
    fn dragged_crop(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        scale: f32,
        square: bool,
    ) -> Option<PixelRegion> {
        let image = [self.source.width, self.source.height];
        if let (Some(grip), Some(area)) = (self.crop_grip, self.edits.crop) {
            let delta = [(end[0] - start[0]) / scale, (end[1] - start[1]) / scale];
            return Some(crate::selection::adjust(area, grip, delta, image));
        }
        if self.in_overlay() && !self.press.drags(start, end) {
            return Some(self.target_at(start.map(|value| value / scale)));
        }
        PixelRegion::from_drag_constrained(
            start,
            end,
            [image[0] as f32 * scale, image[1] as f32 * scale],
            image,
            square,
        )
    }

    fn target_at(&self, at: [f32; 2]) -> PixelRegion {
        let targets = if self.prepared_orientation == BaseOrientation::default() {
            self.pick_targets.as_slice()
        } else {
            &[]
        };
        crate::selection::target_at(targets, at, [self.source.width, self.source.height])
    }

    fn finish_crop(
        &mut self,
        start: [f32; 2],
        end: [f32; 2],
        scale: f32,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let crop = self.dragged_crop(start, end, scale, modifiers.shift);
        self.crop_grip = None;
        let Some(crop) = crop else {
            return;
        };
        let finishes = self.finishes_on_release() && !modifiers.secondary(cx);
        if finishes && self.unchanged() {
            self.finish_instantly(crop, cx);
            return;
        }
        if Some(crop) != self.edits.crop {
            self.edits.set_crop(Some(crop));
        }
        if finishes {
            // If this is refused, for example by a running output, the area stays for another try.
            self.confirm(cx);
        } else {
            self.keep_open();
        }
    }

    /// Right click undoes the nearest thing: an entry, a drag, a mark, the area, the capture.
    fn clear_or_cancel(
        &mut self,
        at: [f32; 2],
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text_draft.is_some() {
            self.cancel_text(window, cx);
        } else if self.drag.take().is_some() {
            self.crop_grip = None;
            self.pen_trace.clear();
            #[cfg(target_os = "windows")]
            self.stop_spanning(cx);
            cx.notify();
        } else if self.text_loading {
            // The label is about to appear; removing something else now would surprise.
        } else if let Some(mark) = self.edits.pick(at, 5.0 / scale) {
            self.edits.delete_selected(mark);
            self.selected = None;
            cx.notify();
        } else if self.tool == Tool::Crop
            && self
                .edits
                .crop
                .is_some_and(|area| crate::selection::contains(area, at))
        {
            self.edits.set_crop(None);
            self.hovered_grip = None;
            cx.notify();
        } else {
            self.close_on_release = true;
        }
    }

    /// Closing on the press would leave the release to the program below, which then opens its
    /// own menu.
    fn right_released(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.close_on_release) {
            self.cancel(cx);
        }
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        let session = self.session();
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| match session {
                    Some(session) => this.cancel_selection(session.generation, cx),
                    None => this.close_editor(cx),
                })
                .ok();
        });
    }

    fn request_lead(&self, clicked: bool, window: &Window, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        let window = window.window_handle().window_id();
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| this.lead_overlay(window, clicked, cx))
                .ok();
        });
    }

    fn render_waiting_dim(&self) -> gpui::AnyElement {
        #[cfg(target_os = "windows")]
        if let Some(area) = self.reach {
            let width = self.source.width as f32;
            return gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let scale = f32::from(bounds.size.width) / width;
                    crate::selection::paint_area(window, cx, bounds, area, scale, false, true);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element();
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(rgba(crate::selection::DIM))
            .into_any_element()
    }

    /// A display without the tools: its frozen image, dimmed.
    fn render_waiting(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .font(crate::theme::ui_font(cx))
            .relative()
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .track_focus(&self.focus)
            .key_context("RedactionEditor")
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| this.cancel(cx)))
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, window, cx| {
                if !this.elsewhere {
                    this.request_lead(false, window, cx);
                }
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.request_lead(true, window, cx)),
            )
            .id("overlay-waiting")
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.set_elsewhere(false, cx);
                }
            }))
            .child(img(self.render_image.clone()).absolute().top_0().left_0().size_full())
            .child(self.render_waiting_dim())
            .when(self.elsewhere, |view| {
                view.child(
                    crate::selection::chip(cx)
                        .relative()
                        .mt_4()
                        .h(px(32.))
                        .child(tr("Continue on the other display · Esc cancels")),
                )
            })
            .into_any_element()
    }
}

/// The first area of a capture may be dragged on over other displays.
#[cfg(target_os = "windows")]
impl RedactionEditor {
    /// The whole dragged area, as long as nothing ties it to this display.
    fn desktop_drag(&self, end: [f32; 2], scale: f32, square: bool) -> Option<app_core::ScreenArea> {
        let start = self.drag?;
        let place = self.source.display_geometry.filter(|place| {
            (place.width, place.height) == (self.source.width, self.source.height)
        })?;
        (self.in_overlay()
            && self.tool == Tool::Crop
            && self.unchanged()
            && self.crop_grip.is_none()
            && !self.carrying)
            .then(|| {
                let scaled = |at: [f32; 2]| at.map(|value| value / scale);
                crate::area_pick::dragged_area(place, scaled(start), scaled(end), square)
            })
    }

    pub(super) fn set_reach(&mut self, reach: Option<PixelRegion>, cx: &mut Context<Self>) {
        if self.reach != reach {
            self.reach = reach;
            cx.notify();
        }
    }

    pub(super) fn set_spanning(&mut self, size: Option<[u32; 2]>, cx: &mut Context<Self>) {
        if self.spanning != size {
            self.spanning = size;
            cx.notify();
        }
    }

    fn spread(&self, area: Option<app_core::ScreenArea>, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        cx.defer(move |cx| {
            owner.update(cx, |this, cx| this.spread_selection(area, cx)).ok();
        });
    }

    fn stop_spanning(&mut self, cx: &mut Context<Self>) {
        if self.spanning.take().is_some() {
            self.spread(None, cx);
        }
    }

    fn drag_outside(&mut self, end: [f32; 2], scale: f32, square: bool, cx: &mut Context<Self>) {
        self.end = end;
        match self.desktop_drag(end, scale, square) {
            Some(area) => self.spread(Some(area), cx),
            None => self.stop_spanning(cx),
        }
        cx.notify();
    }

    fn release_outside(
        &mut self,
        end: [f32; 2],
        scale: f32,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let area = self
            .desktop_drag(end, scale, modifiers.shift)
            .filter(|_| self.spanning.is_some() && !modifiers.secondary(cx));
        self.stop_spanning(cx);
        cx.notify();
        let Some(start) = self.drag.take() else {
            return;
        };
        let (Some(area), Some(session)) = (area, self.session()) else {
            self.finish_crop(start, end, scale, modifiers, cx);
            return;
        };
        let owner = self.owner.clone();
        let display = self.source.display_id.clone();
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| {
                    if this.selection_current(session.generation, &display, cx) {
                        this.capture_areas(vec![area], session.profile, cx);
                    }
                })
                .ok();
        });
    }

    /// Windows keeps sending the pointer here while the button is held, but elements only see
    /// it inside the window.
    fn watch_other_displays(
        &self,
        origin: [f32; 2],
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.tool != Tool::Crop || self.drag.is_none() || !self.in_overlay() {
            return None;
        }
        let view = cx.entity().downgrade();
        let released = view.clone();
        let local = move |at: gpui::Point<gpui::Pixels>| {
            [f32::from(at.x) - origin[0], f32::from(at.y) - origin[1]]
        };
        Some(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                        if phase != gpui::DispatchPhase::Capture || !event.dragging() {
                            return;
                        }
                        view.update(cx, |this, cx| {
                            if bounds.contains(&event.position) {
                                this.stop_spanning(cx);
                            } else if this.drag.is_some() {
                                let end = local(event.position);
                                this.drag_outside(end, scale, event.modifiers.shift, cx);
                            }
                        })
                        .ok();
                    });
                    window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                        if phase != gpui::DispatchPhase::Capture
                            || event.button != gpui::MouseButton::Left
                            || bounds.contains(&event.position)
                        {
                            return;
                        }
                        released
                            .update(cx, |this, cx| {
                                let end = local(event.position);
                                this.release_outside(end, scale, event.modifiers, cx);
                            })
                            .ok();
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }
}

#[cfg(not(target_os = "windows"))]
impl RedactionEditor {
    fn watch_other_displays(
        &self,
        _: [f32; 2],
        _: f32,
        _: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        None
    }
}

impl Render for RedactionEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = crate::theme::current(cx);
        let in_overlay = self.in_overlay();
        if in_overlay && !self.leads() {
            return self.render_waiting(cx);
        }
        if self.orientation_loading || self.orientation_error.is_some() {
            return div()
                .size_full()
                .bg(rgb(theme.background))
                .text_color(rgb(theme.text))
                .flex()
                .flex_col()
                .track_focus(&self.focus)
                .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| this.cancel(cx)))
                .when(!in_overlay, |view| {
                    view.child(editor_title_bar(self.origin, cx))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .p_4()
                        .gap_3()
                        .child(
                            self.orientation_error
                                .clone()
                                .map_or_else(|| tr("Transforming image…"), tr),
                        )
                        .child(capture_button(
                            cx,
                            "transform-cancel",
                            "Cancel",
                            false,
                            cx.listener(|this, _, _, cx| this.cancel(cx)),
                        )),
                )
                .into_any_element();
        }
        let titlebar_h = if in_overlay {
            0.0
        } else if theme.workbench {
            crate::ui::tokens::WORKBENCH_BAR
        } else {
            f32::from(TITLE_BAR_HEIGHT)
        };
        let viewport = window.viewport_size();
        let layout = [f32::from(viewport.width), f32::from(viewport.height)];
        if self.layout != Some(layout) {
            self.drag = None;
            self.layout = Some(layout);
        }
        let toolbar_height = if self.toolbar_height.get() > 0.0 {
            self.toolbar_height.get().min(layout[1] * 0.6)
        } else {
            100.0
        };
        let toolbar_owner = cx.entity().downgrade();
        let inset = if in_overlay {
            0.0
        } else if theme.workbench {
            8.0
        } else {
            16.0
        };
        let measured_toolbar = self.toolbar_height.clone();
        // Floating rows keep a margin on both sides, a flat bar one to the image.
        let toolbar_margin = if in_overlay { TOOLBAR_MARGIN } else { 0.0 };
        let toolbar_space = if in_overlay { TOOLBAR_MARGIN * 2.0 } else { inset };
        let workspace_top = if in_overlay {
            0.0
        } else {
            toolbar_height + titlebar_h
        };
        let workspace_bottom = if in_overlay {
            0.0
        } else {
            FOOTER_HEIGHT + inset
        };
        let available = [
            f32::from(viewport.width) - inset * 2.0,
            f32::from(viewport.height) - workspace_top - workspace_bottom,
        ];
        let dimensions = self.source.pixels.dimensions();
        let fit_scale = (available[0].max(1.0) / dimensions.0 as f32)
            .min(available[1].max(1.0) / dimensions.1 as f32);
        let scale = self.zoom.unwrap_or(fit_scale);
        let size = [dimensions.0 as f32 * scale, dimensions.1 as f32 * scale];
        self.pan = clamp_pan(self.pan, size, available);
        let dpi = window.scale_factor();
        let minimum = fit_scale.min(0.05 / dpi);
        let maximum = 8.0 / dpi;
        let origin = [
            (f32::from(viewport.width) - size[0]) / 2.0 + self.pan[0],
            workspace_top + (available[1].max(1.0) - size[1]) / 2.0 + self.pan[1],
        ];
        let whole = PixelRegion {
            x: 0,
            y: 0,
            width: dimensions.0,
            height: dimensions.1,
        };
        let moving = self.drag.is_some_and(|start| {
            (self.end[0] - start[0])
                .abs()
                .max((self.end[1] - start[1]).abs())
                >= crate::selection::CLICK_DISTANCE
        });
        // Aids for choosing an area on the frozen display.
        let picking = in_overlay
            && self.tool == Tool::Crop
            && (self.edits.crop.is_none() || self.drag.is_some());
        let mut displayed = self.edits.snapshot();
        if self.tool == Tool::Select
            && let (Some(start), Some(selected)) = (self.drag, self.selected)
        {
            displayed.transform(
                selected,
                self.resize_handle,
                [
                    (self.end[0] - start[0]) / scale,
                    (self.end[1] - start[1]) / scale,
                ],
                [dimensions.0, dimensions.1],
            );
        }
        let mut selected_bounds = if self.tool == Tool::Select {
            self.selected
                .and_then(|selected| displayed.bounds(selected))
        } else {
            None
        };
        let resize_handles = if self.tool == Tool::Select {
            self.selected
                .map_or_else(Vec::new, |selected| displayed.handles(selected))
        } else {
            Vec::new()
        };
        let mut preview = displayed.regions;
        let mut paint_order = displayed.order;
        let mut frame_preview = displayed.frames;
        let mut highlight_preview = displayed.highlights;
        let mut pen_preview = displayed.pens;
        let mut arrow_preview = displayed.arrows;
        let mut ellipse_preview = displayed.ellipses;
        let mut pixelation_preview = displayed.pixelations;
        let pixelation_render = self.pixelation.as_ref().map(|(_, render)| render.clone());
        let mut blur_preview = displayed.blurs;
        let text_preview = displayed.texts;
        let mut lens_preview = displayed.lenses;
        let picture_preview = displayed.pictures;
        let mut cut_preview = displayed.cuts;
        let mut balloon_preview = self
            .text_draft
            .as_ref()
            .filter(|draft| draft.editing.is_none())
            .and_then(|draft| Some(self.balloon_sketch(draft.tip?, draft.position)));
        let blur_render = self.blur.clone();
        let mut crop_preview = self.edits.crop;
        if let Some(start) = self.drag {
            if self.tool == Tool::Select {
                // Transforms are previewed in metadata above and committed on release.
            } else if self.tool.freehand() {
                if let Some(pen) = self.freehand_stroke() {
                    paint_order.push(Selected::Pen(pen_preview.len()));
                    pen_preview.push(pen);
                }
            } else if self.tool == Tool::Line {
                if let Some(mut line) = line_from_drag(
                    start,
                    self.end,
                    size,
                    [dimensions.0, dimensions.1],
                    self.frame_color,
                    self.stroke_width,
                    window.modifiers().shift,
                ) {
                    line.style = self.mark_style;
                    paint_order.push(Selected::Pen(pen_preview.len()));
                    pen_preview.push(line);
                }
            } else if self.tool == Tool::Arrow {
                if let Some(mut arrow) = ArrowAnnotation::from_drag_constrained(
                    start,
                    self.end,
                    size,
                    [dimensions.0, dimensions.1],
                    self.frame_color,
                    window.modifiers().shift,
                ) {
                    arrow.width = self.stroke_width;
                    arrow.style = self.mark_style;
                    paint_order.push(Selected::Arrow(arrow_preview.len()));
                    arrow_preview.push(arrow);
                }
            } else if self.tool == Tool::Balloon {
                if moving {
                    let image = [dimensions.0, dimensions.1];
                    balloon_preview = Some(self.balloon_sketch(
                        pen_point(start, scale, image),
                        pen_point(self.end, scale, image),
                    ));
                }
            } else if self.tool == Tool::Crop {
                crop_preview = self
                    .dragged_crop(start, self.end, scale, window.modifiers().shift)
                    .or(crop_preview);
            } else if let Some(region) = PixelRegion::from_drag_constrained(
                start,
                self.end,
                size,
                [dimensions.0, dimensions.1],
                window.modifiers().shift,
            ) {
                if self.tool == Tool::Pixelate {
                    if self.pixelation.is_some() {
                        pixelation_preview.push(region);
                    }
                } else if self.tool == Tool::Blur {
                    if self.blur.is_some() {
                        blur_preview.push(region);
                    }
                } else if self.tool == Tool::Cut {
                    cut_preview.push(Cut::dragged(region, [dimensions.0, dimensions.1]));
                } else if self.tool == Tool::Copy {
                    paint_order.push(Selected::Lens(lens_preview.len()));
                    lens_preview.push(LensAnnotation::copy(region, [dimensions.0, dimensions.1]));
                    selected_bounds = Some(region);
                } else if self.tool == Tool::Lens {
                    paint_order.push(Selected::Lens(lens_preview.len()));
                    lens_preview.push(self.lens(region));
                } else if self.tool == Tool::Frame {
                    paint_order.push(Selected::Frame(frame_preview.len()));
                    frame_preview.push(FrameAnnotation {
                        style: self.mark_style,
                        filled: self.shape_filled,
                        width: self.stroke_width,
                        area: region,
                        color: self.frame_color,
                    });
                } else if matches!(self.tool, Tool::Highlight | Tool::Spotlight) {
                    paint_order.push(Selected::Highlight(highlight_preview.len()));
                    highlight_preview.push(HighlightAnnotation {
                        outside: self.tool == Tool::Spotlight,
                        opacity: if self.tool == Tool::Spotlight {
                            self.spotlight_opacity
                        } else {
                            self.highlight_opacity
                        },
                        area: region,
                        color: if self.tool == Tool::Spotlight {
                            self.spotlight_color
                        } else {
                            self.frame_color
                        },
                    });
                } else {
                    if self.tool == Tool::Ellipse {
                        paint_order.push(Selected::Ellipse(ellipse_preview.len()));
                        ellipse_preview.push(FrameAnnotation {
                            style: self.mark_style,
                            filled: self.shape_filled,
                            width: self.stroke_width,
                            area: region,
                            color: self.frame_color,
                        });
                    } else {
                        preview.push(region);
                    }
                }
            }
        }
        let outlined = crop_preview.or_else(|| {
            let pointer = self.pointer.filter(|_| picking)?;
            Some(self.target_at([
                (f32::from(pointer.x) - origin[0]) / scale,
                (f32::from(pointer.y) - origin[1]) / scale,
            ]))
        });
        self.offered = outlined.filter(|_| picking && self.edits.crop.is_none() && self.drag.is_none());
        let adjustable = self.tool == Tool::Crop && self.edits.crop.is_some();
        #[cfg(target_os = "windows")]
        let spans = self.spanning.is_some();
        #[cfg(not(target_os = "windows"))]
        let spans = false;
        let result = crop_preview.unwrap_or(whole);
        let view_state = toolbar::ViewState {
            scale,
            minimum,
            maximum,
            dpi,
            size: [result.width, result.height],
        };
        let cursor = match (self.tool, self.crop_grip.or(self.hovered_grip)) {
            (Tool::Select, _) => gpui::CursorStyle::Arrow,
            (Tool::Text, _) => gpui::CursorStyle::IBeam,
            (Tool::Crop, Some(grip)) => crate::selection::grip_cursor(grip),
            _ => gpui::CursorStyle::Crosshair,
        };
        let underlay = Underlay {
            image: self.render_image.clone(),
            effects: if lens_preview.is_empty() {
                Default::default()
            } else {
                [
                    (blur_render.clone(), blur_preview.clone()),
                    (pixelation_render.clone(), pixelation_preview.clone()),
                ]
            },
            redactions: if lens_preview.is_empty() { Vec::new() } else { preview.clone() },
            size: [dimensions.0, dimensions.1],
            background: theme.background,
        };
        div()
            .font(crate::theme::ui_font(cx))
            .relative()
            .size_full()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.text))
            .track_focus(&self.focus)
            .key_context("RedactionEditor")
            .when(!in_overlay, |view| view.child(editor_title_bar(self.origin, cx)))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                if this.text_draft.is_some() || this.text_loading || this.font_picker.is_some() {return;}
                let modifiers = event.keystroke.modifiers;
                let output = match event.keystroke.key.as_str() {
                    "c" if modifiers == gpui::Modifiers::secondary_key(cx) => Some(OutputMode::CopyOnly),
                    "s" if modifiers == gpui::Modifiers::secondary_key(cx) => Some(OutputMode::SaveOnly),
                    // A focused button keeps Enter for itself.
                    "enter" if !modifiers.modified() && this.focus.is_focused(window) => {
                        if !event.is_held { this.confirm(cx); }
                        cx.stop_propagation(); return;
                    }
                    "space" if in_overlay && this.tool == Tool::Crop && this.drag.is_some() => {
                        this.carrying = this.crop_grip.is_none();
                        cx.stop_propagation(); return;
                    }
                    // The whole display, whatever is under the pointer.
                    "space" if in_overlay && !modifiers.modified() && this.tool == Tool::Crop && this.focus.is_focused(window) => {
                        if !event.is_held { this.export_area(Some(whole), this.confirm_mode(), cx); }
                        cx.stop_propagation(); return;
                    }
                    _ => None,
                };
                if let Some(output) = output {
                    if !event.is_held { this.export(output, cx); }
                    cx.stop_propagation(); return;
                }
                if event.keystroke.key == "v" && modifiers == gpui::Modifiers::secondary_key(cx) {
                    if !event.is_held { this.paste_picture(cx); }
                    cx.stop_propagation(); return;
                }
                if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function || event.prefer_character_input { return; }
                let key = event.keystroke.key.as_str();
                if !modifiers.shift
                    && let Some(tool) = Tool::shortcut(key)
                {
                    this.select_tool(tool, cx);
                    cx.stop_propagation(); return;
                }
                if in_overlay && this.tool == Tool::Crop && this.focus.is_focused(window)
                    && let Some(delta) = nudge_delta(key, modifiers.shift)
                {
                    match this.edits.crop.filter(|_| this.drag.is_none()) {
                        Some(area) => {
                            this.edits.set_crop(Some(crate::selection::adjust(area, [0, 0], delta, [this.source.width, this.source.height])));
                            cx.notify();
                        }
                        None => crate::selection::step_pointer(delta),
                    }
                    cx.stop_propagation(); return;
                }
                if this.tool == Tool::Select && this.drag.is_none()
                    && let (Some(selected),Some(delta)) = (this.selected,nudge_delta(key,modifiers.shift))
                {
                    this.edits.transform_selected(selected,None,delta,[this.source.width,this.source.height]);
                    cx.stop_propagation(); cx.notify();
                }
            }))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, _| {
                if event.keystroke.key == "space" { this.carrying = false; }
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, window, cx| {if this.close_font_picker(window,cx){}else if this.color_picker.take().is_some(){window.focus(&this.focus,cx);cx.notify();}else if this.text_draft.is_some(){this.cancel_text(window,cx);}else if this.tool.freehand() && this.drag.is_some(){this.cancel_pen(cx);}else{this.cancel(cx);}}))
            .on_action(cx.listener(|this, _: &DeleteAnnotation, _, cx| this.delete_selection(cx)))
            .on_action(cx.listener(|this, _: &DuplicateAnnotation, _, cx| this.duplicate_selection(cx)))
            .on_modifiers_changed(cx.listener(|this, _, _, cx| {
                if this.drag.is_some() && this.tool != Tool::Select && !this.tool.freehand() {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &UndoRedaction, window, cx| this.change_history(false, window, cx)))
            .on_action(cx.listener(|this, _: &RedoRedaction, window, cx| this.change_history(true, window, cx)))
            .when(in_overlay, |view| view.on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| this.clear_or_cancel([(f32::from(event.position.x)-origin[0])/scale,(f32::from(event.position.y)-origin[1])/scale], scale, window, cx)))
                .on_mouse_up(gpui::MouseButton::Right, cx.listener(|this, _, _, cx| this.right_released(cx)))
                .on_mouse_up_out(gpui::MouseButton::Right, cx.listener(|this, _, _, cx| this.right_released(cx))))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.drag.is_some() && !event.dragging() {
                    #[cfg(target_os = "windows")]
                    this.stop_spanning(cx);
                    this.drag = None;
                    this.crop_grip = None;
                    this.pen_trace.clear();
                    this.pen_limit_hit=false;
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.tool == Tool::Select && this.drag.is_some() && event.dragging() {
                    this.end = [f32::from(event.position.x)-origin[0],f32::from(event.position.y)-origin[1]];
                    cx.notify();
                }
                if this.tool.freehand() && this.drag.is_some() && event.dragging(){
                    let position=[f32::from(event.position.x)-origin[0],f32::from(event.position.y)-origin[1]];
                    if this.sample_pen(pen_point(position,scale,[dimensions.0,dimensions.1]),false){cx.notify();}
                }
            }))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                this.finish_pen([f32::from(event.position.x)-origin[0],f32::from(event.position.y)-origin[1]],scale,[dimensions.0,dimensions.1],cx);
                this.finish_selection_drag([f32::from(event.position.x)-origin[0],f32::from(event.position.y)-origin[1]],scale,[dimensions.0,dimensions.1],cx);
            }))
            .on_mouse_up_out(gpui::MouseButton::Left,cx.listener(move|this,event:&gpui::MouseUpEvent,_,cx|this.finish_pen([f32::from(event.position.x)-origin[0],f32::from(event.position.y)-origin[1]],scale,[dimensions.0,dimensions.1],cx)))
            .when(!(in_overlay && moving), |view| view.child(gpui::deferred(
                div()
                    .on_children_prepainted(move |children, _, cx| {
                        // The notice floats; only the two rows reserve space.
                        let rows = &children[..children.len().min(2)];
                        let top = rows.iter().map(|b| f32::from(b.top())).fold(f32::INFINITY, f32::min);
                        let bottom = rows.iter().map(|b| f32::from(b.bottom())).fold(0.0, f32::max);
                        let height = bottom - top + toolbar_space;
                        if height.is_finite() && (measured_toolbar.get() - height).abs() > 0.5 {
                            measured_toolbar.set(height);
                            let owner = toolbar_owner.clone();
                            cx.defer(move |cx| { owner.update(cx, |_, cx| cx.notify()).ok(); });
                        }
                    })
                    .id("editor-toolbar")
                    .absolute()
                    .left(px(toolbar_margin))
                    .right(px(toolbar_margin))
                    .when(!self.toolbar_bottom, |view| view.top(px(titlebar_h + toolbar_margin)))
                    .when(self.toolbar_bottom, |view| view.bottom(px(TOOLBAR_MARGIN)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .when(in_overlay, |view| view.gap(px(6.)))
                    .child(self.render_tools(cx).occlude())
                    .child(self.render_options(view_state, cx).occlude())
                    .children(self.color_picker.as_ref().map(|(picker, _)| {
                        toolbar::pill(cx)
                            .when(!in_overlay, |view| view.mt_2())
                            .w(px(240.))
                            .p_2()
                            .occlude().child(
                            div().w_full().child(picker.clone()),
                        )
                    }))
                    .children(self.render_font_picker(cx).map(|picker| {
                        picker.when(!in_overlay, |view| view.mt_2()).occlude()
                    }))
                    .children(self.notice().map(|notice| {
                        crate::selection::chip(cx)
                            .id("editor-notice")
                            .when(!in_overlay, |view| view.mt_2())
                            .py_1().child(tr(notice))
                    })),
            )))
            .when(in_overlay && !moving && !picking && self.text_draft.is_none(), |view| {
                let area = self.edits.crop.unwrap_or(whole);
                let right = (origin[0] + (area.x + area.width) as f32 * scale)
                    .clamp(ACTIONS_WIDTH.min(layout[0]), layout[0] - 8.0_f32.min(layout[0]));
                let bottom = origin[1] + (area.y + area.height) as f32 * scale;
                let (first, last) = if self.toolbar_bottom {
                    (8.0, layout[1] - toolbar_height - ACTIONS_HEIGHT)
                } else {
                    (toolbar_height, layout[1] - ACTIONS_HEIGHT - 8.0)
                };
                view.child(gpui::deferred(
                    self.render_direct_actions(cx)
                        .id("editor-actions")
                        .occlude()
                        .absolute()
                        .right(px(layout[0] - right))
                        .top(px((bottom + 8.0).min(last).max(first))),
                ))
            })
            .children(self.text_draft.as_ref().map(|draft| draft.position).and_then(|position| {
                let entry = self.render_text_entry(cx)?;
                let left = (origin[0] + position[0] as f32 * scale)
                    .min(layout[0] - TEXT_ENTRY_WIDTH - 8.0)
                    .max(8.0);
                let top = (origin[1] + position[1] as f32 * scale)
                    .min(layout[1] - TEXT_ENTRY_HEIGHT - 8.0)
                    .max(titlebar_h + 8.0);
                Some(gpui::deferred(entry.occlude().absolute().left(px(left)).top(px(top))).with_priority(1))
            }))
            .when(!in_overlay, |view| {
                view.child(self.render_footer(view_state, cx).absolute().left_0().right_0().bottom_0())
            })
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .right(px(inset))
                    .top(px(workspace_top))
                    .bottom(px(workspace_bottom))
                    .overflow_hidden()
                    .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| {
                        if this.drag.is_none() {
                            let delta = event.delta.pixel_delta(px(24.0));
                            if event.modifiers.secondary(cx) {
                                let steps = (f32::from(delta.y) / 72.0).clamp(-3.0, 3.0);
                                let next = (scale * 1.25_f32.powf(steps)).clamp(minimum, maximum);
                                // Keep the pixel under the pointer in place.
                                let pointer = [f32::from(event.position.x), f32::from(event.position.y)];
                                let pan = std::array::from_fn(|axis| {
                                    let center = origin[axis] + size[axis] / 2.0;
                                    this.pan[axis] + (pointer[axis] - center) * (1.0 - next / scale)
                                });
                                this.set_zoom(Some(next), scale, cx);
                                this.pan = pan;
                                return;
                            }
                            // At its usual size the image has nowhere to scroll to.
                            if picking && this.zoom.is_none() {
                                if delta.y != px(0.) {
                                    crate::selection::zoom_magnifier(delta.y > px(0.));
                                    cx.notify();
                                }
                                return;
                            }
                            if event.modifiers.shift {
                                this.pan[0] += f32::from(delta.y) + f32::from(delta.x);
                            } else {
                                this.pan[0] += f32::from(delta.x);
                                this.pan[1] += f32::from(delta.y);
                            }
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(px(origin[0] - inset))
                            .top(px(origin[1] - workspace_top))
                            .w(px(size[0]))
                            .h(px(size[1]))
                            .overflow_hidden()
                            .id("editor-image-area").test_support()
                            .cursor(cursor)
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                if !*hovered && this.drag.is_none() && this.pointer.take().is_some() {
                                    cx.notify();
                                }
                            }))
                            .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                                if this.tool != Tool::Crop { return; }
                                if picking && this.pointer != Some(event.position) {
                                    this.pointer = Some(event.position);
                                    cx.notify();
                                }
                                let at = [
                                    (f32::from(event.position.x) - origin[0]) / scale,
                                    (f32::from(event.position.y) - origin[1]) / scale,
                                ];
                                let grip = this.edits.crop.and_then(|area| {
                                    crate::selection::grip_at(area, at, GRIP_REACH / scale)
                                });
                                if this.hovered_grip != grip {
                                    this.hovered_grip = grip;
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                    if this.text_draft.is_some() || this.text_loading {return;}
                                    if this.tool.freehand() {this.begin_pen([f32::from(event.position.x)-origin[0],f32::from(event.position.y)-origin[1]],scale,[dimensions.0,dimensions.1],cx);return;}
                                    if this.tool==Tool::Line {this.pen_limit_hit=false;}
                                    if this.tool == Tool::Sticker {
                                        let at = [f32::from(event.position.x) - origin[0], f32::from(event.position.y) - origin[1]];
                                        this.place_sticker(pen_point(at, scale, [dimensions.0, dimensions.1]), cx);
                                        return;
                                    }
                                    if this.tool==Tool::Number {let position=[((f32::from(event.position.x)-origin[0])/scale).floor().max(0.0) as u32,((f32::from(event.position.y)-origin[1])/scale).floor().max(0.0) as u32];this.begin_number(position,window,cx);return;}
                                    if this.tool==Tool::Text {let position=[((f32::from(event.position.x)-origin[0])/scale).floor().max(0.0) as u32,((f32::from(event.position.y)-origin[1])/scale).floor().max(0.0) as u32];this.begin_text(position,None,None,window,cx);
                                        // The click must not move focus from the new entry back to the image.
                                        window.prevent_default();return;}
                                    if this.tool == Tool::Pixelate && this.pixelation.is_none() { return; }
                                    if this.tool == Tool::Blur && this.blur.is_none() { return; }
                                    if this.tool == Tool::Select {
                                        let position = [
                                            f32::from(event.position.x) - origin[0],
                                            f32::from(event.position.y) - origin[1],
                                        ];
                                        this.resize_handle = this.selected.and_then(|selected| this.edits.handle_at(selected, position.map(|v| v / scale), 7.0 / scale));
                                        if this.resize_handle.is_none() {
                                            this.selected = this.edits.pick(position.map(|v| v / scale), 5.0 / scale);
                                        }
                                        this.drag = this.selected.map(|_| position);
                                        this.end = position;
                                        cx.notify();
                                        return;
                                    }
                                    if this.tool == Tool::Crop
                                        || this.edits.marks()
                                            < 100
                                    {
                                        let position = [
                                            f32::from(event.position.x) - origin[0],
                                            f32::from(event.position.y) - origin[1],
                                        ];
                                        this.crop_grip = this.edits.crop.filter(|_| this.tool == Tool::Crop).and_then(|area| {
                                            crate::selection::grip_at(area, position.map(|v| v / scale), GRIP_REACH / scale)
                                        });
                                        if in_overlay && event.click_count >= 2 && this.crop_grip.is_some() {
                                            this.crop_grip = None;
                                            this.confirm(cx);
                                            return;
                                        }
                                        this.pointer = Some(event.position);
                                        this.carrying = false;
                                        this.drag = Some(position);
                                        this.color_picker = None;
                                        this.font_picker = None;
                                        this.press = crate::selection::Press::new();
                                        this.end = position;
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_mouse_move(cx.listener(
                                move |this, event: &gpui::MouseMoveEvent, _, cx| {
                                    if this.tool != Tool::Select && !this.tool.freehand() && this.drag.is_some() {
                                        if event.dragging() {
                                            let end = [
                                                f32::from(event.position.x) - origin[0],
                                                f32::from(event.position.y) - origin[1],
                                            ];
                                            if this.carrying {
                                                this.drag = this.drag.map(|start| crate::selection::carry(start, this.end, end, size));
                                            }
                                            this.end = end;
                                            this.press.moved();
                                        } else {
                                            this.drag = None;
                                        }
                                        cx.notify();
                                    }
                                },
                            ))
                            .on_mouse_up(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                                    if this.tool == Tool::Select || this.tool.freehand() { return; }
                                    if let Some(start) = this.drag.take() {
                                        let end = [
                                            f32::from(event.position.x) - origin[0],
                                            f32::from(event.position.y) - origin[1],
                                        ];
                                        if this.tool == Tool::Line {
                                            if let Some(mut line)=line_from_drag(start,end,size,[dimensions.0,dimensions.1],this.frame_color,this.stroke_width,event.modifiers.shift) {line.style = this.mark_style;this.pen_limit_hit = !this.edits.add_pen(line);}
                                        } else if this.tool == Tool::Arrow {
                                            if let Some(mut arrow) = ArrowAnnotation::from_drag_constrained(
                                                start,
                                                end,
                                                size,
                                                [dimensions.0, dimensions.1],
                                                this.frame_color,
                                                event.modifiers.shift,
                                            ) {
                                                arrow.width = this.stroke_width;
                                                arrow.style = this.mark_style;
                                                this.edits.add_arrow(arrow);
                                            }
                                        } else if this.tool == Tool::Balloon {
                                            this.begin_balloon(start, end, scale, window, cx);
                                        } else if this.tool == Tool::Crop {
                                            this.finish_crop(start, end, scale, event.modifiers, cx);
                                        } else if let Some(region) = PixelRegion::from_drag_constrained(
                                            start,
                                            end,
                                            size,
                                            [dimensions.0, dimensions.1],
                                            event.modifiers.shift,
                                        ) {
                                            if this.tool == Tool::Pixelate {
                                                if this.pixelation.is_some() { this.edits.add_pixelation(region); }
                                            } else if this.tool == Tool::Blur {
                                                if this.blur.is_some() { this.edits.add_blur(region); }
                                            } else if this.tool == Tool::Cut {
                                                this.edits.add_cut(Cut::dragged(region, [dimensions.0, dimensions.1]));
                                            } else if this.tool == Tool::Copy {
                                                let copy = Selected::Lens(this.edits.lenses.len());
                                                this.edits.add_lens(LensAnnotation::copy(region, [dimensions.0, dimensions.1]));
                                                // It is moved to its place next.
                                                this.select_tool(Tool::Select, cx);
                                                this.selected = Some(copy);
                                            } else if this.tool == Tool::Lens {
                                                this.edits.add_lens(this.lens(region));
                                            } else if this.tool == Tool::Frame {
                                                this.edits.add_frame(FrameAnnotation {
    style: this.mark_style,
    filled: this.shape_filled,
    width: this.stroke_width,
                                                    area: region,
                                                    color: this.frame_color,
                                                });
                                            } else if matches!(this.tool, Tool::Highlight | Tool::Spotlight) {
                                                this.edits.add_highlight(HighlightAnnotation {
                                                    outside: this.tool == Tool::Spotlight,
                                                    area: region,
                                                    color: if this.tool == Tool::Spotlight { this.spotlight_color } else { this.frame_color },
                                                    opacity: if this.tool == Tool::Spotlight { this.spotlight_opacity } else { this.highlight_opacity },
                                                });
                                            } else {
                                                if this.tool == Tool::Ellipse {
                                                    this.edits.add_ellipse(FrameAnnotation {
    style: this.mark_style,
    filled: this.shape_filled,
    width: this.stroke_width,
                                                        area: region,
                                                        color: this.frame_color,
                                                    });
                                                } else {
                                                    this.edits.add(region);
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(
                                img(self.render_image.clone())
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full(),
                            )
                            .child(
                                gpui::canvas(|_,_,_| (),move |bounds,_,window,_| {
                                    for (render,areas) in [(&blur_render,&blur_preview),(&pixelation_render,&pixelation_preview)] {
                                      if let Some(render) = render {
                                        for area in areas {
                                            let clip = gpui::Bounds { origin: bounds.origin + gpui::point(px(area.x as f32*scale),px(area.y as f32*scale)), size:gpui::size(px(area.width as f32*scale),px(area.height as f32*scale)) };
                                            window.paint_quad(gpui::fill(clip,rgb(theme.background)));
                                            window.with_content_mask(Some(gpui::ContentMask { bounds:clip }), |window| {
                                                window.paint_image(bounds,bounds,Default::default(),render.clone(),0,false).ok();
                                            });
                                        }
                                      }
                                    }
                                }).absolute().top_0().left_0().size_full()
                            )
                            .child(gpui::canvas(|_,_,_| (),move|bounds,_,window,_| {
                                let map=|point:[f32;2]|gpui::point(bounds.origin.x+px(point[0]*scale),bounds.origin.y+px(point[1]*scale));
                                let rect=|area:PixelRegion|gpui::Bounds{origin:map([area.x as f32,area.y as f32]),size:gpui::size(px(area.width as f32*scale),px(area.height as f32*scale))};
                                for item in &paint_order {
                                    match *item {
                                        Selected::Pen(i)=>{let pen=&pen_preview[i];if pen.points.len()==1{let p=pen.positions().next().unwrap();let width=f32::from(pen.width);window.paint_quad(gpui::fill(gpui::Bounds{origin:map([p[0]-width/2.0,p[1]-width/2.0]),size:gpui::size(px(width*scale),px(width*scale))},rgb(pen.color)));}else if let Some((color,distance))=pen.style.shadow(pen.width) && let Some(path)=pen_path(pen,bounds.origin+gpui::point(px(distance*scale),px(distance*scale)),scale){window.paint_path(path,rgba(color));}
                                            if let Some(path)=pen_path(pen,bounds.origin,scale){window.paint_path(path,rgb(pen.color));}}
                                        Selected::Highlight(i)=>{let highlight=highlight_preview[i];for area in highlight.segments(PixelRegion{x:0,y:0,width:dimensions.0,height:dimensions.1}){if area.width>0 && area.height>0 {window.paint_quad(gpui::fill(rect(area),rgba((highlight.color<<8)|u32::from(highlight.opacity))));}}}
                                        Selected::Frame(i)=>{let frame=frame_preview[i];if !frame.plain(){paint_mark(&frame.frame_paths(),frame.color,frame.style.shadow(frame.width),bounds.origin,scale,window);continue;}for area in frame.segments(){if area.width>0 && area.height>0 {window.paint_quad(gpui::fill(rect(area),rgb(frame.color)));}}}
                                        Selected::Arrow(i)=>{let arrow=arrow_preview[i];paint_mark(&arrow.paths(),arrow.color,arrow.style.shadow(arrow.width),bounds.origin,scale,window);}
                                        Selected::Ellipse(i)=>{let ellipse=ellipse_preview[i];paint_mark(&ellipse.ellipse_paths(),ellipse.color,ellipse.style.shadow(ellipse.width),bounds.origin,scale,window);}
                                        Selected::Text(i)=>{let text=&text_preview[i];if let Some(balloon)=text.balloon(){paint_balloon(&balloon,bounds.origin,scale,window);}let area=rect(text.area);window.paint_image(area,area,Default::default(),text.asset.preview.clone(),0,false).ok();}
                                        Selected::Lens(i) => {
                                            let lens = lens_preview[i];
                                            let [place, border] = lens.frames();
                                            for area in place.segments().into_iter().filter(|area| area.width > 0 && area.height > 0) {
                                                window.paint_quad(gpui::fill(rect(area), rgb(lens.color)));
                                            }
                                            underlay.paint_detail(lens.source, rect(lens.area), window);
                                            for area in border.segments().into_iter().filter(|area| area.width > 0 && area.height > 0) {
                                                window.paint_quad(gpui::fill(rect(area), rgb(lens.color)));
                                            }
                                        }
                                        Selected::Picture(i) => {
                                            let picture = &picture_preview[i];
                                            let area = rect(picture.area);
                                            window.paint_image(area, area, Default::default(), picture.asset.preview.clone(), 0, false).ok();
                                        }
                                        _=>{}
                                    }
                                }
                                if let Some(balloon) = &balloon_preview {
                                    paint_balloon(balloon, bounds.origin, scale, window);
                                }
                            }).absolute().top_0().left_0().size_full())
                            .children(preview.into_iter().map(move |region| {
                                div()
                                    .absolute()
                                    .left(px(region.x as f32 * scale))
                                    .top(px(region.y as f32 * scale))
                                    .w(px(region.width as f32 * scale))
                                    .h(px(region.height as f32 * scale))
                                    .bg(rgb(0x000000))
                            }))
                            .children((!cut_preview.is_empty()).then(|| {
                                gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                                    for cut in &cut_preview {
                                        let at = |value: u32| px(value as f32 * scale);
                                        let origin = bounds.origin + gpui::point(at(cut.area.x), at(cut.area.y));
                                        let size = gpui::size(at(cut.area.width), at(cut.area.height));
                                        paint_cut(*cut, gpui::Bounds { origin, size }, window);
                                    }
                                })
                                .absolute().top_0().left_0().size_full()
                            }))
                            // The pointer is on the toolbar or not here yet: the overlay stays visible.
                            .when(picking && outlined.is_none(), |view| {
                                view.child(div().absolute().top_0().left_0().size_full().bg(rgba(crate::selection::DIM)))
                            })
                            .children(outlined.map(|area| {
                                gpui::canvas(|_, _, _| (), move |bounds, _, window, cx| {
                                    crate::selection::paint_area(window, cx, bounds, area, scale, adjustable, spans);
                                })
                                .absolute().top_0().left_0().size_full()
                            }))
                            .children(selected_bounds.map(move |area| {
                                div()
                                    .absolute()
                                    .left(px(area.x as f32 * scale))
                                    .top(px(area.y as f32 * scale))
                                    .w(px((area.width as f32 * scale).max(2.0)))
                                    .h(px((area.height as f32 * scale).max(2.0)))
                                    .border_1()
                                    .border_color(rgb(theme.accent))
                            }))
                            .children(resize_handles.into_iter().map(move |(_, position)| {
                                div().absolute()
                                    .left(px(position[0]*scale-4.0))
                                    .top(px(position[1]*scale-4.0))
                                    .w(px(8.0)).h(px(8.0))
                                    .bg(rgb(theme.accent))
                                    .border_1().border_color(rgb(theme.background))
                            })),
                    ),
            )
            .children(outlined.filter(|_| self.tool == Tool::Crop).map(|area| {
                #[cfg(target_os = "windows")]
                let area = self.spanning.map_or(area, |[width, height]| PixelRegion { width, height, ..area });
                crate::selection::size_label(area, gpui::point(px(origin[0]), px(origin[1])), scale, viewport, cx)
            }))
            .children(self.watch_other_displays(origin, scale, cx))
            .children(self.pointer.filter(|_| picking).map(|pointer| {
                let at = [
                    (f32::from(pointer.x) - origin[0]) / scale,
                    (f32::from(pointer.y) - origin[1]) / scale,
                ];
                crate::selection::magnifier(&self.source, pointer, at, viewport, cx)
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orientation_fixture(width: u32, height: u32) -> CapturedImage {
        CapturedImage {
            desktop_layout: None,
            width,
            height,
            display_id: "fixture".into(),
            window_id: None,
            png_path: "unused.png".into(),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
            pixels: Arc::new(image::RgbaImage::from_fn(width, height, |x, y| {
                image::Rgba([x as u8, y as u8, (x + y) as u8, (x * 30 + y * 10) as u8])
            })),
        }
    }

    #[test]
    fn desktop_layout_survives_only_the_original_orientation_fast_path() {
        let mut original = orientation_fixture(4, 3);
        original.display_id = "desktop".into();
        let logical = app_core::MacLogicalRect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 3.0,
        };
        let proof = app_core::MacDisplayProof {
            id: 1,
            uuid: "00000000-0000-0000-0000-000000000001".into(),
            logical,
            pixel_width: 4,
            pixel_height: 3,
            rotation: 0.0,
        };
        let coordinates =
            app_core::MacDisplayCoordinates::from_filter(proof, logical, logical, 1.0).unwrap();
        let layout = Arc::new(app_core::MacDesktopLayout::new(&[coordinates]).unwrap());
        original.desktop_layout = Some(layout.clone());
        let unchanged = oriented_source(&original, BaseOrientation::default(), || false).unwrap();
        assert!(Arc::ptr_eq(&unchanged.pixels, &original.pixels));
        assert!(Arc::ptr_eq(
            unchanged.desktop_layout.as_ref().unwrap(),
            &layout
        ));
        for orientation in [
            BaseOrientation::default().rotate(),
            BaseOrientation::default().flip(false),
            BaseOrientation::default().flip(true),
        ] {
            let changed = oriented_source(&original, orientation, || false).unwrap();
            assert!(changed.display_geometry.is_none());
            assert!(changed.desktop_layout.is_none());
            assert!(!Arc::ptr_eq(&changed.pixels, &original.pixels));
        }
        assert!(Arc::ptr_eq(
            original.desktop_layout.as_ref().unwrap(),
            &layout
        ));
    }

    #[test]
    fn base_orientation_composition_preserves_pixels_and_metadata_history() {
        for (width, height) in [(3, 2), (1, 4), (4, 1), (1, 1)] {
            let original = orientation_fixture(width, height);
            for turns in 0..4 {
                for mirrored in [false, true] {
                    let orientation = BaseOrientation { turns, mirrored };
                    let actual = oriented_source(&original, orientation, || false).unwrap();
                    let mut expected = match turns {
                        0 => original.pixels.as_ref().clone(),
                        1 => image::imageops::rotate90(&*original.pixels),
                        2 => image::imageops::rotate180(&*original.pixels),
                        _ => image::imageops::rotate270(&*original.pixels),
                    };
                    if mirrored {
                        image::imageops::flip_horizontal_in_place(&mut expected);
                    }
                    assert_eq!(&*actual.pixels, &expected);
                    assert_eq!((actual.width, actual.height), expected.dimensions());
                    assert_eq!(
                        &*oriented_source(&original, orientation.rotate(), || false)
                            .unwrap()
                            .pixels,
                        &image::imageops::rotate90(&expected)
                    );
                    assert_eq!(
                        &*oriented_source(&original, orientation.flip(false), || false)
                            .unwrap()
                            .pixels,
                        &image::imageops::flip_horizontal(&expected)
                    );
                    assert_eq!(
                        &*oriented_source(&original, orientation.flip(true), || false)
                            .unwrap()
                            .pixels,
                        &image::imageops::flip_vertical(&expected)
                    );
                    for target_turns in 0..4 {
                        for target_mirrored in [false, true] {
                            let target = BaseOrientation {
                                turns: target_turns,
                                mirrored: target_mirrored,
                            };
                            let actual =
                                oriented_source(&actual, target.relative_to(orientation), || false)
                                    .unwrap();
                            let expected = oriented_source(&original, target, || false).unwrap();
                            assert_eq!(&*actual.pixels, &*expected.pixels);
                        }
                    }
                }
            }
            let unchanged =
                oriented_source(&original, BaseOrientation::default(), || false).unwrap();
            assert!(Arc::ptr_eq(&unchanged.pixels, &original.pixels));
            assert!(
                oriented_source(&original, BaseOrientation::default().rotate(), || true).is_err()
            );
            let calls = std::cell::Cell::new(0);
            assert!(
                oriented_source(&original, BaseOrientation::default().rotate(), || {
                    calls.set(calls.get() + 1);
                    calls.get() > 1
                })
                .is_err()
            );
        }
        let mut edits = RectEdits::default();
        edits.checkpoint();
        edits.orientation = edits.orientation.rotate();
        edits.undo();
        assert_eq!(edits.orientation, BaseOrientation::default());
        edits.redo();
        assert_eq!(edits.orientation.turns, 1);
        edits.reset();
        assert_eq!(edits.orientation, BaseOrientation::default());
    }

    #[gpui::test]
    fn a_window_keeps_tools_and_outputs_in_a_bar_above_the_image(cx: &mut gpui::TestAppContext) {
        use crate::ui::test::TestWindowExt as _;
        use crate::window::OpenKitWindow as _;
        let source = orientation_fixture(300, 200);
        let handle = cx.update(|cx| {
            cx.open_kit_window(crate::window::app_window_options("Edit a copy"), |window, cx| {
                let owner = cx.new(|cx| CaptureWorkspace::isolated_ui(window, cx));
                cx.new(|cx| {
                    RedactionEditor::new(
                        source.clone(),
                        crate::render_frame(&source),
                        owner.downgrade(),
                        EditorOrigin::Image,
                        false,
                        window,
                        cx,
                    )
                })
            })
            .unwrap()
        });
        for (width, height) in [(1060., 760.), (760., 400.)] {
            cx.simulate_window_resize(handle.into(), gpui::size(px(width), px(height)));
            // The first frame measures the rows, the next one makes room for them.
            for _ in 0..2 {
                cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
                cx.run_until_parked();
            }
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let bounds = |id: &'static str| window.find(id).bounds();
                let (tool, copy) = (bounds("tool-arrow"), bounds("export-copy-only"));
                assert!(copy.right() <= px(width) && copy.right() > px(width - 30.));
                assert!(copy.left() > bounds("export-upload").right());
                assert!(tool.right() < bounds("export-upload").left());
                let image = bounds("editor-image-area");
                assert!(copy.bottom() < image.top(), "{copy:?} {image:?}");
                assert!(image.bottom() <= bounds("zoom-fit").top());
                assert!(bounds("zoom-fit").bottom() <= px(height));
            })
            .unwrap();
        }
    }

    #[gpui::test]
    fn base_orientation_ui_round_trips_and_keeps_annotations_in_source_coordinates(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::window::OpenKitWindow as _;
        use crate::ui::test::TestWindowExt as _;
        let original = orientation_fixture(3, 2);
        let handle = cx.update(|cx| {
            cx.open_kit_window(
                crate::window::app_window_options("Edit a copy"),
                |window, cx| {
                    let owner = cx.new(|cx| CaptureWorkspace::isolated_ui(window, cx));
                    cx.new(|cx| {
                        RedactionEditor::new(
                            original.clone(),
                            crate::render_frame(&original),
                            owner.downgrade(),
                            EditorOrigin::Image,
                            false,
                            window,
                            cx,
                        )
                    })
                },
            )
            .unwrap()
        });
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("title-bar");
            window.click("rotate-image", cx);
        })
        .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert_eq!((this.source.width, this.source.height), (2, 3));
                assert!(!this.orientation_loading && this.orientation_error.is_none());
                assert_eq!(
                    &*this.source.pixels,
                    &image::imageops::rotate90(&*original.pixels)
                );
            })
            .unwrap();
        for (id, dimensions) in [("redaction-undo", (3, 2)), ("redaction-redo", (2, 3))] {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
            handle
                .update(cx, |this, _, _| {
                    assert_eq!((this.source.width, this.source.height), dimensions)
                })
                .unwrap();
        }
        let mut expected = image::imageops::rotate90(&*original.pixels);
        for (id, vertical) in [
            ("flip-image-horizontal", false),
            ("flip-image-vertical", true),
        ] {
            expected = if vertical {
                image::imageops::flip_vertical(&expected)
            } else {
                image::imageops::flip_horizontal(&expected)
            };
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
            handle
                .update(cx, |this, _, _| assert_eq!(&*this.source.pixels, &expected))
                .unwrap();
        }
        handle
            .update(cx, |this, _, _| {
                this.edits.add(PixelRegion {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                });
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("rotate-image").disabled(), Some(true));
        })
        .unwrap();
        handle
            .update(cx, |this, _, _| {
                let result = app_core::render_ordered_snapshot(
                    &this.source,
                    &this.edits.regions,
                    None,
                    &[],
                    &[],
                    None,
                    &[],
                )
                .unwrap();
                assert_eq!(result.pixels.dimensions(), (2, 3));
                assert_eq!(result.pixels.get_pixel(0, 0).0, [0, 0, 0, 255]);
                assert_eq!(
                    result.pixels.get_pixel(1, 2),
                    this.source.pixels.get_pixel(1, 2)
                );
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("redaction-reset", cx);
        })
        .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert_eq!(&*this.source.pixels, &*original.pixels);
                assert_eq!(this.source.pixels.dimensions(), (3, 2));
                assert!(this.edits.past.is_empty() && this.edits.regions.is_empty());
            })
            .unwrap();
    }

    #[gpui::test]
    fn frozen_selection_takes_windows_and_stays_adjustable(cx: &mut gpui::TestAppContext) {
        use crate::window::OpenKitWindow as _;
        use crate::ui::test::TestWindowExt as _;
        use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
        let mut source = orientation_fixture(400, 300);
        source.display_geometry = Some(app_core::DisplayGeometry {
            x: 0,
            y: 0,
            width: 400,
            height: 300,
            scale_factor: 1.,
            rotation: 0.,
            mac_coordinates: None,
        });
        let handle = cx.update(|cx| {
            super::bind_keys(cx);
            cx.open_kit_window(
                crate::window::app_window_options("Edit a copy"),
                |window, cx| {
                    let owner = cx.new(|cx| CaptureWorkspace::isolated_ui(window, cx));
                    cx.new(|cx| {
                        RedactionEditor::new(
                            source.clone(),
                            crate::render_frame(&source),
                            owner.downgrade(),
                            EditorOrigin::Overlay(OverlaySession {
                                generation: (0, 0),
                                profile: CaptureOutputProfile::default(),
                                instant: false,
                                lead: true,
                            }),
                            false,
                            window,
                            cx,
                        )
                    })
                },
            )
            .unwrap()
        });
        let windows = [app_core::WindowInfo {
            id: "window".into(),
            pid: 1,
            title: "Report".into(),
            app_name: "Writer".into(),
            x: 100,
            y: 120,
            width: 200,
            height: 100,
            is_minimized: false,
        }];
        handle
            .update(cx, |this, _, cx| this.set_pick_targets(&windows, None, cx))
            .unwrap();
        // Drag between two source positions; equal positions are a click.
        let drag = |cx: &mut gpui::TestAppContext, from: [f32; 2], to: [f32; 2]| {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let viewport = window.viewport_size();
                let scale = (f32::from(viewport.width) / 400.).min(f32::from(viewport.height) / 300.);
                let at = |source: [f32; 2]| {
                    gpui::point(
                        px((f32::from(viewport.width) - 400. * scale) / 2. + source[0] * scale),
                        px((f32::from(viewport.height) - 300. * scale) / 2. + source[1] * scale),
                    )
                };
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at(from),
                        ..Default::default()
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: at(from),
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                window.render_frame(cx);
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at(to),
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    }),
                    cx,
                );
                window.render_frame(cx);
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: at(to),
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                window.render_frame(cx);
            })
            .unwrap();
        };
        let crop = |cx: &mut gpui::TestAppContext| {
            handle
                .update(cx, |this, _, _| {
                    this.edits.crop.map(|a| [a.x, a.y, a.width, a.height])
                })
                .unwrap()
        };
        drag(cx, [150., 150.], [150., 150.]);
        assert_eq!(crop(cx), Some([100, 120, 200, 100]), "click takes the window");
        drag(cx, [300., 220.], [340., 250.]);
        assert_eq!(crop(cx), Some([100, 120, 240, 130]), "corner resizes");
        drag(cx, [200., 180.], [220., 190.]);
        assert_eq!(crop(cx), Some([120, 130, 240, 130]), "inside moves");
        cx.update_window(handle.into(), |_, window, cx| window.click("redaction-undo", cx))
            .unwrap();
        assert_eq!(crop(cx), Some([100, 120, 240, 130]));
        // Other tools keep the area and draw into it.
        cx.update_window(handle.into(), |_, window, cx| {
            window.click("tool-frame", cx);
            window.render_frame(cx);
        })
        .unwrap();
        drag(cx, [150., 150.], [250., 200.]);
        handle
            .update(cx, |this, _, _| assert_eq!(this.edits.frames.len(), 1))
            .unwrap();
        assert_eq!(crop(cx), Some([100, 120, 240, 130]));
        // The row below offers the other shape, and the toolbar remembers it.
        cx.update_window(handle.into(), |_, window, cx| {
            assert!(window.try_find("tool-ellipse").is_none());
            window.click(("tool-kind", Tool::Ellipse as usize), cx);
            window.render_frame(cx);
            window.click("tool-text", cx);
            window.render_frame(cx);
            assert!(window.try_find("tool-frame").is_none());
            window.click("tool-ellipse", cx);
            window.render_frame(cx);
            window.click("frame-custom", cx);
            window.render_frame(cx);
            window.click("color-hue", cx);
        })
        .unwrap();
        // An own color of a chosen mark is one step back, however long it was mixed.
        handle
            .update(cx, |this, _, cx| {
                assert_ne!(this.frame_color, 0xef4444);
                assert_eq!(this.tool, Tool::Ellipse);
                this.tool = Tool::Select;
                this.selected = Some(Selected::Frame(0));
                let steps = this.edits.past.len();
                this.use_color(0x123456, false, false, cx);
                this.use_color(0x123457, false, true, cx);
                assert_eq!(this.edits.past.len(), steps + 1);
                assert_eq!(this.edits.frames[0].color, 0x123457);
                this.tool = Tool::Ellipse;
                this.selected = None;
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_action(Box::new(CloseOverlay), cx);
        })
        .unwrap();
        handle
            .update(cx, |this, _, _| {
                assert!(this.color_picker.is_none(), "Escape closes the colors first");
                assert_eq!(this.edits.frames.len(), 1);
            })
            .unwrap();
        // Clearing the area keeps the marks.
        handle
            .update(cx, |this, window, cx| {
                this.select_tool(Tool::Crop, cx);
                this.clear_or_cancel([320., 230.], 1., window, cx);
                assert_eq!((this.edits.crop, this.edits.frames.len()), (None, 1));
            })
            .unwrap();
        drag(cx, [20., 150.], [20., 150.]);
        assert_eq!(crop(cx), Some([0, 0, 400, 300]), "empty desktop is the display");

        // Holding Space moves the area being drawn, releasing it resizes again.
        handle
            .update(cx, |this, _, cx| {
                this.edits.set_crop(None);
                cx.notify();
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let viewport = window.viewport_size();
            let scale = (f32::from(viewport.width) / 400.).min(f32::from(viewport.height) / 300.);
            let at = |x: f32, y: f32| {
                gpui::point(
                    px((f32::from(viewport.width) - 400. * scale) / 2. + x * scale),
                    px((f32::from(viewport.height) - 300. * scale) / 2. + y * scale),
                )
            };
            let button = MouseButton::Left;
            let space = gpui::Keystroke::parse("space").unwrap();
            let moved = |x, y| {
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: at(x, y),
                    pressed_button: Some(button),
                    ..Default::default()
                })
            };
            for event in [
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: at(100., 100.),
                    click_count: 1,
                    ..Default::default()
                }),
                moved(150., 140.),
                PlatformInput::KeyDown(gpui::KeyDownEvent {
                    keystroke: space.clone(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                moved(180., 160.),
                PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: space }),
                moved(200., 200.),
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: at(200., 200.),
                    click_count: 1,
                    ..Default::default()
                }),
            ] {
                window.dispatch_event(event, cx);
                window.render_frame(cx);
            }
        })
        .unwrap();
        assert_eq!(crop(cx), Some([130, 120, 70, 80]));
        // Arrow keys then place it exactly.
        cx.update_window(handle.into(), |_, window, cx| {
            window.press("right", cx);
            window.press("shift-up", cx);
        })
        .unwrap();
        assert_eq!(crop(cx), Some([131, 110, 70, 80]));
    }

    #[test]
    #[ignore = "short optimized 4K orientation comparison; synthetic pixels, no windows or clipboard"]
    fn base_orientation_4k_cost() {
        let original = orientation_fixture(3840, 2160);
        let mut reference = Vec::new();
        let mut cancellable = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            std::hint::black_box(image::imageops::rotate90(&*original.pixels));
            reference.push(started.elapsed());
            let started = std::time::Instant::now();
            std::hint::black_box(
                oriented_source(&original, BaseOrientation::default().rotate(), || false).unwrap(),
            );
            cancellable.push(started.elapsed());
        }
        reference.sort_unstable();
        cancellable.sort_unstable();
        eprintln!(
            "4K clockwise rotation median: imageops={:?}; cancellable worker={:?}; 5 warm samples; one 33177600-byte output; excludes render preparation/presentation",
            reference[2], cancellable[2]
        );
    }
    #[test]
    #[ignore = "short optimized endpoint metadata comparison; no windows, images or clipboard"]
    fn line_endpoint_preview_cost() {
        for line in [false, true] {
            let mut edits = RectEdits::default();
            let arrow = ArrowAnnotation::from_drag(
                [10.0, 20.0],
                [70.0, 20.0],
                [100.0, 100.0],
                [100, 100],
                0,
            )
            .unwrap();
            edits.add_arrow(arrow);
            edits.add_pen(
                app_core::PenAnnotation::from_trace(&[arrow.start, arrow.end], 0).unwrap(),
            );
            let selected = if line {
                Selected::Pen(0)
            } else {
                Selected::Arrow(0)
            };
            let handle = if line {
                ResizeHandle::StrokeEnd
            } else {
                ResizeHandle::ArrowEnd
            };
            let mut samples = Vec::new();
            for _ in 0..100 {
                let started = std::time::Instant::now();
                let mut preview = edits.current.clone();
                assert!(preview.resize(selected, handle, [10.0, 20.0], [100, 100]));
                std::hint::black_box(preview.handles(selected));
                samples.push(started.elapsed());
            }
            samples.sort_unstable();
            eprintln!(
                "Endpoint line={line}: metadata preview/handles p95={:?}",
                samples[94]
            );
        }
    }

    #[test]
    fn line_endpoints_edit_independently_with_preview_and_one_undo() {
        let mut edits = RectEdits::default();
        assert!(
            edits.add_pen(
                line_from_drag(
                    [10.0, 20.0],
                    [70.0, 20.0],
                    [100.0, 100.0],
                    [100, 100],
                    0xff0000,
                    6,
                    false
                )
                .unwrap()
            )
        );
        let selected = Selected::Pen(0);
        let asset = edits.pens[0].points.clone();
        let order = edits.order.clone();
        assert_eq!(
            edits.handles(selected),
            vec![
                (ResizeHandle::StrokeStart, [10.5, 20.5]),
                (ResizeHandle::StrokeEnd, [70.5, 20.5])
            ]
        );
        assert_eq!(
            edits.handle_at(selected, [70.5, 20.5], 1.0),
            Some(ResizeHandle::StrokeEnd)
        );
        let mut preview = edits.current.clone();
        assert!(preview.resize(selected, ResizeHandle::StrokeEnd, [10.0, 20.0], [100, 100]));
        assert_eq!(
            preview.pens[0].positions().collect::<Vec<_>>(),
            vec![[10.5, 20.5], [80.5, 40.5]]
        );
        assert!(Arc::ptr_eq(&asset, &edits.pens[0].points));
        let previous = edits.past.len();
        edits.transform_selected(
            selected,
            Some(ResizeHandle::StrokeEnd),
            [10.0, 20.0],
            [100, 100],
        );
        assert_eq!(edits.past.len(), previous + 1);
        assert_eq!(edits.order, order);
        assert_eq!((edits.pens[0].color, edits.pens[0].width), (0xff0000, 6));
        assert_eq!(
            edits.pens[0].positions().collect::<Vec<_>>(),
            preview.pens[0].positions().collect::<Vec<_>>()
        );
        edits.undo();
        assert!(Arc::ptr_eq(&asset, &edits.pens[0].points));
        edits.redo();
        let committed = edits.pens[0].points.clone();
        let before = edits.past.len();
        edits.transform_selected(
            selected,
            Some(ResizeHandle::StrokeEnd),
            [-70.0, -20.0],
            [100, 100],
        );
        assert_eq!(edits.past.len(), before);
        assert!(Arc::ptr_eq(&committed, &edits.pens[0].points));
        edits.transform_selected(
            selected,
            Some(ResizeHandle::StrokeStart),
            [-f32::MAX, f32::MAX],
            [100, 100],
        );
        assert_eq!(
            edits.pens[0].positions().collect::<Vec<_>>(),
            vec![[0.5, 99.5], [80.5, 40.5]]
        );
        assert!(!edits.current.resize(
            selected,
            ResizeHandle::StrokeEnd,
            [f32::NAN, 0.0],
            [100, 100]
        ));
        assert!(
            !edits
                .current
                .resize(selected, ResizeHandle::StrokeEnd, [1.0, 0.0], [0, 100])
        );
        let mut freehand = RectEdits::default();
        freehand.add_pen(
            app_core::PenAnnotation::from_trace(&[[10, 10], [20, 30], [40, 20]], 0).unwrap(),
        );
        assert_eq!(freehand.handles(Selected::Pen(0)).len(), 4);
    }

    #[test]
    #[ignore = "short optimized line/pen geometry comparison; no images, windows or clipboard"]
    fn line_preview_geometry_cost() {
        for line_tool in [false, true] {
            let mut samples = Vec::new();
            for _ in 0..100 {
                let started = std::time::Instant::now();
                let pen = if line_tool {
                    line_from_drag(
                        [80.0, 80.0],
                        [400.0, 200.0],
                        [3840.0, 2160.0],
                        [3840, 2160],
                        0xff0000,
                        3,
                        false,
                    )
                    .unwrap()
                } else {
                    app_core::PenAnnotation::from_trace(&[[80, 80], [400, 200]], 0xff0000).unwrap()
                };
                std::hint::black_box(pen_path(&pen, gpui::point(px(0.0), px(0.0)), 1.0).unwrap());
                samples.push(started.elapsed());
            }
            samples.sort_unstable();
            eprintln!(
                "Line tool={line_tool}: geometry/path p95={:?}; two shared source points, no image allocation",
                samples[94]
            );
        }
    }

    #[test]
    fn straight_lines_snap_export_and_share_selection_undo() {
        assert_eq!(Tool::shortcut("l"), Some(Tool::Line));
        let line = line_from_drag(
            [10.0, 20.0],
            [70.0, 23.0],
            [100.0, 100.0],
            [100, 100],
            0xff0000,
            3,
            true,
        )
        .unwrap();
        assert_eq!(
            line.positions().collect::<Vec<_>>(),
            vec![[10.5, 20.5], [70.5, 20.5]]
        );
        for (start, end) in [
            ([80.0, 90.0], [1.0, 4.0]),
            ([-20.0, 40.0], [150.0, 44.0]),
            ([22.0, 20.0], [25.0, 80.0]),
        ] {
            let snapped =
                line_from_drag(start, end, [100.0, 100.0], [100, 100], 0, 3, true).unwrap();
            let positions = snapped.positions().collect::<Vec<_>>();
            let dx = (positions[0][0] - positions[1][0]).abs();
            let dy = (positions[0][1] - positions[1][1]).abs();
            assert!(dx == 0.0 || dy == 0.0 || dx == dy);
            assert!(
                positions
                    .iter()
                    .flatten()
                    .all(|point| *point >= 0.0 && *point < 100.0)
            );
        }
        assert!(
            line_from_drag(
                [1.0, 1.0],
                [1.0, 1.0],
                [100.0, 100.0],
                [100, 100],
                0,
                3,
                false
            )
            .is_none()
        );
        let source = CapturedImage {
            desktop_layout: None,
            display_id: "test".into(),
            window_id: None,
            width: 100,
            height: 100,
            png_path: std::path::PathBuf::from("unused.png"),
            pixels: Arc::new(image::RgbaImage::from_pixel(
                100,
                100,
                image::Rgba([255, 255, 255, 255]),
            )),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let annotations = [app_core::DrawAnnotation::Pen(line.clone())];
        let output =
            app_core::render_ordered_snapshot(&source, &[], None, &annotations, &[], None, &[])
                .unwrap();
        assert_eq!(output.pixels.get_pixel(40, 20).0, [255, 0, 0, 255]);
        assert_eq!(output.pixels.get_pixel(68, 17).0, [255, 255, 255, 255]);
        let sanitized = app_core::render_ordered_snapshot(
            &source,
            &[PixelRegion {
                x: 35,
                y: 15,
                width: 10,
                height: 10,
            }],
            None,
            &annotations,
            &[],
            None,
            &[],
        )
        .unwrap();
        assert_eq!(sanitized.pixels.get_pixel(40, 20).0, [0, 0, 0, 255]);
        assert_eq!(source.pixels.get_pixel(40, 20).0, [255, 255, 255, 255]);
        let mut edits = RectEdits::default();
        let points = line.points.clone();
        assert!(edits.add_pen(line));
        let selected = Selected::Pen(0);
        assert_eq!(edits.pick([40.0, 20.0], 0.5), Some(selected));
        edits.set_color(selected, 0, false);
        edits.undo();
        assert_eq!(edits.color(selected), Some(0xff0000));
        edits.set_stroke_width(selected, 12);
        edits.undo();
        assert_eq!(edits.stroke_width(selected), Some(3));
        let copy = edits.duplicate(selected, [100, 100]).unwrap();
        assert_eq!(edits.pen_points(), 4);
        assert!(Arc::ptr_eq(&points, &edits.pens[1].points));
        edits.delete_selected(copy);
        edits.undo();
        assert_eq!(edits.pens.len(), 2);
        for _ in 2..100 {
            let line = edits.pens[0].clone();
            assert!(edits.add_pen(line));
        }
        assert!(!edits.add_pen(edits.pens[0].clone()));
    }
    #[test]
    fn text_styles_follow_assets_through_undo_duplication_and_transforms() {
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 20,
            height: 10,
        };
        let regular = caption_fixture("Style", area);
        let styled = Caption {
            balloon: None,
            area,
            asset: Arc::new(TextAsset {
                font: None,
                bold: true,
                italic: true,
                text: regular.asset.text.clone(),
                font_size: regular.asset.font_size,
                stamp: regular.asset.stamp.clone(),
                preview: regular.asset.preview.clone(),
            }),
        };
        let mut edits = RectEdits::default();
        assert!(edits.set_text(regular.clone(), None));
        assert!(edits.set_text(styled.clone(), Some(0)));
        edits.undo();
        assert!(!edits.texts[0].asset.bold && !edits.texts[0].asset.italic);
        assert!(Arc::ptr_eq(&edits.texts[0].asset, &regular.asset));
        edits.redo();
        assert!(edits.texts[0].asset.bold && edits.texts[0].asset.italic);
        assert!(Arc::ptr_eq(&edits.texts[0].asset, &styled.asset));
        let copy = edits.duplicate(Selected::Text(0), [100, 100]).unwrap();
        let Selected::Text(index) = copy else {
            panic!("Styled text changed annotation type");
        };
        assert!(Arc::ptr_eq(&edits.texts[index].asset, &styled.asset));
        edits.transform_selected(
            copy,
            Some(ResizeHandle::Corner([true, true])),
            [10.0, 5.0],
            [100, 100],
        );
        assert!(edits.texts[index].asset.bold && edits.texts[index].asset.italic);
        assert!(Arc::ptr_eq(
            &edits.texts[index].asset.stamp.mask,
            &styled.asset.stamp.mask
        ));
        assert_eq!(edits.texts[index].asset.bytes(), regular.asset.bytes());
    }
    /// All of it on a frozen display, which has the same tools as the window.
    #[gpui::test]
    fn copy_eraser_sticker_and_font_work_on_a_frozen_display(cx: &mut gpui::TestAppContext) {
        use crate::ui::test::TestWindowExt as _;
        use crate::window::OpenKitWindow as _;
        use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
        let mut source = orientation_fixture(400, 300);
        let plain = image::RgbaImage::from_fn(400, 300, |x, _| {
            image::Rgba(if x < 200 { [10, 20, 30, 255] } else { [200, 210, 220, 255] })
        });
        source.pixels = Arc::new(plain);
        let handle = cx.update(|cx| {
            crate::ui::init(cx);
            cx.bind_keys([KeyBinding::new("escape", CloseOverlay, None)]);
            super::bind_keys(cx);
            let origin = EditorOrigin::Overlay(OverlaySession {
                generation: (0, 0),
                profile: CaptureOutputProfile::default(),
                instant: false,
                lead: true,
            });
            cx.open_kit_window(crate::window::app_window_options("Edit a copy"), |window, cx| {
                let owner = cx.new(|cx| CaptureWorkspace::isolated_ui(window, cx)).downgrade();
                let image = crate::render_frame(&source);
                cx.new(|cx| RedactionEditor::new(source.clone(), image, owner, origin, false, window, cx))
            })
            .unwrap()
        });
        let drag = |cx: &mut gpui::TestAppContext, tool: Tool, points: [[f32; 2]; 2]| {
            handle.update(cx, |this, _, cx| this.select_tool(tool, cx)).unwrap();
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let viewport = window.viewport_size();
                let [width, height] = [viewport.width, viewport.height].map(f32::from);
                let scale = (width / 400.).min(height / 300.);
                let [from, to] = points.map(|[x, y]| {
                    let left = (width - 400. * scale) / 2.;
                    let top = (height - 300. * scale) / 2.;
                    gpui::point(px(left + x * scale), px(top + y * scale))
                });
                let button = MouseButton::Left;
                for event in [
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: from,
                        click_count: 1,
                        ..Default::default()
                    }),
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: to,
                        pressed_button: Some(button),
                        ..Default::default()
                    }),
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: to,
                        click_count: 1,
                        ..Default::default()
                    }),
                ] {
                    window.dispatch_event(event, cx);
                    window.render_frame(cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
        };

        drag(cx, Tool::Copy, [[20.5, 150.5], [60.5, 190.5]]);
        handle
            .update(cx, |this, _, _| {
                assert_eq!((this.tool, this.selected), (Tool::Select, Some(Selected::Lens(0))));
                let copy = this.edits.lenses[0];
                assert!(copy.is_copy() && copy.area.x >= copy.source.x + copy.source.width);
                let mark = Selected::Lens(0);
                assert_eq!(this.edits.color(mark), None);
                assert_eq!(this.edits.stroke_width(mark), None);
                assert_eq!(this.edits.lens_zoom(mark), None);
            })
            .unwrap();

        // The color comes from where the stroke begins, not from where it ends.
        drag(cx, Tool::Eraser, [[150., 200.], [250., 200.]]);
        cx.update_window(handle.into(), |_, window, cx| {
            window.click("eraser-width-64", cx);
            window.render_frame(cx);
        })
        .unwrap();
        drag(cx, Tool::Eraser, [[250., 220.], [150., 220.]]);
        handle
            .update(cx, |this, _, _| {
                let strokes: Vec<_> = this.edits.pens.iter().map(|pen| (pen.color, pen.width)).collect();
                assert_eq!(strokes, [(0x0a141e, 32), (0xc8d2dc, 64)]);
            })
            .unwrap();

        drag(cx, Tool::Sticker, [[100.5, 160.5], [100.5, 160.5]]);
        handle
            .update(cx, |this, _, _| {
                assert_eq!(this.selected, Some(Selected::Picture(0)));
                let area = this.edits.pictures[0].area;
                assert_eq!([area.x, area.y, area.height], [98, 158, 32]);
                this.edits.undo();
                assert!(this.edits.pictures.is_empty());
            })
            .unwrap();

        // Typing in the font list chooses no tool, and Escape closes only the list.
        handle
            .update(cx, |this, window, cx| {
                cx.set_global(CaptionFonts(Arc::new(gpui::NoopTextSystem::new())));
                this.select_tool(Tool::Text, cx);
                this.toggle_font_picker(window, cx);
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        cx.simulate_keystrokes(handle.into(), "escape");
        handle
            .update(cx, |this, window, cx| {
                assert!(this.font_picker.is_none());
                assert_eq!((this.tool, this.edits.pens.len()), (Tool::Text, 2));
                this.toggle_font_picker(window, cx);
            })
            .unwrap();
        cx.run_until_parked();
        // Not every computer has the same fonts.
        handle
            .update(cx, |this, _, cx| {
                let names = ["Arial", "Courier New", "Verdana"].map(gpui::SharedString::from);
                this.font_picker.as_mut().unwrap().names = names.into();
                cx.notify();
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        cx.simulate_input(handle.into(), "courier new");
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        cx.simulate_keystrokes(handle.into(), "enter");
        handle
            .update(cx, |this, _, cx| {
                assert_eq!(this.tool, Tool::Text);
                assert!(this.font_picker.is_none());
                assert_eq!(this.text_font.as_deref(), Some("Courier New"));
                assert_eq!(stickers::last_font(cx), this.text_font);
            })
            .unwrap();
    }

    #[test]
    fn filled_shapes_share_selection_style_duplication_and_undo() {
        let shape = FrameAnnotation {
            style: Default::default(),
            area: PixelRegion {
                x: 10,
                y: 10,
                width: 80,
                height: 80,
            },
            color: 0x22c55e,
            width: 6,
            filled: false,
        };
        for selected in [Selected::Frame(0), Selected::Ellipse(0)] {
            let mut edits = RectEdits::default();
            match selected {
                Selected::Frame(_) => edits.add_frame(shape),
                _ => edits.add_ellipse(shape),
            }
            let history = edits.past.len();
            edits.set_filled(selected, false);
            edits.set_filled(Selected::Frame(99), true);
            edits.set_filled(Selected::Highlight(0), true);
            assert_eq!(edits.past.len(), history);
            assert_eq!(edits.pick([50.0, 50.0], 0.0), None);
            edits.set_filled(selected, true);
            assert_eq!(edits.past.len(), history + 1);
            assert_eq!(edits.pick([50.0, 50.0], 0.0), Some(selected));
            if matches!(selected, Selected::Ellipse(_)) {
                assert_eq!(edits.pick([11.0, 11.0], 0.0), None);
            }
            assert_eq!(edits.stroke_width(selected), Some(6));
            assert_eq!(edits.color(selected), Some(0x22c55e));
            assert_eq!(edits.order, [selected]);
            edits.undo();
            assert_eq!(edits.filled(selected), Some(false));
            edits.redo();
            assert_eq!(edits.filled(selected), Some(true));
            edits.transform_selected(
                selected,
                Some(ResizeHandle::Corner([true, true])),
                [5.0, 7.0],
                [120, 120],
            );
            edits.set_color(selected, 0, false);
            let copy = edits.duplicate(selected, [120, 120]).unwrap();
            assert_eq!(edits.filled(copy), Some(true));
            assert_eq!(edits.color(copy), Some(0));
            assert_eq!(edits.stroke_width(copy), Some(6));
            edits.delete_selected(copy);
            edits.undo();
            assert_eq!(edits.filled(copy), Some(true));
            edits.set_filled(copy, false);
            assert_eq!(edits.stroke_width(copy), Some(6));
            assert_eq!(edits.filled(selected), Some(true));
        }
    }
    #[test]
    fn spotlight_keeps_focus_selection_style_order_and_shared_admission() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        };
        let mark = HighlightAnnotation {
            area,
            color: 0,
            opacity: 191,
            outside: true,
        };
        edits.add_highlight(mark);
        let selected = Selected::Highlight(0);
        assert_eq!(Tool::shortcut("s"), Some(Tool::Spotlight));
        assert_eq!(edits.pick([20.0, 20.0], 0.0), Some(selected));
        assert_eq!(edits.pick([0.0, 0.0], 0.0), None);
        edits.set_highlight_opacity(selected, 128);
        edits.undo();
        assert_eq!(edits.highlights[0], mark);
        edits.redo();
        edits.set_color(selected, 0x22c55e, false);
        assert!(edits.highlights[0].outside);
        assert_eq!(edits.highlights[0].opacity, 128);
        assert_eq!(edits.color(selected), Some(0x22c55e));
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [10.0, 5.0],
            [100, 100],
        );
        assert_eq!(
            edits.bounds(selected),
            Some(PixelRegion {
                width: 30,
                height: 25,
                ..area
            })
        );
        assert!(edits.highlights[0].outside);
        edits.undo();
        assert_eq!(edits.bounds(selected), Some(area));
        let copy = edits.duplicate(selected, [100, 100]).unwrap();
        let Selected::Highlight(index) = copy else {
            panic!("Spotlight changed annotation type");
        };
        assert!(edits.highlights[index].outside);
        assert_eq!(edits.highlights[index].opacity, 128);
        assert_eq!(edits.order.last(), Some(&copy));
        edits.shift_layer(copy, false);
        assert_eq!(edits.order.last(), Some(&selected));
        edits.delete_selected(copy);
        edits.undo();
        assert!(edits.highlights[index].outside);
        for _ in 0..100 {
            edits.add_highlight(mark);
        }
        assert_eq!(edits.highlights.len(), 100);
        assert_eq!(edits.ordered_annotations().len(), 100);
        assert!(edits.past.len() <= 100);
        edits.reset();
        assert!(edits.highlights.is_empty());
    }
    fn caption_fixture(text: &str, area: PixelRegion) -> Caption {
        Caption {
            balloon: None,
            area,
            asset: Arc::new(TextAsset {
                font: None,
                bold: false,
                italic: false,
                text: text.into(),
                font_size: 24,
                stamp: app_core::TextAnnotation {
                    area,
                    color: 0xef4444,
                    width: area.width,
                    height: area.height,
                    mask: vec![255; (area.width * area.height) as usize].into(),
                },
                preview: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(area.width, area.height),
                )])),
            }),
        }
    }
    fn picture_fixture(width: u32, height: u32) -> Arc<PictureAsset> {
        let pixels = Arc::new(image::RgbaImage::new(width, height));
        Arc::new(prepare_picture(pixels, [width, height], || false).unwrap())
    }
    #[test]
    fn lenses_and_pictures_keep_their_proportion_at_every_corner() {
        let image = [100, 80];
        let area = PixelRegion { x: 30, y: 30, width: 20, height: 10 };
        let mut edits = RectEdits::default();
        let selected =
            edits.add_picture(Picture { area, asset: picture_fixture(40, 20) }).unwrap();
        for (corner, delta, expected) in [
            ([true, true], [20., 0.], [30, 30, 40, 20]),
            ([false, false], [-10., 0.], [20, 25, 30, 15]),
            ([true, false], [500., 0.], [30, 5, 70, 35]),
            ([false, true], [0., 500.], [0, 30, 50, 25]),
            ([true, true], [-500., -500.], [30, 30, 2, 1]),
        ] {
            let mut state = edits.snapshot();
            assert!(state.resize(selected, ResizeHandle::Corner(corner), delta, image));
            let next = state.bounds(selected).unwrap();
            assert_eq!([next.x, next.y, next.width, next.height], expected, "{corner:?}");
        }
    }
    #[test]
    fn pictures_are_reduced_to_what_the_image_can_show() {
        let pixels = Arc::new(image::RgbaImage::new(400, 100));
        let reduced = prepare_picture(pixels.clone(), [200, 200], || false).unwrap();
        assert_eq!(reduced.pixels.dimensions(), (200, 50));
        let kept = prepare_picture(pixels.clone(), [400, 400], || false).unwrap();
        assert!(Arc::ptr_eq(&kept.pixels, &pixels), "no second copy");
        assert!(prepare_picture(pixels, [200, 200], || true).is_err());
    }
    #[test]
    fn a_balloon_keeps_its_tip_while_the_text_moves() {
        let area = PixelRegion { x: 40, y: 40, width: 20, height: 10 };
        let mut caption = caption_fixture("Look", area);
        caption.balloon = Some(app_core::BalloonAnnotation {
            area,
            padding: 6,
            tip: [10, 10],
            color: 0xef4444,
        });
        let mut edits = RectEdits::default();
        assert!(edits.set_text(caption, None));
        let mark = Selected::Text(0);
        assert_eq!(edits.pick([36., 45.], 0.), Some(mark), "the body belongs to the mark");
        assert!(edits.translate(mark, [10., 5.], [100, 80]));
        let balloon = edits.texts[0].balloon().unwrap();
        assert_eq!((balloon.tip, balloon.area.x, balloon.area.y), ([10, 10], 50, 45));
        assert_eq!(edits.handle_at(mark, [10., 10.], 3.), Some(ResizeHandle::BalloonTip));
        assert!(edits.resize(mark, ResizeHandle::BalloonTip, [500., 5.], [100, 80]));
        assert_eq!(edits.texts[0].balloon().unwrap().tip, [99, 15]);
        assert!(matches!(
            edits.ordered_annotations()[..],
            [app_core::DrawAnnotation::Balloon(..)]
        ));
    }
    #[test]
    fn duplicate_all_marks_shares_assets_preserves_style_and_undoes_once() {
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        };
        for selected in [
            Selected::Text(0),
            Selected::Pen(0),
            Selected::Frame(0),
            Selected::Arrow(0),
            Selected::Ellipse(0),
            Selected::Highlight(0),
            Selected::Blur(0),
            Selected::Pixelation(0),
            Selected::Redaction(0),
            Selected::Lens(0),
            Selected::Picture(0),
            Selected::Cut(0),
        ] {
            let mut edits = RectEdits::default();
            let caption = caption_fixture("2.", area);
            let mut pen =
                app_core::PenAnnotation::from_trace(&[[10, 10], [29, 29]], 0x22c55e).unwrap();
            pen.width = 6;
            let points = pen.points.clone();
            let shape = FrameAnnotation {
                style: Default::default(),
                filled: false,
                area,
                color: 0x22c55e,
                width: 6,
            };
            match selected {
                Selected::Text(_) => {
                    assert!(edits.set_text(caption.clone(), None));
                }
                Selected::Pen(_) => {
                    assert!(edits.add_pen(pen));
                }
                Selected::Frame(_) => edits.add_frame(shape),
                Selected::Arrow(_) => edits.add_arrow(ArrowAnnotation {
                    style: Default::default(),
                    start: [29, 29],
                    end: [10, 10],
                    color: 0x22c55e,
                    width: 6,
                }),
                Selected::Ellipse(_) => edits.add_ellipse(shape),
                Selected::Highlight(_) => edits.add_highlight(HighlightAnnotation {
                    outside: false,
                    area,
                    color: 0x22c55e,
                    opacity: 128,
                }),
                Selected::Blur(_) => edits.add_blur(area),
                Selected::Pixelation(_) => edits.add_pixelation(area),
                Selected::Redaction(_) => edits.add(area),
                Selected::Lens(_) => edits.add_lens(LensAnnotation {
                    source: area,
                    area,
                    color: 0x22c55e,
                    width: 6,
                }),
                Selected::Picture(_) => {
                    let asset = picture_fixture(8, 8);
                    assert!(edits.add_picture(Picture { area, asset }).is_some());
                }
                Selected::Cut(_) => edits.add_cut(Cut { vertical: true, area }),
            }
            edits.last_number = 2;
            let history = edits.past.len();
            let order = edits.order.clone();
            let color = edits.color(selected);
            let width = edits.stroke_width(selected);
            let copy = edits.duplicate(selected, [100, 100]).unwrap();
            assert_eq!(edits.past.len(), history + 1);
            assert_ne!(copy, selected);
            assert_eq!(edits.bounds(selected), Some(area));
            assert_eq!(
                edits.bounds(copy),
                Some(PixelRegion {
                    x: 20,
                    y: 20,
                    ..area
                })
            );
            assert_eq!(edits.color(copy), color);
            assert_eq!(edits.stroke_width(copy), width);
            assert_eq!(edits.last_number, 2);
            if order.contains(&selected) {
                assert_eq!(edits.order.last(), Some(&copy));
            } else {
                assert_eq!(edits.order, order);
            }
            if let Selected::Text(index) = copy {
                assert!(Arc::ptr_eq(&edits.texts[index].asset, &caption.asset));
            }
            if let Selected::Pen(index) = copy {
                assert!(Arc::ptr_eq(&edits.pens[index].points, &points));
            }
            if let Selected::Arrow(index) = copy {
                assert_eq!(edits.arrows[index].start, [39, 39]);
                assert_eq!(edits.arrows[index].end, [20, 20]);
            }
            if let Selected::Highlight(index) = copy {
                assert_eq!(edits.highlights[index].opacity, 128);
            }
            edits.undo();
            assert_eq!(edits.bounds(copy), None);
            assert_eq!(edits.bounds(selected), Some(area));
            assert_eq!(edits.order, order);
            edits.redo();
            assert!(edits.bounds(copy).is_some());
            edits.delete_selected(copy);
            edits.undo();
            assert!(edits.bounds(copy).is_some());
        }
    }
    #[test]
    fn duplicate_clamps_at_image_edges_and_rejects_full_or_invalid_documents() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 90,
            y: 90,
            width: 10,
            height: 10,
        };
        edits.add(area);
        let copy = edits.duplicate(Selected::Redaction(0), [100, 100]).unwrap();
        assert_eq!(
            edits.bounds(copy),
            Some(PixelRegion {
                x: 80,
                y: 80,
                ..area
            })
        );
        let history = edits.past.len();
        assert!(edits.duplicate(Selected::Redaction(9), [100, 100]).is_err());
        assert!(edits.duplicate(Selected::Redaction(0), [50, 50]).is_err());
        assert_eq!(edits.past.len(), history);
        for _ in 0..98 {
            edits.add_blur(area);
        }
        assert!(edits.duplicate(Selected::Redaction(0), [100, 100]).is_err());
        assert_eq!(edits.past.len(), 100);
        assert_eq!(edits.regions.len(), 2);
        edits.reset();
        let full = PixelRegion {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        edits.add(full);
        let copy = edits.duplicate(Selected::Redaction(0), [100, 100]).unwrap();
        assert_eq!(edits.bounds(copy), Some(full));
    }
    #[test]
    fn duplication_keeps_pen_and_text_documents_within_export_limits() {
        let mut edits = RectEdits::default();
        let trace = (0..app_core::MAX_PEN_POINTS)
            .map(|x| [x as u32, 0])
            .collect::<Vec<_>>();
        let pen = app_core::PenAnnotation::from_trace(&trace, 0).unwrap();
        let points = pen.points.clone();
        assert!(edits.add_pen(pen));
        for _ in 0..7 {
            edits.duplicate(Selected::Pen(0), [2048, 1024]).unwrap();
        }
        assert_eq!(edits.pen_points(), app_core::MAX_DOCUMENT_PEN_POINTS);
        let history = edits.past.len();
        assert!(edits.duplicate(Selected::Pen(0), [2048, 1024]).is_err());
        assert_eq!(edits.past.len(), history);
        assert!(
            edits
                .pens
                .iter()
                .all(|pen| Arc::ptr_eq(&pen.points, &points))
        );
        edits.undo();
        assert!(edits.duplicate(Selected::Pen(0), [2048, 1024]).is_ok());
        assert!(edits.undone.is_empty());
        edits.reset();
        let large = caption_fixture(
            "Large",
            PixelRegion {
                x: 0,
                y: 0,
                width: 1024,
                height: 128,
            },
        );
        let small = caption_fixture(
            "Small",
            PixelRegion {
                x: 0,
                y: 0,
                width: 16,
                height: 16,
            },
        );
        assert!(edits.set_text(large.clone(), None));
        for _ in 0..31 {
            edits.duplicate(Selected::Text(0), [2048, 1024]).unwrap();
        }
        assert_eq!(edits.text_mask_bytes(), 4 * 1024 * 1024);
        assert!(
            edits
                .texts
                .iter()
                .all(|text| Arc::ptr_eq(&text.asset, &large.asset))
        );
        let history = edits.past.len();
        edits.last_number = 7;
        assert!(edits.duplicate(Selected::Text(0), [2048, 1024]).is_err());
        assert!(!edits.set_text(small.clone(), None));
        assert!(!edits.add_number(small.clone()));
        assert_eq!(edits.last_number, 7);
        assert_eq!(edits.past.len(), history);
        assert!(edits.set_text(large.clone(), Some(0)));
        assert!(edits.set_text(small.clone(), Some(0)));
        assert!(edits.set_text(small, None));
        let history = edits.past.len();
        assert!(!edits.set_text(large, Some(0)));
        assert_eq!(edits.past.len(), history);
        assert_eq!(edits.texts[0].asset.text, "Small");
    }
    #[test]
    #[ignore = "short optimized duplication timing; no desktop, files or clipboard"]
    fn duplication_metadata_cost() {
        for count in [1, 99] {
            let mut edits = RectEdits::default();
            for _ in 0..count {
                edits.add_frame(FrameAnnotation {
                    style: Default::default(),
                    filled: false,
                    area: PixelRegion {
                        x: 10,
                        y: 10,
                        width: 20,
                        height: 20,
                    },
                    color: 0xef4444,
                    width: 6,
                });
            }
            let mut samples = Vec::with_capacity(2000);
            for _ in 0..2000 {
                let start = std::time::Instant::now();
                std::hint::black_box(edits.duplicate(Selected::Frame(0), [3840, 2160]).unwrap());
                samples.push(start.elapsed().as_nanos());
                edits.undo();
            }
            assert!(edits.past.len() <= 100);
            assert_eq!(edits.frames.len(), count);
            samples.sort_unstable();
            eprintln!(
                "Duplicate {count} marks: metadata command p95={} ns; shared pixels/assets, no image job",
                samples[1900]
            );
        }
    }
    #[test]
    fn shape_width_selection_and_undo_keep_geometry_color_and_order() {
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 80,
            height: 80,
        };
        for (selected, point) in [
            (Selected::Frame(0), [19.0, 50.0]),
            (Selected::Ellipse(0), [20.0, 50.0]),
            (Selected::Arrow(0), [150.0, 85.0]),
        ] {
            let mut edits = RectEdits::default();
            let shape = FrameAnnotation {
                style: Default::default(),
                filled: false,
                area,
                color: 0xef4444,
                width: 3,
            };
            match selected {
                Selected::Frame(_) => edits.add_frame(shape),
                Selected::Ellipse(_) => edits.add_ellipse(shape),
                Selected::Arrow(_) => edits.add_arrow(ArrowAnnotation {
                    style: Default::default(),
                    start: [10, 64],
                    end: [220, 64],
                    color: 0xef4444,
                    width: 3,
                }),
                _ => unreachable!(),
            }
            let original_bounds = edits.bounds(selected);
            assert_eq!(edits.pick(point, 0.0), None);
            let history = edits.past.len();
            for (target, width) in [
                (selected, 3),
                (selected, 0),
                (selected, 13),
                (Selected::Arrow(9), 6),
                (Selected::Highlight(0), 6),
            ] {
                edits.set_stroke_width(target, width);
            }
            assert_eq!(edits.past.len(), history);
            edits.set_stroke_width(selected, 12);
            assert_eq!(edits.stroke_width(selected), Some(12));
            assert_eq!(edits.pick(point, 0.0), Some(selected));
            assert_eq!(edits.bounds(selected), original_bounds);
            assert_eq!(edits.color(selected), Some(0xef4444));
            assert_eq!(edits.order, [selected]);
            edits.undo();
            assert_eq!(edits.stroke_width(selected), Some(3));
            edits.redo();
            assert_eq!(edits.stroke_width(selected), Some(12));
            edits.transform_selected(selected, None, [2.0, 3.0], [256, 128]);
            assert_eq!(edits.stroke_width(selected), Some(12));
            let handle = if matches!(selected, Selected::Arrow(_)) {
                ResizeHandle::ArrowEnd
            } else {
                ResizeHandle::Corner([true, true])
            };
            edits.transform_selected(selected, Some(handle), [4.0, 5.0], [256, 128]);
            assert_eq!(edits.stroke_width(selected), Some(12));
            edits.set_color(selected, 0x22c55e, false);
            assert_eq!(edits.stroke_width(selected), Some(12));
            edits.delete_selected(selected);
            edits.undo();
            assert_eq!(edits.stroke_width(selected), Some(12));
        }
    }
    #[test]
    fn numbering_undo_restart_delete_and_admission_keep_sequence_and_shared_assets() {
        let area = PixelRegion {
            x: 1,
            y: 1,
            width: 1,
            height: 1,
        };
        let caption = |text: &str| Caption {
            balloon: None,
            area,
            asset: Arc::new(TextAsset {
                font: None,
                bold: false,
                italic: false,
                text: text.into(),
                font_size: 24,
                stamp: app_core::TextAnnotation {
                    area,
                    color: 0xef4444,
                    width: 1,
                    height: 1,
                    mask: vec![255].into(),
                },
                preview: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(1, 1),
                )])),
            }),
        };
        let mut edits = RectEdits::default();
        assert_eq!(Tool::shortcut("n"), Some(Tool::Number));
        edits.restart_numbers();
        assert!(edits.past.is_empty());
        assert!(edits.add_number(caption("1.")));
        assert!(edits.add_number(caption("2.")));
        let asset = edits.texts[1].asset.clone();
        edits.undo();
        assert_eq!(edits.last_number, 1);
        assert_eq!(edits.texts.len(), 1);
        edits.redo();
        assert_eq!(edits.last_number, 2);
        assert!(Arc::ptr_eq(&edits.texts[1].asset, &asset));
        edits.delete_selected(Selected::Text(1));
        assert_eq!(edits.last_number, 2);
        edits.undo();
        edits.set_text(caption("Edited number"), Some(1));
        assert_eq!(edits.last_number, 2);
        edits.restart_numbers();
        assert_eq!(edits.last_number, 0);
        assert_eq!(edits.texts.len(), 2);
        edits.undo();
        assert_eq!(edits.last_number, 2);
        edits.redo();
        assert!(edits.add_number(caption("1.")));
        assert_eq!(edits.last_number, 1);
        assert_eq!(edits.order.last(), Some(&Selected::Text(2)));
        edits.add_blur(area);
        while edits.order.len() + edits.blurs.len() < 100 {
            assert!(edits.add_number(caption("number")));
        }
        let number = edits.last_number;
        let past = edits.past.len();
        assert!(!edits.add_number(caption("full")));
        assert_eq!(edits.last_number, number);
        assert_eq!(edits.past.len(), past);
        edits.reset();
        assert_eq!(edits.last_number, 0);
        edits.last_number = u16::MAX;
        assert!(!edits.add_number(caption("overflow")));
        assert!(edits.texts.is_empty());
        edits.restart_numbers();
        assert!(edits.add_number(caption("1.")));
    }
    #[test]
    fn a_style_belongs_to_drawn_marks_and_can_be_undone() {
        let style = MarkStyle { shadow: true, radius: 8, ..Default::default() };
        let area = PixelRegion { x: 4, y: 4, width: 40, height: 30 };
        let mut edits = RectEdits::default();
        edits.add_frame(FrameAnnotation {
            area,
            color: 0xef4444,
            width: 3,
            filled: false,
            style: MarkStyle::default(),
        });
        edits.set_style(Selected::Frame(0), style);
        assert_eq!(edits.style(Selected::Frame(0)), Some(style));
        edits.undo();
        assert_eq!(edits.style(Selected::Frame(0)), Some(MarkStyle::default()));
        edits.redo();
        assert_eq!(edits.style(Selected::Frame(0)), Some(style));
        // An erased place stays a plain stroke.
        let mut pen = app_core::PenAnnotation::from_trace(&[[1, 1], [30, 1]], 0).unwrap();
        pen.width = app_core::MAX_PEN_WIDTH;
        edits.add_pen(pen);
        edits.set_style(Selected::Pen(0), style);
        assert_eq!(edits.style(Selected::Pen(0)), None);
    }
    #[test]
    fn stroke_width_selection_and_undo_share_points_and_reject_invalid_changes() {
        let mut edits = RectEdits::default();
        let pen = app_core::PenAnnotation::from_trace(&[[10, 20], [40, 20]], 0xef4444).unwrap();
        let area = pen.area;
        let points = pen.points.clone();
        edits.add_pen(pen);
        let selected = Selected::Pen(0);
        let past = edits.past.len();
        for (target, width) in [
            (selected, 3),
            (selected, 0),
            (selected, app_core::MAX_PEN_WIDTH + 1),
            (Selected::Pen(9), 6),
            (Selected::Highlight(0), 6),
        ] {
            edits.set_stroke_width(target, width);
        }
        assert_eq!(edits.past.len(), past);
        assert_eq!(edits.pick([20.5, 25.5], 0.0), None);
        edits.set_stroke_width(selected, 12);
        assert_eq!(edits.pick([20.5, 25.5], 0.0), Some(selected));
        assert_eq!(edits.pick([20.5, 27.5], 0.0), None);
        assert_eq!(edits.pens[0].area, area);
        assert_eq!(edits.pens[0].color, 0xef4444);
        assert_eq!(edits.order, [selected]);
        assert!(Arc::ptr_eq(&edits.pens[0].points, &points));
        edits.undo();
        assert_eq!(edits.pens[0].width, 3);
        edits.redo();
        assert_eq!(edits.pens[0].width, 12);
        assert!(Arc::ptr_eq(&edits.pens[0].points, &points));
        let mut dot = app_core::PenAnnotation::from_trace(&[[50, 50]], 0).unwrap();
        dot.width = 12;
        edits.add_pen(dot);
        assert_eq!(edits.pick([55.5, 55.5], 0.0), Some(Selected::Pen(1)));
        assert_eq!(edits.pick([57.5, 55.5], 0.0), None);
    }
    #[test]
    fn highlight_opacity_changes_only_metadata_and_supports_undo() {
        let mut edits = RectEdits::default();
        let mark = HighlightAnnotation {
            outside: false,
            area: PixelRegion {
                x: 10,
                y: 10,
                width: 20,
                height: 20,
            },
            color: 0xfacc15,
            opacity: 85,
        };
        edits.add_highlight(mark);
        let selected = Selected::Highlight(0);
        let past = edits.past.len();
        for (target, opacity) in [
            (selected, 85),
            (selected, 0),
            (Selected::Highlight(9), 128),
            (Selected::Frame(0), 128),
        ] {
            edits.set_highlight_opacity(target, opacity);
        }
        assert_eq!(edits.past.len(), past);
        let order = edits.order.clone();
        edits.set_highlight_opacity(selected, 128);
        assert_eq!(
            edits.highlights[0],
            HighlightAnnotation {
                outside: false,
                opacity: 128,
                ..mark
            }
        );
        assert_eq!(edits.order, order);
        edits.undo();
        assert_eq!(edits.highlights[0], mark);
        edits.redo();
        assert_eq!(edits.highlights[0].opacity, 128);
        edits.set_highlight_opacity(selected, 255);
        assert_eq!(edits.highlights[0].opacity, 255);
    }
    #[test]
    fn pen_selection_transform_color_and_undo_share_bounded_points() {
        let mut edits = RectEdits::default();
        let pen =
            app_core::PenAnnotation::from_trace(&[[10, 10], [30, 10], [30, 30]], 0xef4444).unwrap();
        let points = pen.points.clone();
        let area = pen.area;
        assert!(edits.add_pen(pen));
        let selected = Selected::Pen(0);
        assert_eq!(edits.pick([20.0, 10.5], 0.5), Some(selected));
        assert_eq!(edits.pick([15.0, 25.0], 0.5), None);
        edits.set_color(selected, 0x22c55e, false);
        assert_eq!(edits.color(selected), Some(0x22c55e));
        edits.undo();
        assert_eq!(edits.color(selected), Some(0xef4444));
        edits.transform_selected(selected, None, [5.0, 5.0], [100, 100]);
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [5.0, 5.0],
            [100, 100],
        );
        assert!(Arc::ptr_eq(&points, &edits.pens[0].points));
        edits.undo();
        edits.undo();
        assert_eq!(edits.bounds(selected), Some(area));
        edits.delete_selected(selected);
        assert!(edits.pens.is_empty());
        edits.undo();
        assert!(Arc::ptr_eq(&points, &edits.pens[0].points));
        assert_eq!(Tool::shortcut("d"), Some(Tool::Pen));
        assert_eq!(pen_point([-20.0, 1000.0], 2.0, [100, 50]), [0, 49]);
        let trace = (0..1024).map(|i| [i, 1]).collect::<Vec<_>>();
        let large = app_core::PenAnnotation::from_trace(&trace, 0).unwrap();
        edits.reset();
        for _ in 0..8 {
            assert!(edits.add_pen(large.clone()));
        }
        assert!(!edits.add_pen(large));
        assert_eq!(edits.pen_points(), 8192);
        edits.reset();
        assert!(edits.pens.is_empty());
    }
    #[test]
    #[ignore = "short optimized pen preview tessellation; no desktop or clipboard"]
    fn pen_preview_geometry_cost() {
        let trace = (0..1024)
            .map(|i| [i * 2, 100 + (i % 2) * 3])
            .collect::<Vec<_>>();
        let mut pen = app_core::PenAnnotation::from_trace(&trace, 0).unwrap();
        for (count, width) in [(1, 3), (1, 12), (8, 3), (8, 12)] {
            pen.width = width;
            let mut samples = Vec::new();
            for _ in 0..50 {
                let start = std::time::Instant::now();
                for _ in 0..count {
                    std::hint::black_box(
                        pen_path(&pen, gpui::point(px(0.0), px(0.0)), 1.0).unwrap(),
                    );
                }
                samples.push(start.elapsed());
            }
            samples.sort();
            eprintln!(
                "Pen preview: {} points, width={width}, tessellation p95={:?}",
                count * 1024,
                samples[47]
            );
        }
    }
    #[test]
    fn highlights_share_selection_color_resize_order_and_bounded_undo() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        };
        edits.add_highlight(HighlightAnnotation {
            outside: false,
            opacity: 85,
            area,
            color: 0xfacc15,
        });
        let selected = Selected::Highlight(0);
        assert_eq!(edits.pick([20.0, 20.0], 1.0), Some(selected));
        assert_eq!(Tool::shortcut("h"), Some(Tool::Highlight));
        edits.set_color(selected, 0x22c55e, false);
        assert_eq!(edits.color(selected), Some(0x22c55e));
        edits.undo();
        assert_eq!(edits.color(selected), Some(0xfacc15));
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [10.0, 10.0],
            [100, 100],
        );
        assert_eq!(edits.bounds(selected).unwrap().width, 30);
        edits.undo();
        assert_eq!(edits.bounds(selected), Some(area));
        edits.add_frame(FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area,
            color: 0xef4444,
        });
        edits.shift_layer(selected, true);
        assert_eq!(edits.order.last(), Some(&selected));
        edits.delete_selected(selected);
        assert!(edits.highlights.is_empty());
        edits.undo();
        assert_eq!(edits.order.last(), Some(&selected));
        edits.add_highlight(HighlightAnnotation {
            outside: false,
            opacity: 85,
            area,
            color: 0xfacc15,
        });
        edits.delete_selected(selected);
        assert!(edits.order.contains(&Selected::Highlight(0)));
        assert!(!edits.order.contains(&Selected::Highlight(1)));
        assert_eq!(edits.ordered_annotations().len(), 2);
        for _ in 0..100 {
            edits.add_highlight(HighlightAnnotation {
                outside: false,
                opacity: 85,
                area,
                color: 0xfacc15,
            });
        }
        assert_eq!(edits.highlights.len(), 99);
        edits.add_blur(area);
        assert!(edits.blurs.is_empty());
        edits.reset();
        assert!(edits.highlights.is_empty());
        assert!(edits.order.is_empty());
    }
    #[test]
    fn annotation_order_tracks_creation_reorder_delete_and_undo() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 40,
            height: 40,
        };
        let shape = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area,
            color: 0xff0000,
        };
        edits.add_ellipse(shape);
        edits.add_frame(shape);
        edits.add_frame(shape);
        assert_eq!(
            edits.order,
            vec![Selected::Ellipse(0), Selected::Frame(0), Selected::Frame(1)]
        );
        assert_eq!(edits.pick([10.0, 30.0], 1.0), Some(Selected::Frame(1)));
        edits.shift_layer(Selected::Ellipse(0), true);
        edits.shift_layer(Selected::Ellipse(0), true);
        assert_eq!(edits.pick([10.0, 30.0], 1.0), Some(Selected::Ellipse(0)));
        let before = edits.past.len();
        edits.shift_layer(Selected::Ellipse(0), true);
        assert_eq!(edits.past.len(), before);
        edits.delete_selected(Selected::Frame(0));
        assert_eq!(edits.order, vec![Selected::Frame(0), Selected::Ellipse(0)]);
        assert_eq!(edits.ordered_annotations().len(), 2);
        edits.undo();
        assert_eq!(
            edits.order,
            vec![Selected::Frame(0), Selected::Frame(1), Selected::Ellipse(0)]
        );
        edits.undo();
        assert_eq!(
            edits.order,
            vec![Selected::Frame(0), Selected::Ellipse(0), Selected::Frame(1)]
        );
        edits.redo();
        assert_eq!(
            edits.order,
            vec![Selected::Frame(0), Selected::Frame(1), Selected::Ellipse(0)]
        );
        edits.add(area);
        assert_eq!(edits.pick([10.0, 30.0], 1.0), Some(Selected::Redaction(0)));
        assert!(edits.layer_target(Selected::Redaction(0), false).is_none());
        edits.add_blur(area);
        edits.add_pixelation(area);
        assert!(edits.layer_target(Selected::Blur(0), true).is_none());
        assert!(edits.layer_target(Selected::Pixelation(0), true).is_none());
        edits.delete_selected(Selected::Redaction(0));
        assert_eq!(edits.order.len(), 3);
        edits.reset();
        assert!(edits.order.is_empty());
    }
    #[test]
    fn text_selection_transform_and_undo_share_the_prepared_mask() {
        let area = PixelRegion {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        };
        let asset = Arc::new(TextAsset {
            font: None,
            bold: false,
            italic: false,
            text: "label".into(),
            font_size: 24,
            stamp: app_core::TextAnnotation {
                area,
                color: 0xef4444,
                width: 2,
                height: 2,
                mask: vec![0, 255, 128, 255].into(),
            },
            preview: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
                image::RgbaImage::new(2, 2),
            )])),
        });
        let mut edits = RectEdits::default();
        edits.set_text(
            Caption {
                balloon: None,
                area,
                asset: asset.clone(),
            },
            None,
        );
        let selected = Selected::Text(0);
        assert_eq!(edits.pick([2.0, 2.0], 1.0), Some(selected));
        assert_eq!(Tool::shortcut("t"), Some(Tool::Text));
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [3.0, 3.0],
            [20, 20],
        );
        assert_eq!(edits.bounds(selected).unwrap().width, 5);
        assert!(Arc::ptr_eq(
            &edits.texts[0].asset.stamp.mask,
            &asset.stamp.mask
        ));
        edits.undo();
        assert_eq!(edits.bounds(selected), Some(area));
        edits.transform_selected(selected, None, [5.0, 5.0], [20, 20]);
        assert_eq!(edits.bounds(selected).unwrap().x, 6);
        edits.delete_selected(selected);
        assert!(edits.texts.is_empty());
        edits.undo();
        assert!(Arc::ptr_eq(&edits.texts[0].asset, &asset));
        for _ in 0..100 {
            edits.set_text(
                Caption {
                    balloon: None,
                    area,
                    asset: asset.clone(),
                },
                None,
            );
        }
        assert_eq!(edits.texts.len(), 100);
        edits.add_blur(area);
        assert!(edits.blurs.is_empty());
        edits.reset();
        assert!(edits.texts.is_empty());
    }
    #[test]
    fn blur_regions_share_selection_transform_delete_and_undo_limits() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        };
        edits.add_blur(area);
        let selected = Selected::Blur(0);
        assert_eq!(edits.pick([15.0, 15.0], 1.0), Some(selected));
        assert_eq!(Tool::shortcut("b"), Some(Tool::Blur));
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [10.0, 10.0],
            [100, 100],
        );
        assert_eq!(edits.bounds(selected).unwrap().width, 30);
        edits.undo();
        assert_eq!(edits.bounds(selected), Some(area));
        edits.transform_selected(selected, None, [5.0, 5.0], [100, 100]);
        assert_eq!(edits.bounds(selected).unwrap().x, 15);
        edits.delete_selected(selected);
        assert!(edits.blurs.is_empty());
        edits.undo();
        assert_eq!(edits.blurs.len(), 1);
        for _ in 0..100 {
            edits.add_blur(area);
        }
        assert_eq!(edits.blurs.len(), 100);
        edits.add_pixelation(area);
        assert!(edits.pixelations.is_empty());
        edits.reset();
        assert!(edits.blurs.is_empty());
    }
    #[test]
    fn pixelation_uses_shared_selection_resize_and_undo_limits() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        };
        edits.add_pixelation(area);
        let selected = Selected::Pixelation(0);
        assert_eq!(edits.pick([15.0, 15.0], 1.0), Some(selected));
        assert_eq!(Tool::shortcut("p"), Some(Tool::Pixelate));
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [10.0, 10.0],
            [100, 100],
        );
        assert_eq!(edits.bounds(selected).unwrap().width, 30);
        edits.undo();
        assert_eq!(edits.bounds(selected), Some(area));
        edits.transform_selected(selected, None, [5.0, 5.0], [100, 100]);
        assert_eq!(edits.bounds(selected).unwrap().x, 15);
        edits.delete_selected(selected);
        assert!(edits.pixelations.is_empty());
        edits.undo();
        assert_eq!(edits.pixelations.len(), 1);
        for _ in 0..100 {
            edits.add_pixelation(area);
        }
        assert_eq!(edits.pixelations.len(), 100);
        edits.add(area);
        assert!(edits.regions.is_empty());
        edits.reset();
        assert!(edits.pixelations.is_empty());
    }
    #[test]
    fn selected_colors_are_undoable_and_never_change_redactions() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        };
        let mark = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area,
            color: 0xef4444,
        };
        edits.add(area);
        edits.add_frame(mark);
        edits.add_ellipse(mark);
        edits.add_arrow(ArrowAnnotation {
            style: Default::default(),
            width: 3,
            start: [10, 20],
            end: [39, 59],
            color: mark.color,
        });
        for selected in [Selected::Frame(0), Selected::Arrow(0), Selected::Ellipse(0)] {
            let before = edits.past.len();
            edits.set_color(selected, 0x22c55e, false);
            assert_eq!(edits.color(selected), Some(0x22c55e));
            assert_eq!(edits.past.len(), before + 1);
            assert_eq!(edits.bounds(selected), Some(area));
            edits.set_color(selected, 0x22c55e, false);
            edits.set_color(selected, 0x1000000, false);
            assert_eq!(edits.past.len(), before + 1);
            edits.undo();
            assert_eq!(edits.color(selected), Some(mark.color));
            edits.redo();
            assert_eq!(edits.color(selected), Some(0x22c55e));
        }
        let before = edits.past.len();
        edits.set_color(Selected::Redaction(0), 0x22c55e, false);
        edits.set_color(Selected::Frame(100), 0x22c55e, false);
        assert_eq!(edits.past.len(), before);
        assert_eq!(edits.regions, vec![area]);
        assert_eq!(edits.color(Selected::Redaction(0)), None);
    }
    #[test]
    fn shortcuts_and_nudges_use_source_pixels_and_keep_bounded_undo() {
        for (key, tool) in [
            ("v", Tool::Select),
            ("x", Tool::Redact),
            ("c", Tool::Crop),
            ("r", Tool::Frame),
            ("a", Tool::Arrow),
            ("l", Tool::Line),
            ("e", Tool::Ellipse),
        ] {
            assert_eq!(Tool::shortcut(key), Some(tool));
        }
        assert_eq!(Tool::shortcut("z"), None);
        assert_eq!(nudge_delta("z", false), None);
        let mut edits = RectEdits::default();
        edits.add(PixelRegion {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        });
        let selected = Selected::Redaction(0);
        for (key, shift) in [
            ("left", false),
            ("up", false),
            ("right", true),
            ("down", true),
        ] {
            edits.transform_selected(selected, None, nudge_delta(key, shift).unwrap(), [20, 20]);
        }
        assert_eq!(
            edits.bounds(selected),
            Some(PixelRegion {
                x: 10,
                y: 10,
                width: 2,
                height: 2
            })
        );
        edits.undo();
        assert_eq!(edits.regions[0].y, 0);
        edits.redo();
        assert_eq!(edits.regions[0].y, 10);
        for _ in 0..120 {
            edits.transform_selected(
                selected,
                None,
                nudge_delta("left", false).unwrap(),
                [20, 20],
            );
            edits.transform_selected(
                selected,
                None,
                nudge_delta("right", false).unwrap(),
                [20, 20],
            );
        }
        assert_eq!(edits.past.len(), 100);
        edits.transform_selected(selected, None, [-500.0, -500.0], [20, 20]);
        let before = edits.past.len();
        edits.transform_selected(selected, None, nudge_delta("left", true).unwrap(), [20, 20]);
        assert_eq!(edits.regions[0].x, 0);
        assert_eq!(edits.past.len(), before);
    }
    #[test]
    fn resize_corners_preserve_opposite_anchor_and_single_undo_step() {
        let original = PixelRegion {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        };
        let frame = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area: original,
            color: 0x22c55e,
        };
        for selected in [
            Selected::Redaction(0),
            Selected::Frame(0),
            Selected::Ellipse(0),
        ] {
            for corner in [[false, false], [true, false], [true, true], [false, true]] {
                let mut edits = RectEdits::default();
                edits.add(original);
                edits.add_frame(frame);
                edits.add_ellipse(frame);
                let handle = ResizeHandle::Corner(corner);
                let before = edits.past.len();
                let delta = [
                    if corner[0] { 10.0 } else { -5.0 },
                    if corner[1] { 10.0 } else { -5.0 },
                ];
                let mut preview = edits.snapshot();
                assert!(preview.resize(selected, handle, delta, [100, 100]));
                assert_eq!(edits.bounds(selected), Some(original));
                edits.transform_selected(selected, Some(handle), delta, [100, 100]);
                assert_eq!(edits.bounds(selected), preview.bounds(selected));
                assert_eq!(edits.past.len(), before + 1);
                assert_eq!(
                    edits.bounds(selected),
                    Some(PixelRegion {
                        x: if corner[0] { 10 } else { 5 },
                        y: if corner[1] { 20 } else { 15 },
                        width: if corner[0] { 40 } else { 35 },
                        height: if corner[1] { 50 } else { 45 },
                    })
                );
                edits.undo();
                assert_eq!(edits.bounds(selected), Some(original));
                edits.redo();
                assert_eq!(edits.bounds(selected), preview.bounds(selected));
                assert_eq!(edits.frames[0].color, frame.color);
            }
        }
    }
    #[test]
    fn resize_clamps_edges_and_rejects_collapsed_arrow() {
        let mut edits = RectEdits::default();
        edits.add(PixelRegion {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        });
        let selected = Selected::Redaction(0);
        assert_eq!(
            edits.handle_at(selected, [40.0, 60.0], 1.0),
            Some(ResizeHandle::Corner([true, true]))
        );
        assert_eq!(edits.handle_at(selected, [25.0, 40.0], 1.0), None);
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([true, true])),
            [500.0, 500.0],
            [100, 100],
        );
        assert_eq!(
            edits.bounds(selected),
            Some(PixelRegion {
                x: 10,
                y: 20,
                width: 90,
                height: 80
            })
        );
        edits.transform_selected(
            selected,
            Some(ResizeHandle::Corner([false, false])),
            [500.0, 500.0],
            [100, 100],
        );
        assert_eq!(
            edits.bounds(selected),
            Some(PixelRegion {
                x: 99,
                y: 99,
                width: 1,
                height: 1
            })
        );
        assert_eq!(
            edits.handle_at(selected, [100.0, 100.0], 7.0),
            Some(ResizeHandle::Corner([true, true]))
        );
        edits.add_arrow(ArrowAnnotation {
            style: Default::default(),
            width: 3,
            start: [10, 20],
            end: [40, 60],
            color: 0xff0000,
        });
        let arrow = Selected::Arrow(0);
        assert_eq!(edits.handles(arrow).len(), 2);
        assert_eq!(
            edits.handle_at(arrow, [10.5, 20.5], 1.0),
            Some(ResizeHandle::ArrowStart)
        );
        let before = edits.past.len();
        edits.transform_selected(
            arrow,
            Some(ResizeHandle::ArrowStart),
            [30.0, 40.0],
            [100, 100],
        );
        assert_eq!(edits.past.len(), before);
        edits.transform_selected(
            arrow,
            Some(ResizeHandle::ArrowEnd),
            [-500.0, 500.0],
            [100, 100],
        );
        assert_eq!(edits.arrows[0].start, [10, 20]);
        assert_eq!(edits.arrows[0].end, [0, 99]);
        edits.undo();
        assert_eq!(edits.arrows[0].end, [40, 60]);
        edits.redo();
        assert_eq!(edits.arrows[0].end, [0, 99]);
    }
    #[test]
    fn selection_moves_and_deletes_all_mark_types_with_bounded_undo() {
        let area = PixelRegion {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        };
        let shape = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area,
            color: 0xff0000,
        };
        let mut edits = RectEdits::default();
        edits.add(area);
        edits.add_frame(shape);
        edits.add_ellipse(shape);
        edits.add_arrow(ArrowAnnotation {
            style: Default::default(),
            width: 3,
            start: [10, 20],
            end: [39, 59],
            color: 0xff0000,
        });
        for selected in [
            Selected::Redaction(0),
            Selected::Frame(0),
            Selected::Ellipse(0),
            Selected::Arrow(0),
        ] {
            let before = edits.bounds(selected).unwrap();
            let history = edits.past.len();
            edits.transform_selected(selected, None, [500.0, -500.0], [100, 100]);
            assert_eq!(
                edits.bounds(selected).unwrap(),
                PixelRegion {
                    x: 70,
                    y: 0,
                    ..before
                }
            );
            assert_eq!(edits.past.len(), history + 1);
            edits.undo();
            assert_eq!(edits.bounds(selected), Some(before));
            edits.redo();
            edits.delete_selected(selected);
            assert!(edits.bounds(selected).is_none());
            edits.undo();
            assert!(edits.bounds(selected).is_some());
            edits.undo();
            assert_eq!(edits.bounds(selected), Some(before));
        }
        let history = edits.past.len();
        edits.transform_selected(Selected::Redaction(0), None, [0.1, 0.1], [100, 100]);
        assert_eq!(edits.past.len(), history);
        assert_eq!(edits.arrows[0].end, [39, 59]);
        assert_eq!(edits.frames[0].color, 0xff0000);
    }
    #[test]
    fn picking_respects_visible_layers_and_hollow_shapes() {
        let mut edits = RectEdits::default();
        let area = PixelRegion {
            x: 10,
            y: 10,
            width: 40,
            height: 40,
        };
        edits.add_frame(FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area,
            color: 0xff0000,
        });
        assert_eq!(edits.pick([30.0, 30.0], 1.0), None);
        assert_eq!(edits.pick([10.0, 30.0], 1.0), Some(Selected::Frame(0)));
        edits.add_ellipse(FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area,
            color: 0xff0000,
        });
        assert_eq!(edits.pick([30.0, 30.0], 1.0), None);
        assert_eq!(edits.pick([30.0, 10.0], 1.0), Some(Selected::Ellipse(0)));
        edits.add_arrow(ArrowAnnotation {
            style: Default::default(),
            width: 3,
            start: [10, 30],
            end: [49, 30],
            color: 0xff0000,
        });
        assert_eq!(edits.pick([30.0, 30.0], 1.0), Some(Selected::Arrow(0)));
        edits.add(area);
        edits.add(area);
        assert_eq!(edits.pick([30.0, 30.0], 1.0), Some(Selected::Redaction(1)));
        assert_eq!(edits.pick([0.0, 0.0], 1.0), None);
    }
    #[test]
    #[ignore = "short optimized command timing; no desktop or clipboard"]
    fn keyboard_and_color_metadata_cost() {
        for command in ["nudge", "recolor", "width", "fill"] {
            let mut edits = RectEdits::default();
            for _ in 0..100 {
                edits.add_frame(FrameAnnotation {
                    style: Default::default(),
                    filled: false,
                    width: 3,
                    area: PixelRegion {
                        x: 10,
                        y: 10,
                        width: 30,
                        height: 30,
                    },
                    color: 0xef4444,
                });
            }
            let selected = Selected::Frame(99);
            let mut samples = Vec::with_capacity(2000);
            for index in 0..2000 {
                let start = std::time::Instant::now();
                if command == "recolor" {
                    edits.set_color(selected, if index % 2 == 0 { 0x22c55e } else { 0xef4444 }, false);
                } else if command == "width" {
                    edits.set_stroke_width(selected, if index % 2 == 0 { 12 } else { 3 });
                } else if command == "fill" {
                    edits.set_filled(selected, index % 2 == 0);
                } else {
                    edits.transform_selected(
                        selected,
                        None,
                        nudge_delta(if index % 2 == 0 { "right" } else { "left" }, false).unwrap(),
                        [3840, 2160],
                    );
                }
                std::hint::black_box(&edits);
                samples.push(start.elapsed().as_nanos());
            }
            assert_eq!(edits.past.len(), 100);
            samples.sort_unstable();
            eprintln!(
                "100 marks/100 undo states: command={command}, metadata command p95={} ns",
                samples[1900]
            );
        }
    }
    #[test]
    #[ignore = "short optimized metadata interaction timing; no desktop or clipboard"]
    fn selection_metadata_cost() {
        for count in [1, 100] {
            let mut edits = RectEdits::default();
            for _ in 0..count {
                edits.add(PixelRegion {
                    x: 10,
                    y: 10,
                    width: 30,
                    height: 30,
                });
            }
            for resize in [false, true] {
                let mut samples = Vec::with_capacity(2000);
                for _ in 0..2000 {
                    let start = std::time::Instant::now();
                    let selected = edits.pick(std::hint::black_box([20.0, 20.0]), 5.0).unwrap();
                    let mut preview = edits.snapshot();
                    let handle = resize.then(|| {
                        edits
                            .handle_at(selected, std::hint::black_box([40.0, 40.0]), 7.0)
                            .unwrap()
                    });
                    preview.transform(selected, handle, [2.0, 3.0], [3840, 2160]);
                    std::hint::black_box(preview.handles(selected));
                    std::hint::black_box(preview);
                    samples.push(start.elapsed().as_nanos());
                }
                samples.sort_unstable();
                eprintln!(
                    "selection {count} marks, resize={resize}: metadata pick/preview/handles p95={} ns; source pixel allocations=0",
                    samples[1900]
                );
            }
        }
    }
    #[test]
    fn ellipses_share_undo_and_annotation_admission() {
        let ellipse = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area: PixelRegion {
                x: 1,
                y: 1,
                width: 20,
                height: 12,
            },
            color: 0x22c55e,
        };
        let mut edits = RectEdits::default();
        edits.add_ellipse(ellipse);
        edits.undo();
        assert!(edits.ellipses.is_empty());
        edits.redo();
        assert_eq!(edits.ellipses, vec![ellipse]);
        for _ in 0..100 {
            edits.add_ellipse(ellipse);
        }
        assert_eq!(edits.ellipses.len(), 100);
        edits.add_frame(ellipse);
        assert!(edits.frames.is_empty());
        edits.reset();
        assert!(edits.ellipses.is_empty());
    }
    #[test]
    fn zoom_pan_bounds_and_source_coordinates_are_stable() {
        assert_eq!(
            clamp_pan([500.0, -500.0], [400.0, 200.0], [200.0, 100.0]),
            [100.0, -50.0]
        );
        assert_eq!(
            clamp_pan([50.0, -50.0], [100.0, 50.0], [200.0, 100.0]),
            [0.0, 0.0]
        );
        assert_eq!(
            clamp_pan([f32::NAN, 0.0], [400.0, 200.0], [200.0, 100.0]),
            [0.0, 0.0]
        );
        // Window positions are mapped back through the zoomed/panned image origin.
        let origin = [-200.0, -230.0];
        let start = [-160.0, -170.0];
        let end = [-80.0, -90.0];
        let region = PixelRegion::from_drag(
            [start[0] - origin[0], start[1] - origin[1]],
            [end[0] - origin[0], end[1] - origin[1]],
            [800.0, 400.0],
            [400, 200],
        )
        .unwrap();
        assert_eq!(
            region,
            PixelRegion {
                x: 20,
                y: 30,
                width: 40,
                height: 40
            }
        );
    }
    #[test]
    fn arrows_share_undo_and_combined_annotation_limit() {
        let arrow = ArrowAnnotation {
            style: Default::default(),
            width: 3,
            start: [4, 5],
            end: [40, 5],
            color: 0x22c55e,
        };
        let mut edits = RectEdits::default();
        edits.add_arrow(arrow);
        edits.undo();
        assert!(edits.arrows.is_empty());
        edits.redo();
        assert_eq!(edits.arrows, vec![arrow]);
        for _ in 0..101 {
            edits.add_arrow(arrow);
        }
        assert_eq!(edits.arrows.len(), 100);
        edits.add(PixelRegion {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        });
        assert!(edits.regions.is_empty());
        edits.reset();
        assert!(edits.arrows.is_empty());
    }
    #[test]
    fn frames_keep_color_through_undo_redo_and_share_annotation_limit() {
        let region = PixelRegion {
            x: 1,
            y: 2,
            width: 10,
            height: 8,
        };
        let frame = FrameAnnotation {
            style: Default::default(),
            filled: false,
            width: 3,
            area: region,
            color: 0xfacc15,
        };
        let mut edits = RectEdits::default();
        edits.add_frame(frame);
        edits.add(region);
        edits.undo();
        edits.undo();
        assert!(edits.frames.is_empty());
        edits.redo();
        assert_eq!(edits.frames, vec![frame]);
        edits.redo();
        assert_eq!(edits.regions, vec![region]);
        for _ in 0..100 {
            edits.add_frame(frame);
        }
        assert_eq!(edits.regions.len() + edits.frames.len(), 100);
        edits.reset();
        assert!(edits.frames.is_empty());
    }
    #[test]
    fn crop_and_redaction_share_bounded_undo_history() {
        let a = PixelRegion {
            x: 1,
            y: 1,
            width: 4,
            height: 3,
        };
        let b = PixelRegion {
            x: 2,
            width: 2,
            ..a
        };
        let mut edits = RectEdits::default();
        edits.set_crop(Some(a));
        edits.add(b);
        edits.set_crop(Some(b));
        edits.undo();
        assert_eq!(edits.crop, Some(a));
        assert_eq!(edits.regions, vec![b]);
        edits.undo();
        assert!(edits.regions.is_empty());
        assert_eq!(edits.crop, Some(a));
        edits.redo();
        assert_eq!(edits.regions, vec![b]);
        edits.set_crop(None);
        assert!(edits.undone.is_empty());
        for _ in 0..200 {
            edits.set_crop(Some(a));
            edits.set_crop(None);
        }
        assert_eq!(edits.past.len(), 100);
        edits.reset();
        assert!(edits.crop.is_none());
        assert!(edits.regions.is_empty());
    }
    #[test]
    fn redaction_undo_redo_branches_and_stays_bounded() {
        let a = PixelRegion {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        };
        let b = PixelRegion { x: 4, ..a };
        let c = PixelRegion { x: 8, ..a };
        let mut edits = RectEdits::default();
        edits.add(a);
        edits.add(b);
        edits.undo();
        assert_eq!(edits.regions, vec![a]);
        edits.redo();
        assert_eq!(edits.regions, vec![a, b]);
        edits.undo();
        edits.add(c);
        edits.redo();
        assert_eq!(edits.regions, vec![a, c]);
        assert!(edits.undone.is_empty());
        edits.reset();
        for _ in 0..101 {
            edits.add(a);
        }
        assert_eq!(edits.regions.len(), 100);
        for _ in 0..101 {
            edits.undo();
        }
        assert!(edits.regions.is_empty());
        assert_eq!(edits.undone.len(), 100);
        edits.reset();
        edits.redo();
        assert!(edits.regions.is_empty());
    }
}
