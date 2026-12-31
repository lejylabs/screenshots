//! Region-picking chrome shared by the capture overlay and the frozen editor.
//! Everything here paints from session pixels on invalidation; nothing is cached or polled.
use app_core::{CapturedImage, PixelRegion, WindowInfo};
use crate::ui::ActiveTheme as _;
use gpui::{App, Bounds, IntoElement, Pixels, Point, Window, div, point, prelude::*, px, rgb, rgba, size};
use std::sync::atomic::{AtomicI64, Ordering};

/// Pointer travel below this distance is a click, not a drag.
pub(super) const CLICK_DISTANCE: f32 = 4.0;
/// A quick click may slip this far. Otherwise it would take a tiny area instead of the outlined
/// window or display.
const SLIP_DISTANCE: f32 = 24.0;
const QUICK_CLICK: std::time::Duration = std::time::Duration::from_millis(400);
/// A small area that is drawn on purpose has at least this width and height.
const SMALLEST_SIDE: f32 = 5.0;

/// The left button is held while an area is chosen. What is no drag takes the window or display
/// that was under the pointer when the button went down.
#[derive(Clone, Copy)]
pub(super) struct Press {
    at: std::time::Instant,
    slow: bool,
}

impl Press {
    pub(super) fn new() -> Self {
        Self { at: std::time::Instant::now(), slow: false }
    }

    /// Only movements decide, so what is outlined is also what a release takes.
    pub(super) fn moved(&mut self) {
        self.slow |= self.at.elapsed() >= QUICK_CLICK;
    }

    pub(super) fn drags(self, start: [f32; 2], end: [f32; 2]) -> bool {
        let [width, height] = [0, 1].map(|axis| (end[axis] - start[axis]).abs());
        width.max(height) >= SLIP_DISTANCE || self.slow && width.min(height) >= SMALLEST_SIDE
    }
}

const MAGNIFIER_EDGE: f32 = 150.0;
/// Source pixels along one edge of the magnifier, always odd. Kept until the program ends.
static MAGNIFIER_CELLS: AtomicI64 = AtomicI64::new(15);
/// Laid over everything outside the area; light enough to still read what is there.
pub(super) const DIM: u32 = 0x00000059;
const MAGNIFIER_LABEL: f32 = 26.0;
const MAGNIFIER_OFFSET: f32 = 24.0;
const SMALLEST_TARGET: u32 = 24;
const MAX_TARGETS: usize = 2048;
const HANDLE: f32 = 8.0;

/// Visible windows on the captured display and their controls, in source pixels. The order stays:
/// the first one containing a point is the one to offer. `own_process` also leaves out windows of
/// this program and untitled ones, for lists that contain more than what is in the picture.
pub(super) fn window_targets(
    windows: &[WindowInfo],
    source: &CapturedImage,
    own_process: Option<u32>,
) -> Vec<PixelRegion> {
    let Some(geometry) = source.display_geometry else {
        return Vec::new();
    };
    // Quartz reports window bounds in points; other adapters report physical pixels.
    let factor = if geometry.mac_coordinates.is_some() {
        f64::from(geometry.scale_factor)
    } else {
        1.0
    };
    let axis = |start: i32, length: u32, origin: i32, limit: u32| {
        let low = (f64::from(start) - f64::from(origin)) * factor;
        let high = low + f64::from(length) * factor;
        let low = low.clamp(0.0, f64::from(limit)).round() as u32;
        let high = high.clamp(0.0, f64::from(limit)).round() as u32;
        (low, high - low)
    };
    windows
        .iter()
        .filter(|window| {
            !window.is_minimized
                && own_process
                    .is_none_or(|own| window.pid != own && !window.title.trim().is_empty())
        })
        .filter_map(|window| {
            let (x, width) = axis(window.x, window.width, geometry.x, source.width);
            let (y, height) = axis(window.y, window.height, geometry.y, source.height);
            let area = PixelRegion { x, y, width, height };
            // What contains a tiny control is offered instead.
            (width.min(height) >= 8 && width.max(height) >= SMALLEST_TARGET).then_some(area)
        })
        .take(MAX_TARGETS)
        .collect()
}

