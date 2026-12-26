//! Metadata-only fences for a frozen native selection; no polling or pixel copies.
use gpui_kit::{Bounds, DisplayChanges, DisplayEvent, DisplayId, Pixels, Size, Window, px};

pub(super) fn invalidates_selection(event: DisplayEvent) -> bool {
    match event {
        DisplayEvent::Changed { changes, .. } => changes != DisplayChanges::REFRESH_INTERVAL,
        _ => true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SelectionGeometry {
    display: Option<DisplayId>,
    bounds: Bounds<Pixels>,
    viewport: Size<Pixels>,
    scale: f32,
}
impl SelectionGeometry {
    pub(super) fn current(window: &Window) -> Self {
        Self {
            display: window.display_id(),
            bounds: window.bounds(),
            viewport: window.viewport_size(),
            scale: window.scale_factor(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum GeometryCheck {
    Unchanged,
    /// The new window is still on its way to its display; coordinates taken so far are void.
    Settling,
    Changed,
}

/// Ties a selection to the display it was captured from.
///
/// A new fullscreen window is created near its display and moved onto it afterwards, so its
/// first geometry is not a baseline. Only leaving the display after covering it is a change;
/// display events cancel the selection separately, including while the window settles.
#[derive(Clone, Copy, Debug)]
pub(super) struct SelectionFence {
    display: DisplayId,
    target: Bounds<Pixels>,
    geometry: SelectionGeometry,
    settled: bool,
}
impl SelectionFence {
    pub(super) fn new(display: DisplayId, target: Bounds<Pixels>, window: &Window) -> Self {
        Self::from_geometry(display, target, SelectionGeometry::current(window))
    }

    fn from_geometry(
        display: DisplayId,
        target: Bounds<Pixels>,
        geometry: SelectionGeometry,
    ) -> Self {
        let mut fence = Self {
            display,
            target,
            geometry,
            settled: false,
        };
        fence.settled = fence.covered_by(geometry);
        fence
    }

    fn covered_by(&self, now: SelectionGeometry) -> bool {
        let near = |a: Pixels, b: Pixels| (a - b).abs() <= px(1.);
        now.display == Some(self.display)
            && near(now.bounds.origin.x, self.target.origin.x)
            && near(now.bounds.origin.y, self.target.origin.y)
            && near(now.viewport.width, self.target.size.width)
            && near(now.viewport.height, self.target.size.height)
    }

    pub(super) fn check(&mut self, now: SelectionGeometry) -> GeometryCheck {
        if now == self.geometry {
            return GeometryCheck::Unchanged;
        }
        let expected = now.display == Some(self.display) || now.display == self.geometry.display;
        if self.settled || !expected {
            return GeometryCheck::Changed;
        }
        self.settled = self.covered_by(now);
        self.geometry = now;
        GeometryCheck::Settling
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, px, size};

    #[test]
    fn topology_invalidates_added_removed_bounds_and_unknown_changes_but_not_refresh_alone() {
        let id = DisplayId::from(7);
        assert!(invalidates_selection(DisplayEvent::Added(id)));
        assert!(invalidates_selection(DisplayEvent::Removed(id)));
        for changes in [
            DisplayChanges::BOUNDS,
            DisplayChanges::empty(),
            DisplayChanges::all(),
        ] {
            assert!(invalidates_selection(DisplayEvent::Changed { id, changes }));
        }
        assert!(!invalidates_selection(DisplayEvent::Changed {
            id,
            changes: DisplayChanges::REFRESH_INTERVAL,
        }));
    }

    #[test]
    fn selection_requires_original_display_origin_viewport_extent_and_scale() {
        let original = SelectionGeometry {
            display: Some(DisplayId::from(7)),
            bounds: Bounds::new(point(px(-1600.), px(20.)), size(px(1600.), px(900.))),
            viewport: size(px(1600.), px(900.)),
            scale: 1.25,
        };
        let mut changed = original;
        assert_eq!(original, changed);
        changed.viewport.width = px(1599.);
        assert_ne!(original, changed);
        changed = original;
        changed.bounds.origin.x = px(0.);
        assert_ne!(original, changed);
        changed = original;
        changed.scale = 1.5;
        assert_ne!(original, changed);
        changed = original;
        changed.display = Some(DisplayId::from(8));
        assert_ne!(original, changed);
        changed.display = None;
        assert_ne!(original, changed);
    }

    #[test]
    fn a_new_window_may_settle_onto_its_display_once_but_not_leave_it() {
        let id = DisplayId::from(7);
        let target = Bounds::new(point(px(-1600.), px(0.)), size(px(1600.), px(900.)));
        let at = |origin, extent| SelectionGeometry {
            display: Some(id),
            bounds: Bounds::new(origin, extent),
            viewport: extent,
            scale: 1.25,
        };
        // Windows first reports the window frame, then the move, then the size.
        let start = at(point(px(-1600.), px(-4.)), size(px(1590.), px(890.)));
        let moved = at(target.origin, size(px(1590.), px(890.)));
        let covering = at(target.origin, target.size);
        let mut fence = SelectionFence::from_geometry(id, target, start);
        assert_eq!(fence.check(start), GeometryCheck::Unchanged);
        assert_eq!(fence.check(moved), GeometryCheck::Settling);
        assert_eq!(fence.check(covering), GeometryCheck::Settling);
        assert_eq!(fence.check(covering), GeometryCheck::Unchanged);
        for changed in [
            moved,
            SelectionGeometry { scale: 1.5, ..covering },
            SelectionGeometry { display: Some(DisplayId::from(8)), ..covering },
        ] {
            assert_eq!(fence.check(changed), GeometryCheck::Changed);
            // A change never becomes the new baseline.
            assert_eq!(fence.check(changed), GeometryCheck::Changed);
        }
        let mut settling = SelectionFence::from_geometry(id, target, start);
        let elsewhere = SelectionGeometry { display: Some(DisplayId::from(8)), ..start };
        assert_eq!(settling.check(elsewhere), GeometryCheck::Changed);
    }
}
