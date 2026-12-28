//! Sliders and progress bars. `gpui-base` supplies the drag, the keys and the values.
//!
//! Sizes and movement follow GPUI Component 1.1.0 (Apache-2.0, see
//! THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _,
    tokens::{FOCUS_RING_WIDTH, alpha, control, motion, space},
};
use gpui::{
    App, DefiniteLength, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px, relative, rems,
};
pub use gpui_base::slider::{SliderEvent, SliderState};
use gpui_base::{SliderIndicator, SliderThumb, SliderTrack, Transition, spring, transition};
use std::time::Duration;

/// Which thumb the pointer is on or drags.
#[derive(Default)]
struct Pointer {
    over: bool,
    pressed: bool,
}

#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    accessibility_label: Option<SharedString>,
}

impl Slider {
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            accessibility_label: None,
        }
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    /// `focused`: the keys move this thumb.
    fn thumb(
        &self,
        position: DefiniteLength,
        start: bool,
        focused: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let id = self.state.entity_id();
        let name = if start { "slider-start" } else { "slider-end" };
        let pointer = window.use_keyed_state((name, id), cx, |_, _| Pointer::default());
        let active = {
            let pointer = pointer.read(cx);
            focused || pointer.over || pointer.pressed
        };
        let shown = spring(
            ((name, id), "ring"),
            if active { 1. } else { 0. },
            cx.theme().motion.control,
            window,
            cx,
        );
        let press = |pressed: bool| {
            let pointer = pointer.clone();
            move |cx: &mut App| {
                pointer.update(cx, |pointer, cx| {
                    if pointer.pressed != pressed {
                        pointer.pressed = pressed;
                        cx.notify();
                    }
                });
            }
        };
        let (down, up, up_out) = (press(true), press(false), press(false));
        let ring = FOCUS_RING_WIDTH * shown;
        let theme = cx.theme();
        let round = theme.radius_full();
        SliderThumb::new(&self.state)
            .start(start)
            .absolute()
            .top(rems((control::SLIDER_BAR.0 - control::SLIDER_THUMB.0) / 2.))
            .left(position)
            .ml(rems(-control::SLIDER_THUMB.0 / 2.))
            .flex()
            .flex_shrink_0()
            .size(control::SLIDER_THUMB)
            .p(px(1.))
            .rounded(round)
            .bg(theme.slider_bar.opacity(0.5))
            .on_hover(move |over, _, cx| {
                let over = *over;
                pointer.update(cx, |pointer, cx| {
                    if pointer.over != over {
                        pointer.over = over;
                        cx.notify();
                    }
                });
            })
            // The thumb keeps the press for its drag, so it is seen before that.
            .capture_any_mouse_down(move |_, _, cx| down(cx))
            .capture_any_mouse_up(move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
            .child(
                div()
                    .flex_none()
                    .absolute()
                    .inset(-ring)
                    .rounded(round)
                    .border(ring)
                    .border_color(theme.ring.alpha(alpha::FOCUS_RING * shown)),
            )
            .child(div().size_full().flex_shrink_0().rounded(round).bg(theme.slider_thumb))
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.read(cx);
        let (range, part) = (state.value().is_range(), state.percentage());
        let focus = window
            .use_keyed_state(("slider-focus", self.state.entity_id()), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone();
        let focused = focus.is_focused(window);
        let start = range
            .then(|| self.thumb(relative(part.start), true, false, window, cx).into_any_element());
        let end = self.thumb(relative(part.end), false, focused, window, cx);
        let theme = cx.theme();
        let (bar, round) = (theme.slider_bar, theme.radius_full());
        gpui_base::Slider::new(&self.state)
            .track_focus(&focus.tab_stop(true))
            .when_some(self.accessibility_label, |view, name| view.accessibility_label(name))
            .flex()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .child(
                SliderTrack::new(&self.state)
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .h(space::X6)
                    .w_full()
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            .w_full()
                            .h(control::SLIDER_BAR)
                            .rounded(round)
                            .bg(bar.opacity(alpha::TRACK))
                            .active(|style| style.bg(bar.opacity(alpha::TRACK * 2.)))
                            .child(
                                div()
                                    .absolute()
                                    .h_full()
                                    .left(relative(part.start))
                                    .right(relative(1. - part.end))
                                    .rounded(round)
                                    .bg(bar),
                            )
                            .children(start)
                            .child(end),
                    ),
            )
    }
}

/// How much of a known amount is done, in percent.
#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    value: f32,
}

impl Progress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.,
        }
    }

    pub fn value(mut self, percent: f32) -> Self {
        self.value = percent;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let travel = Transition::new(Duration::from_millis(motion::NORMAL))
            .easing(cx.theme().motion.travel.clone());
        let shown = transition((self.id.clone(), "indicator"), self.value, travel, window, cx);
        let theme = cx.theme();
        let bar = theme.progress_bar;
        let radius = theme.radius_full().min(control::PROGRESS / 2.);
        gpui_base::Progress::new(self.id)
            .value(self.value)
            .relative()
            .w_full()
            .h(control::PROGRESS)
            .rounded(radius)
            .child(
                gpui_base::ProgressTrack::new()
                    .absolute()
                    .size_full()
                    .rounded(radius)
                    .bg(bar.opacity(alpha::TRACK)),
            )
            .child(
                gpui_base::ProgressIndicator::new()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative((shown / 100.).clamp(0., 1.)))
                    .rounded(radius)
                    .bg(bar),
            )
    }
}
