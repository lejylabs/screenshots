//! Chooses any number of areas on all displays before they become one image. An area may reach
//! across displays, so every overlay shows its part of the same choice.
use super::*;
use app_core::{PixelRegion, ScreenArea};

/// Enough for any picture and small enough to paint with every movement.
const MOST: usize = 50;

/// Shared by the overlays of one selection.
#[derive(Default)]
pub(super) struct AreaPick {
    areas: Vec<ScreenArea>,
    draft: Option<ScreenArea>,
}

pub(super) struct SharedPick {
    pub(super) pick: gpui::Entity<AreaPick>,
    _changed: gpui::Subscription,
}

/// The part of a desktop area on one display, in its pixels.
fn on_display(area: ScreenArea, display: app_core::DisplayGeometry) -> Option<PixelRegion> {
    let axis = |start: i32, length: u32, origin: i32, limit: u32| {
        let low = i64::from(start) - i64::from(origin);
        let high = (low + i64::from(length)).clamp(0, i64::from(limit));
        let low = low.clamp(0, i64::from(limit));
        (low < high).then_some((low as u32, (high - low) as u32))
    };
    let (x, width) = axis(area.x, area.width, display.x, display.width)?;
    let (y, height) = axis(area.y, area.height, display.y, display.height)?;
    Some(PixelRegion { x, y, width, height })
}

/// The desktop area between two positions on one display; both may lie outside of it.
pub(super) fn dragged_area(
    display: app_core::DisplayGeometry,
    from: [f32; 2],
    to: [f32; 2],
    square: bool,
) -> ScreenArea {
    let mut to = to;
    if square {
        let side = (to[0] - from[0]).abs().max((to[1] - from[1]).abs());
        for axis in 0..2 {
            to[axis] = from[axis] + side.copysign(to[axis] - from[axis]);
        }
    }
    let axis = |a: f32, b: f32, origin: i32| {
        let (low, high) = (a.min(b).floor() as i32, a.max(b).ceil() as i32);
        (origin.saturating_add(low), high.saturating_sub(low).max(1) as u32)
    };
    let (x, width) = axis(from[0], to[0], display.x);
    let (y, height) = axis(from[1], to[1], display.y);
    ScreenArea { x, y, width, height }
}

/// Everything outside the areas as few rectangles, so overlapping areas are not dimmed twice.
fn uncovered(size: [u32; 2], areas: &[PixelRegion]) -> Vec<PixelRegion> {
    let mut rows: Vec<u32> = areas
        .iter()
        .flat_map(|area| [area.y, area.y + area.height])
        .chain([0, size[1]])
        .collect();
    rows.sort_unstable();
    rows.dedup();
    let mut left = Vec::new();
    for row in rows.windows(2) {
        let (y, height) = (row[0], row[1] - row[0]);
        let mut spans: Vec<(u32, u32)> = areas
            .iter()
            .filter(|area| area.y <= y && area.y + area.height > y)
            .map(|area| (area.x, area.x + area.width))
            .collect();
        spans.sort_unstable();
        let mut x = 0;
        for (from, to) in spans.into_iter().chain([(size[0], size[0])]) {
            if from > x {
                left.push(PixelRegion { x, y, width: from - x, height });
            }
            x = x.max(to);
        }
    }
    left
}

impl Overlay {
    pub(super) fn share_pick(&mut self, pick: gpui::Entity<AreaPick>, cx: &mut Context<Self>) {
        let changed = cx.observe(&pick, |_, _, cx| cx.notify());
        self.pick = Some(SharedPick { pick, _changed: changed });
    }

    fn display_place(&self) -> Option<app_core::DisplayGeometry> {
        let snapshot = self.snapshot.as_ref()?;
        snapshot
            .display_geometry
            .filter(|place| (place.width, place.height) == (snapshot.width, snapshot.height))
    }

    fn drafted(&self, window: &Window) -> Option<ScreenArea> {
        let (start, end) = (self.drag_start?, self.drag_end);
        if (end.x - start.x).abs().max((end.y - start.y).abs()) < px(selection::CLICK_DISTANCE) {
            return None;
        }
        let viewport = window.viewport_size();
        Some(dragged_area(
            self.display_place()?,
            self.source_position(start, viewport)?,
            self.source_position(end, viewport)?,
            window.modifiers().shift,
        ))
    }

    /// Mouse positions keep arriving here while the button is held, even over other displays.
    pub(super) fn drag_pick(&mut self, window: &Window, cx: &mut Context<Self>) {
        let draft = self.drafted(window);
        if let Some(shared) = &self.pick {
            shared.pick.update(cx, |pick, cx| {
                pick.draft = draft;
                cx.notify();
            });
        }
    }