/// The control or window under a source pixel, or the whole display over empty desktop.
pub(super) fn target_at(targets: &[PixelRegion], at: [f32; 2], image: [u32; 2]) -> PixelRegion {
    targets
        .iter()
        .copied()
        .find(|area| contains(*area, at))
        .unwrap_or(PixelRegion {
            x: 0,
            y: 0,
            width: image[0],
            height: image[1],
        })
}

pub(super) fn contains(area: PixelRegion, at: [f32; 2]) -> bool {
    at[0] >= area.x as f32
        && at[1] >= area.y as f32
        && at[0] < (area.x + area.width) as f32
        && at[1] < (area.y + area.height) as f32
}

/// Which edges a crop drag moves: -1 low edge, 1 high edge, 0 neither. `[0, 0]` moves the area.
pub(super) type Grip = [i8; 2];

const GRIPS: [Grip; 8] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
    [-1, 0],
];

fn grip_position(area: PixelRegion, grip: Grip) -> [f32; 2] {
    let place = |start: u32, length: u32, side: i8| {
        start as f32 + length as f32 * (f32::from(side) + 1.0) / 2.0
    };
    [
        place(area.x, area.width, grip[0]),
        place(area.y, area.height, grip[1]),
    ]
}

/// The grip under a source position; the inside of the area moves it.
pub(super) fn grip_at(area: PixelRegion, at: [f32; 2], tolerance: f32) -> Option<Grip> {
    GRIPS
        .into_iter()
        .map(|grip| {
            let position = grip_position(area, grip);
            (grip, (position[0] - at[0]).hypot(position[1] - at[1]))
        })
        .filter(|(_, distance)| *distance <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(grip, _)| grip)
        .or_else(|| contains(area, at).then_some([0, 0]))
}

pub(super) fn grip_cursor(grip: Grip) -> gpui::CursorStyle {
    match grip {
        [0, 0] => gpui::CursorStyle::OpenHand,
        [0, _] => gpui::CursorStyle::ResizeUpDown,
        [_, 0] => gpui::CursorStyle::ResizeLeftRight,
        [x, y] if x == y => gpui::CursorStyle::ResizeUpLeftDownRight,
        _ => gpui::CursorStyle::ResizeUpRightDownLeft,
    }
}

/// Move or resize without leaving the image; dragged edges may cross their opposite edge.
pub(super) fn adjust(area: PixelRegion, grip: Grip, delta: [f32; 2], image: [u32; 2]) -> PixelRegion {
    let axis = |start: u32, length: u32, side: i8, delta: f32, limit: u32| {
        let delta = if delta.is_finite() { delta.round() as i64 } else { 0 };
        let (low, high) = (i64::from(start), i64::from(start) + i64::from(length));
        let limit = i64::from(limit);
        let (a, b) = match side {
            -1 => ((low + delta).clamp(0, limit), high),
            1 => (low, (high + delta).clamp(0, limit)),
            _ => {
                let moved = delta.clamp(-low, limit - high);
                (low + moved, high + moved)
            }
        };
        let (mut a, mut b) = (a.min(b), a.max(b));
        if a == b {
            if b < limit { b += 1 } else { a -= 1 }
        }
        (a as u32, (b - a) as u32)
    };
    let whole = grip == [0, 0];
    let (x, width) = if whole || grip[0] != 0 {
        axis(area.x, area.width, grip[0], delta[0], image[0])
    } else {
        (area.x, area.width)
    };
    let (y, height) = if whole || grip[1] != 0 {
        axis(area.y, area.height, grip[1], delta[1], image[1])
    } else {
        (area.y, area.height)
    };
    PixelRegion {
        x,
        y,
        width,
        height,
    }
}

fn area_bounds(area: PixelRegion, origin: Point<Pixels>, scale: f32) -> Bounds<Pixels> {
    Bounds {
        origin: origin + point(px(area.x as f32 * scale), px(area.y as f32 * scale)),
        size: size(
            px(area.width as f32 * scale),
            px(area.height as f32 * scale),
        ),
    }
}

/// Whether an area reaches every edge, allowing for rounding at fractional display scales.
fn fills(area: Bounds<Pixels>, image: Bounds<Pixels>) -> bool {
    area.left() <= image.left() + px(1.)
        && area.top() <= image.top() + px(1.)
        && area.right() >= image.right() - px(1.)
        && area.bottom() >= image.bottom() - px(1.)
}

