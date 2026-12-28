//! Progress bars. `gpui-base` supplies the role and the value for screen readers.
//!
//! Sizes and movement follow GPUI Component 1.1.0 (Apache-2.0, see
//! THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _,
    tokens::{alpha, control, motion},
};
use gpui::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, relative,
};
use gpui_base::{Transition, transition};
use std::time::Duration;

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