    /// Adds the dragged area or the clicked window.
    pub(super) fn add_pick(&mut self, end: gpui::Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.drag_end = end;
        let area = self.drafted(window).or_else(|| {
            let snapshot = self.snapshot.as_ref()?;
            let place = self.display_place()?;
            let at = self.source_position(end, window.viewport_size())?;
            let region = selection::target_at(&self.targets, at, [snapshot.width, snapshot.height]);
            Some(ScreenArea {
                x: place.x + region.x as i32,
                y: place.y + region.y as i32,
                width: region.width,
                height: region.height,
            })
        });
        self.drag_start = None;
        if let Some(shared) = &self.pick {
            shared.pick.update(cx, |pick, cx| {
                pick.draft = None;
                if let Some(area) = area.filter(|area| !pick.areas.contains(area))
                    && pick.areas.len() < MOST
                {
                    pick.areas.push(area);
                }
                cx.notify();
            });
        }
    }

    /// Returns false when there was nothing left to take back.
    pub(super) fn undo_pick(&mut self, cx: &mut Context<Self>) -> bool {
        self.drag_start = None;
        self.pick.as_ref().is_some_and(|shared| {
            shared.pick.update(cx, |pick, cx| {
                cx.notify();
                pick.draft.take().is_some() || pick.areas.pop().is_some()
            })
        })
    }

    pub(super) fn finish_pick(&mut self, cx: &mut Context<Self>) {
        let Some(shared) = &self.pick else { return };
        let areas = shared.pick.read(cx).areas.clone();
        if areas.is_empty() {
            return;
        }
        let owner = self.owner.clone();
        let generation = self.selection_generation;
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| {
                    if this.preview_active
                        && (this.capture_generation, this.topology_generation) == generation
                    {
                        let profile = this
                            .shortcut_output()
                            .unwrap_or_else(|| this.output_profile_for_task(Some(1)));
                        this.capture_areas(areas, profile, cx);
                    }
                })
                .ok();
        });
    }

    /// The areas, the window under the pointer, and what to do next.
    pub(super) fn render_pick(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let shared = self.pick.as_ref()?;
        let snapshot = self.snapshot.as_ref()?;
        let place = self.display_place()?;
        let image = [snapshot.width, snapshot.height];
        let viewport = window.viewport_size();
        let scale = viewport.width / px(snapshot.width as f32);
        let pick = shared.pick.read(cx);
        let count = pick.areas.len();
        let draft = pick.draft;
        let areas: Vec<PixelRegion> = pick
            .areas
            .iter()
            .chain(&draft)
            .filter_map(|area| on_display(*area, place))
            .collect();
        let hovered = self
            .pointer
            .filter(|_| self.drag_start.is_none())
            .and_then(|at| self.source_position(at, viewport))
            .map(|at| selection::target_at(&self.targets, at, image))
            .filter(|area| [area.width, area.height] != image);
        let size = draft.and_then(|draft| {
            let shown = on_display(draft, place)?;
            let whole = PixelRegion { width: draft.width, height: draft.height, ..shown };
            Some(selection::size_label(whole, point(px(0.), px(0.)), scale, viewport, cx))
        });
        // A cursor position over another display is not reported to elements, only to the window.
        let view = cx.entity().downgrade();
        let marks = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture || !event.dragging() {
                        return;
                    }
                    view.update(cx, |this, cx| {
                        if this.drag_start.is_some() && !this.carrying {
                            this.drag_end = event.position;
                            this.drag_pick(window, cx);
                        }
                    })
                    .ok();
                });
                selection::paint_areas(
                    window,
                    cx,
                    bounds,
                    &uncovered(image, &areas),
                    &areas,
                    hovered,
                    scale,
                );
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let help = (self.pointer.is_some() && self.drag_start.is_none()).then(|| {
            selection::chip(cx)
                .id("area-pick")
                .relative()
                .mt_4()
                .h(px(36.))
                .gap_2()
                // A click here must not become an area.
                .occlude()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(tr(match count {
                    0 => "Drag areas, also across displays, or click windows · Esc cancels".to_owned(),
                    1 => "1 area · Enter takes it · Backspace removes it".to_owned(),
                    _ => format!("{count} areas · Enter takes them · Backspace removes the last"),
                }))
                .when(count > 0, |chip| {
                    chip.child(workspace::ui_button(
                        cx,
                        "area-pick-done",
                        "Done",
                        false,
                        true,
                        cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.finish_pick(cx)),
                    ))
                })
        });
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_start()
                .justify_center()
                .child(marks)
                .children(size)
                .children(help)
                .into_any_element(),
        )
    }
}

impl CaptureWorkspace {
    pub(super) fn share_area_pick(&mut self, cx: &mut Context<Self>) {
        let pick = cx.new(|_| AreaPick::default());
        for handle in &self.overlays {
            let pick = pick.clone();
            handle
                .update(cx, |overlay, _, cx| {
                    if overlay.snapshot.is_some() {
                        overlay.share_pick(pick, cx);
                    }
                })
                .ok();
        }
    }