/// A frame line around `area`, `distance` outside of it. At an edge of the display it moves inside,
/// where `room` leaves space for the lines beyond it.
fn frame_line(
    area: Bounds<Pixels>,
    image: Bounds<Pixels>,
    distance: Pixels,
    room: Pixels,
) -> Bounds<Pixels> {
    area.inset(-distance).intersect(&image.inset(room))
}

/// Dim everything outside `area`, then frame it. `handles` marks an adjustable selection and
/// `spans` one that goes on over another display, which has no line where the displays meet.
pub(super) fn paint_area(
    window: &mut Window,
    cx: &App,
    image: Bounds<Pixels>,
    area: PixelRegion,
    scale: f32,
    handles: bool,
    spans: bool,
) {
    let dim = rgba(DIM);
    let inner = area_bounds(area, image.origin, scale).intersect(&image);
    let (left, top, right, bottom) = (inner.left(), inner.top(), inner.right(), inner.bottom());
    // With no window under the pointer the whole display is offered. Nothing is outside it to
    // dim, so without this the overlay looks absent.
    let whole = !handles && fills(inner, image);
    if whole {
        window.paint_quad(gpui::fill(image, dim));
    }
    for (from, to) in [
        (image.origin, point(image.right(), top)),
        (point(image.left(), bottom), point(image.right(), image.bottom())),
        (point(image.left(), top), point(left, bottom)),
        (point(right, top), point(image.right(), bottom)),
    ] {
        if to.x > from.x && to.y > from.y {
            window.paint_quad(gpui::fill(Bounds::from_corners(from, to), dim));
        }
    }
    let theme = crate::theme::current(cx);
    // A dark companion line keeps the frame visible on any content.
    for (distance, width, room, color) in [
        (px(3.), px(1.), px(0.), rgba(0x000000a0)),
        (px(2.), px(2.), px(1.), rgb(theme.capture)),
    ] {
        let line = if spans && !whole {
            inner.inset(-distance)
        } else {
            frame_line(inner, image, distance, room)
        };
        window.paint_quad(gpui::outline(line, color, gpui::BorderStyle::Solid).border_widths(width));
    }
    if handles {
        for grip in GRIPS {
            let position = grip_position(area, grip);
            let center = image.origin + point(px(position[0] * scale), px(position[1] * scale));
            let bounds = Bounds::centered_at(center, size(px(HANDLE), px(HANDLE)));
            window.paint_quad(gpui::fill(bounds.inset(px(-1.)), rgb(theme.capture)));
            window.paint_quad(gpui::fill(bounds, rgb(0xffffff)));
        }
    }
}

/// Several areas at once: dims `outside`, frames every area and hints at the hovered window.
#[cfg(target_os = "windows")]
pub(super) fn paint_areas(
    window: &mut Window,
    cx: &App,
    image: Bounds<Pixels>,
    outside: &[PixelRegion],
    areas: &[PixelRegion],
    hovered: Option<PixelRegion>,
    scale: f32,
) {
    for area in outside {
        window.paint_quad(gpui::fill(area_bounds(*area, image.origin, scale), rgba(DIM)));
    }
    let color = rgb(crate::theme::current(cx).capture);
    let framed = areas.iter().map(|area| (*area, px(2.)));
    for (area, width) in framed.chain(hovered.map(|area| (area, px(1.)))) {
        let bounds = area_bounds(area, image.origin, scale);
        for (inset, width, color) in [(px(-1.) - width, px(1.), rgba(0x000000a0)), (-width, width, color)] {
            window.paint_quad(
                gpui::outline(bounds.inset(inset), color, gpui::BorderStyle::Solid).border_widths(width),
            );
        }
    }
}

/// The mouse wheel shows fewer pixels larger, or more of them.
pub(super) fn zoom_magnifier(closer: bool) {
    let cells = MAGNIFIER_CELLS.load(Ordering::Relaxed);
    let cells = (cells + if closer { -2 } else { 2 }).clamp(7, 29);
    MAGNIFIER_CELLS.store(cells, Ordering::Relaxed);
}

/// Where a drag starts after its whole area moved with the pointer, kept inside the display.
pub(super) fn carry(start: [f32; 2], from: [f32; 2], to: [f32; 2], limit: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|axis| {
        (start[axis] + to[axis] - from[axis]).clamp(0.0, limit[axis].max(0.0))
    })
}

/// Arrow keys move the real pointer, so hovering, dragging and the magnifier follow by themselves.
pub(super) fn step_pointer(_delta: [f32; 2]) {
    // Tests must not touch the mouse of whoever runs them.
    #[cfg(all(target_os = "windows", not(test)))]
    app_core::move_pointer(_delta[0] as i32, _delta[1] as i32);
}

/// Neighboring cells of one color as (first cell, length, color), so that flat areas, which are
/// most of a desktop, cost one quad per row instead of one per pixel.
fn runs(colors: impl Iterator<Item = u32>) -> Vec<(i64, i64, u32)> {
    let mut runs: Vec<(i64, i64, u32)> = Vec::new();
    for (cell, color) in (0..).zip(colors) {
        match runs.last_mut() {
            Some((_, length, last)) if *last == color => *length += 1,
            _ => runs.push((cell, 1, color)),
        }
    }
    runs
}

fn magnifier_origin(pointer: Point<Pixels>, viewport: gpui::Size<Pixels>) -> Point<Pixels> {
    let place = |at: Pixels, extent: f32, limit: Pixels| {
        let after = at + px(MAGNIFIER_OFFSET);
        if after + px(extent) <= limit {
            after
        } else {
            (at - px(MAGNIFIER_OFFSET + extent)).max(px(0.))
        }
    };
    point(
        place(pointer.x, MAGNIFIER_EDGE, viewport.width),
        place(pointer.y, MAGNIFIER_EDGE + MAGNIFIER_LABEL, viewport.height),
    )
}

/// Exact source pixels around the pointer plus coordinates and color. `at` is a source position.
pub(super) fn magnifier(
    source: &CapturedImage,
    pointer: Point<Pixels>,
    at: [f32; 2],
    viewport: gpui::Size<Pixels>,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = crate::theme::current(cx);
    let accent = theme.capture;
    let center = [
        (at[0].floor() as i64).clamp(0, i64::from(source.width.max(1)) - 1),
        (at[1].floor() as i64).clamp(0, i64::from(source.height.max(1)) - 1),
    ];
    let pixels = source.pixels.clone();
    let [red, green, blue, _] = pixels.get_pixel(center[0] as u32, center[1] as u32).0;
    let origin = magnifier_origin(pointer, viewport);
    let cells = MAGNIFIER_CELLS.load(Ordering::Relaxed);
    let edge = MAGNIFIER_EDGE / cells as f32;
    div()
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .w(px(MAGNIFIER_EDGE))
        .rounded(px(theme.radius))
        .overflow_hidden()
        .bg(rgb(theme.surface))
        .shadow_lg()
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let cell = |column: i64, row: i64| Bounds {
                        origin: bounds.origin
                            + point(
                                px(column as f32 * edge),
                                px(row as f32 * edge),
                            ),
                        size: size(px(edge), px(edge)),
                    };
                    let middle = cells / 2;
                    let strip = |column: i64, row: i64, columns: i64, rows: i64| {
                        Bounds::from_corners(
                            cell(column, row).origin,
                            cell(column + columns, row + rows).origin,
                        )
                    };
                    for row in 0..cells {
                        let colors = (0..cells).map(|column| {
                            let (x, y) = (center[0] + column - middle, center[1] + row - middle);
                            u32::try_from(x)
                                .ok()
                                .zip(u32::try_from(y).ok())
                                .and_then(|(x, y)| pixels.get_pixel_checked(x, y))
                                .map_or(0, |pixel| {
                                    let [r, g, b, _] = pixel.0.map(u32::from);
                                    r << 16 | g << 8 | b
                                })
                        });
                        for (column, length, color) in runs(colors) {
                            window.paint_quad(gpui::fill(strip(column, row, length, 1), rgb(color)));
                        }
                    }
                    // The pointer's row and column, to line an edge up with what is on screen.
                    for arm in [
                        strip(0, middle, middle, 1),
                        strip(middle + 1, middle, middle, 1),
                        strip(middle, 0, 1, middle),
                        strip(middle, middle + 1, 1, middle),
                    ] {
                        window.paint_quad(gpui::fill(arm, rgba(accent << 8 | 0x4b)));
                    }
                    for line in 1..cells {
                        let offset = px(line as f32 * edge);
                        for (from, extent) in [
                            (point(offset, px(0.)), size(px(1.), px(MAGNIFIER_EDGE))),
                            (point(px(0.), offset), size(px(MAGNIFIER_EDGE), px(1.))),
                        ] {
                            window.paint_quad(gpui::fill(
                                Bounds { origin: bounds.origin + from, size: extent },
                                rgba(0x80808040),
                            ));
                        }
                    }
                    let target = cell(middle, middle);
                    for (inset, color) in [(-2., rgb(0x000000)), (-1., rgb(0xffffff))] {
                        window.paint_quad(gpui::outline(
                            target.inset(px(inset)),
                            color,
                            gpui::BorderStyle::Solid,
                        ));
                    }
                },
            )
            .w(px(MAGNIFIER_EDGE))
            .h(px(MAGNIFIER_EDGE)),
        )
        .child(
            div()
                .h(px(MAGNIFIER_LABEL))
                .px_2()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.))
                .text_color(rgb(theme.text))
                .child(format!("{}, {}", center[0], center[1]))
                .child(format!("#{red:02X}{green:02X}{blue:02X}")),
        )
}