    /// Shows on every other display which part of a dragged area it holds.
    pub(super) fn spread_selection(&mut self, area: Option<ScreenArea>, cx: &mut Context<Self>) {
        let editors: Vec<_> = self
            .overlays
            .iter()
            .filter_map(|handle| handle.read(cx).ok()?.editor.clone())
            .collect();
        let mut spans = false;
        for editor in &editors {
            if editor.read(cx).leads() {
                continue;
            }
            let part = area.zip(editor.read(cx).source.display_geometry);
            let part = part.and_then(|(area, place)| on_display(area, place));
            spans |= part.is_some();
            editor.update(cx, |editor, cx| editor.set_reach(part, cx));
        }
        let size = area.filter(|_| spans).map(|area| [area.width, area.height]);
        if let Some(lead) = editors.iter().find(|editor| editor.read(cx).leads()) {
            lead.update(cx, |lead, cx| lead.set_spanning(size, cx));
        }
    }

    pub(super) fn capture_areas(
        &mut self,
        areas: Vec<ScreenArea>,
        profile: CaptureOutputProfile,
        cx: &mut Context<Self>,
    ) {
        if self.capturing || self.output_blocks_capture() || self.quitting {
            return;
        }
        let displays: Vec<CapturedImage> = self
            .overlays
            .iter()
            .filter_map(|handle| {
                let overlay = handle.read(cx).ok()?;
                // A normal selection keeps its frozen display in the editor.
                let editor = overlay.editor.as_ref().map(|editor| &editor.read(cx).source);
                overlay.snapshot.as_ref().or(editor).cloned()
            })
            .collect();
        // The first area names the window, like a single selection does.
        for display in &displays {
            let region = display.display_geometry.and_then(|place| on_display(areas[0], place));
            if let Some(region) = region {
                self.note_selection(display, region);
                break;
            }
        }
        self.close_overlays(cx);
        self.begin_capturing(cx);
        self.capture_display_generation = Some(self.topology_generation);
        let cancel = self.native_capture_cancel.clone().expect("a capture just began");
        let generation = self.capture_generation;
        self.capture_status = "Preparing selection…".into();
        let style = self.style_for(profile);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let shot = app_core::compose_desktop_areas(&displays, &areas, || {
                        cancel.check().is_err()
                    })?;
                    drop(displays);
                    let shot = automatic_style(shot, style);
                    let render = if profile == CaptureOutputProfile::AnnotateFirst {
                        render_frame(&shot)
                    } else {
                        render_thumbnail(&shot)
                    };
                    anyhow::Ok((shot, render))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.capture_generation != generation {
                    return;
                }
                let result = result.and_then(|value| {
                    if let Some(cancel) = &this.native_capture_cancel {
                        cancel.check()?;
                    }
                    Ok(value)
                });
                this.finish_capturing(cx);
                if this.quitting {
                    this.finish_quit_if_idle(cx);
                    return;
                }
                match result {
                    Ok((shot, render)) => {
                        this.capture_status = format!("Selection {}×{}", shot.width, shot.height);
                        this.finish_quick_capture(vec![shot], render, profile, cx);
                    }
                    Err(error) => {
                        tracing::error!(%error, "selection of several areas failed");
                        this.capture_status = format!("Selection failed: {error:#}");
                        this.restore_control(cx);
                        if this.control.is_none() {
                            this.show_control(cx);
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(x: i32, y: i32, width: u32, height: u32) -> app_core::DisplayGeometry {
        app_core::DisplayGeometry {
            x,
            y,
            width,
            height,
            scale_factor: 1.,
            rotation: 0.,
            mac_coordinates: None,
        }
    }

    #[test]
    fn a_drag_reaches_the_next_display_and_each_one_shows_its_part() {
        let (left, right) = (display(-100, 0, 100, 80), display(0, 10, 200, 100));
        let area = dragged_area(left, [90., 70.], [130., 20.], false);
        assert_eq!(area, ScreenArea { x: -10, y: 20, width: 40, height: 50 });
        let part = |x, y, width, height| Some(PixelRegion { x, y, width, height });
        assert_eq!(on_display(area, left), part(90, 20, 10, 50));
        assert_eq!(on_display(area, right), part(0, 10, 30, 50));
        assert_eq!(on_display(area, display(500, 0, 10, 10)), None);
        let square = dragged_area(left, [10., 10.], [30., 5.], true);
        assert_eq!((square.width, square.height, square.y), (20, 20, -10));
    }

    #[test]
    fn the_rest_is_covered_exactly_once() {
        let area = |x, y, width, height| PixelRegion { x, y, width, height };
        for areas in [
            vec![],
            vec![area(0, 0, 20, 10)],
            vec![area(2, 2, 5, 4), area(4, 3, 9, 6)],
            vec![area(0, 0, 3, 10), area(3, 5, 17, 5), area(1, 1, 1, 1)],
        ] {
            let rest = uncovered([20, 10], &areas);
            for y in 0..10 {
                for x in 0..20 {
                    let at = [x as f32, y as f32];
                    let inside = areas.iter().any(|area| selection::contains(*area, at));
                    let dimmed = rest.iter().filter(|area| selection::contains(**area, at)).count();
                    assert_eq!(dimmed, usize::from(!inside), "{x} {y}");
                }
            }
        }
    }
}