/// Diagonal and angle of a measured area.
fn slope(area: PixelRegion) -> (f64, f64) {
    let (width, height) = (f64::from(area.width), f64::from(area.height));
    (width.hypot(height), height.atan2(width).to_degrees())
}

/// Pixels between two marks of the ruler, so that marks never run together.
fn ruler_step(scale: f32) -> u32 {
    [1, 5, 10, 50, 100].into_iter().find(|step| *step as f32 * scale >= 4.).unwrap_or(500)
}

/// Marks along the upper and left edge of a measured area.
pub(super) fn paint_ruler(
    window: &mut Window,
    cx: &App,
    image: Bounds<Pixels>,
    area: PixelRegion,
    scale: f32,
) {
    let inner = area_bounds(area, image.origin, scale);
    let color = rgb(crate::theme::current(cx).capture);
    let step = ruler_step(scale);
    let mark = |index: u32| {
        let length = if index.is_multiple_of(10) {
            12.
        } else if index.is_multiple_of(5) {
            8.
        } else {
            4.
        };
        (px((index * step) as f32 * scale), px(length))
    };
    for index in 1..area.width.div_ceil(step) {
        let (at, length) = mark(index);
        let from = inner.origin + point(at, px(0.));
        let length = length.min(inner.size.height);
        window.paint_quad(gpui::fill(Bounds::new(from, size(px(1.), length)), color));
    }
    for index in 1..area.height.div_ceil(step) {
        let (at, length) = mark(index);
        let from = inner.origin + point(px(0.), at);
        let length = length.min(inner.size.width);
        window.paint_quad(gpui::fill(Bounds::new(from, size(length, px(1.))), color));
    }
}

/// Everything a ruler tells: size, diagonal and angle.
pub(super) fn ruler_label(
    area: PixelRegion,
    scale: f32,
    viewport: gpui::Size<Pixels>,
    cx: &App,
) -> impl IntoElement + use<> {
    let (diagonal, angle) = slope(area);
    let text = format!("{} × {} · ↘ {diagonal:.1} · ∠ {angle:.1}°", area.width, area.height);
    area_label(area, text, 220., Point::default(), scale, viewport, cx)
}

/// Small readout beside a selection, kept inside the viewport.
pub(super) fn size_label(
    area: PixelRegion,
    origin: Point<Pixels>,
    scale: f32,
    viewport: gpui::Size<Pixels>,
    cx: &App,
) -> impl IntoElement + use<> {
    let text = format!("{} × {}", area.width, area.height);
    area_label(area, text, 96., origin, scale, viewport, cx)
}

fn area_label(
    area: PixelRegion,
    text: String,
    width: f32,
    origin: Point<Pixels>,
    scale: f32,
    viewport: gpui::Size<Pixels>,
    cx: &App,
) -> impl IntoElement + use<> {
    let bounds = area_bounds(area, origin, scale);
    let height = px(24.);
    let above = bounds.top() - height - px(6.);
    let top = if above >= px(0.) {
        above
    } else {
        (bounds.top() + px(6.)).min(viewport.height - height)
    };
    chip(cx)
        .absolute()
        .left(bounds.left().clamp(px(0.), (viewport.width - px(width)).max(px(0.))))
        .top(top)
        .h(height)
        .child(text)
}

pub(super) fn chip(cx: &App) -> gpui::Div {
    let theme = crate::theme::current(cx);
    div()
        .px_2()
        .flex()
        .items_center()
        .rounded(px(theme.radius))
        .bg(cx.theme().colors.popover)
        .border_1()
        .border_color(rgb(theme.border))
        .text_size(px(12.))
        .text_color(rgb(theme.text))
        .whitespace_nowrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_ruler_knows_diagonal_angle_and_readable_marks() {
        let (diagonal, angle) = slope(area(5, 5, 300, 400));
        assert_eq!(diagonal, 500.);
        assert!((angle - 53.13).abs() < 0.01);
        assert_eq!([8., 1., 0.5, 0.1, 0.01].map(ruler_step), [1, 5, 10, 50, 500]);
    }

    #[test]
    fn a_whole_display_is_recognized_at_fractional_scales() {
        for (width, height, factor) in [(1920, 1080, 1.0_f32), (2560, 1440, 1.25), (3839, 2159, 1.75)] {
            let viewport = size(px((width as f32 / factor).round()), px((height as f32 / factor).round()));
            let image = Bounds { origin: Point::default(), size: viewport };
            let scale = viewport.width / px(width as f32);
            assert!(fills(area_bounds(area(0, 0, width, height), image.origin, scale), image));
            assert!(!fills(area_bounds(area(0, 0, width, height - 40), image.origin, scale), image));
        }
    }

    #[test]
    fn a_quick_click_may_slip_and_a_slow_drag_may_be_small() {
        let mut press = Press::new();
        let drags = |press: Press, width: f32, height: f32| press.drags([50., 50.], [50. + width, 50. - height]);
        press.moved();
        assert!(!drags(press, 13., 7.) && drags(press, 24., 0.) && drags(press, 0., 24.));
        press.at -= QUICK_CLICK;
        assert!(!drags(press, 13., 7.), "nothing changes without a movement");
        press.moved();
        assert!(drags(press, 13., 7.) && drags(press, 5., 5.));
        assert!(!drags(press, 13., 4.) && !drags(press, 0., 0.));
    }

    #[test]
    fn the_frame_stays_on_the_display_at_every_edge() {
        let image = Bounds { origin: Point::default(), size: size(px(1000.), px(500.)) };
        let lines = |x, y, width, height| {
            let area = area_bounds(area(x, y, width, height), image.origin, 1.);
            [(px(3.), px(0.)), (px(2.), px(1.))].map(|(distance, room)| {
                let line = frame_line(area, image, distance, room);
                [line.left(), line.top(), line.right(), line.bottom()].map(f32::from)
            })
        };
        assert_eq!(lines(100, 100, 50, 50), [[97., 97., 153., 153.], [98., 98., 152., 152.]]);
        // The whole display, and a maximized window above a taskbar.
        assert_eq!(lines(0, 0, 1000, 500), [[0., 0., 1000., 500.], [1., 1., 999., 499.]]);
        assert_eq!(lines(0, 0, 1000, 450), [[0., 0., 1000., 453.], [1., 1., 999., 452.]]);
        assert_eq!(lines(1, 1, 100, 100)[1], [1., 1., 103., 103.]);
    }

    fn area(x: u32, y: u32, width: u32, height: u32) -> PixelRegion {
        PixelRegion {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn targets_clip_to_the_display_and_skip_own_hidden_and_untitled_windows() {
        let window = |title: &str, pid, x, width, is_minimized| WindowInfo {
            id: title.into(),
            pid,
            title: title.into(),
            app_name: String::new(),
            x,
            y: 10,
            width,
            height: 50,
            is_minimized,
        };
        #[cfg_attr(target_os = "macos", allow(unused_mut))]
        let mut source = CapturedImage {
            desktop_layout: None,
            display_id: "1".into(),
            window_id: None,
            width: 200,
            height: 100,
            pixels: Arc::new(image::RgbaImage::new(200, 100)),
            png_path: Default::default(),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: Some(app_core::DisplayGeometry {
                x: -200,
                y: 0,
                width: 200,
                height: 100,
                scale_factor: 1.5,
                rotation: 0.,
                mac_coordinates: None,
            }),
        };
        let windows = [
            window("top", 1, -250, 100, false),
            window("own", 7, -200, 100, false),
            window("minimized", 1, -200, 100, true),
            window(" ", 1, -200, 100, false),
            window("other display", 1, 5, 100, false),
            window("lower", 1, -180, 400, false),
        ];
        let targets = window_targets(&windows, &source, Some(7));
        assert_eq!(targets, [area(0, 10, 50, 50), area(20, 10, 180, 50)]);
        assert_eq!(target_at(&targets, [30., 20.], [200, 100]), targets[0]);
        assert_eq!(target_at(&targets, [60., 20.], [200, 100]), targets[1]);
        assert_eq!(
            target_at(&targets, [60., 5.], [200, 100]),
            area(0, 0, 200, 100)
        );
        // A list made for the picture is taken as it is, except for minimized windows.
        assert_eq!(window_targets(&windows, &source, None).len(), 4);
        source.display_geometry = None;
        assert!(window_targets(&windows, &source, None).is_empty());
    }

    #[test]
    fn grips_move_and_resize_inside_the_image() {
        let start = area(20, 30, 40, 20);
        assert_eq!(grip_at(start, [20., 30.], 6.), Some([-1, -1]));
        assert_eq!(grip_at(start, [60., 40.], 6.), Some([1, 0]));
        assert_eq!(grip_at(start, [40., 41.], 6.), Some([0, 0]));
        assert_eq!(grip_at(start, [90., 90.], 6.), None);
        let image = [100, 80];
        assert_eq!(adjust(start, [0, 0], [500., -500.], image), area(60, 0, 40, 20));
        assert_eq!(adjust(start, [1, 1], [500., 5.], image), area(20, 30, 80, 25));
        assert_eq!(adjust(start, [-1, 0], [-5., 9.], image), area(15, 30, 45, 20));
        assert_eq!(adjust(start, [-1, 0], [50., 0.], image), area(60, 30, 10, 20));
        assert_eq!(adjust(start, [1, 0], [-40., 0.], image).width, 1);
        assert_eq!(adjust(start, [0, 0], [f32::NAN, f32::INFINITY], image), start);
    }

    #[test]
    fn a_carried_area_keeps_its_size_until_it_meets_the_edge() {
        let limit = [100., 80.];
        assert_eq!(carry([20., 20.], [50., 40.], [60., 35.], limit), [30., 15.]);
        assert_eq!(carry([5., 70.], [50., 40.], [30., 60.], limit), [0., 80.]);
    }

    #[test]
    fn magnifier_zoom_stays_odd_and_bounded() {
        for closer in [true, false] {
            for _ in 0..20 {
                zoom_magnifier(closer);
            }
            let cells = MAGNIFIER_CELLS.load(Ordering::Relaxed);
            assert_eq!(cells, if closer { 7 } else { 29 });
        }
        MAGNIFIER_CELLS.store(15, Ordering::Relaxed);
    }

    #[test]
    fn equal_neighbors_become_one_run() {
        assert_eq!(runs([1, 1, 2, 1].into_iter()), [(0, 2, 1), (2, 1, 2), (3, 1, 1)]);
        assert!(runs(std::iter::empty()).is_empty());
    }

    #[test]
    fn magnifier_stays_inside_the_viewport() {
        let viewport = size(px(400.), px(300.));
        for pointer in [point(px(0.), px(0.)), point(px(399.), px(299.)), point(px(200.), px(150.))] {
            let origin = magnifier_origin(pointer, viewport);
            assert!(origin.x >= px(0.) && origin.y >= px(0.));
            assert!(origin.x + px(MAGNIFIER_EDGE) <= viewport.width);
            assert!(origin.y + px(MAGNIFIER_EDGE + MAGNIFIER_LABEL) <= viewport.height);
        }
    }
}
