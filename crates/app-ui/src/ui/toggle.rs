//! Check boxes, radio buttons and switches. `gpui-base` supplies the keys, the
//! roles and the states for screen readers.
//!
//! Sizes and movement follow GPUI Component 1.1.0 (Apache-2.0, see
//! THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, IconName, Sizable, Size, Theme,
    style::{ThemeStyled as _, is_focus_visible},
    tokens::{alpha, control, space, text},
};
use gpui::{
    AnyElement, App, Axis, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    div, prelude::FluentBuilder as _, px, relative, rems, svg, transparent_black,
};
use gpui_base::{Disableable, LogicalStyledExt as _, StyledExt as _, spring};
use std::rc::Rc;

type OnChange<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

fn focus_of(id: &ElementId, window: &mut Window, cx: &mut App) -> (FocusHandle, bool) {
    let focus = window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let visible = is_focus_visible(&focus, window);
    (focus, visible)
}

/// The box or circle with its check mark. The mark fades in and out.
fn mark(
    id: ElementId,
    size: Size,
    checked: bool,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let motion = cx.theme().motion.control;
    let opacity = spring((id, "mark"), if checked { 1. } else { 0. }, motion, window, cx);
    let color = cx.theme().primary_foreground;
    svg()
        .absolute()
        .top_px()
        .left_px()
        .size(if size == Size::Small { space::X2_5 } else { space::X3 })
        .text_color(if disabled { color.opacity(alpha::DISABLED) } else { color })
        .when(opacity > 0., |mark| mark.path(IconName::Check.path()).opacity(opacity))
}

/// Label and box react to the pointer together.
const GROUP: &str = "toggle";

/// Colors of a box or circle: frame and fill, each at rest, hovered and pressed.
fn paint_box<E: StatefulInteractiveElement + Styled>(
    view: E,
    checked: bool,
    disabled: bool,
    theme: &Theme,
) -> E {
    let rest = if checked {
        (theme.primary, theme.primary)
    } else {
        (theme.muted_foreground, theme.input_background)
    };
    if disabled {
        let fill = if checked { rest.1.opacity(alpha::DISABLED) } else { rest.1 };
        return view.border_color(rest.0.opacity(alpha::DISABLED)).bg(fill);
    }
    let (hovered, pressed) = if checked {
        (
            (theme.primary_hover, theme.primary_hover),
            (theme.primary_active, theme.primary_active),
        )
    } else {
        (
            (theme.foreground, theme.input.opacity(alpha::FIELD_HOVER)),
            (theme.foreground, theme.input.opacity(alpha::FIELD_PRESSED)),
        )
    };
    view.border_color(rest.0)
        .bg(rest.1)
        .group_hover(GROUP, move |style| style.border_color(hovered.0).bg(hovered.1))
        .group_active(GROUP, move |style| style.border_color(pressed.0).bg(pressed.1))
}

/// Edge length, and how far it moves down to center on the first line of its label.
fn mark_size(size: Size) -> (gpui::Rems, gpui::Rems) {
    let edge = if size == Size::Small { space::X3_5 } else { space::X4 };
    let line = text::SM.0 * text::CONTROL_LINE;
    (edge, rems(((line - edge.0) / 2.).max(0.)))
}

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    base: gpui_base::Checkbox,
    label: Option<SharedString>,
    accessibility_label: Option<SharedString>,
    checked: bool,
    disabled: bool,
    size: Size,
    on_change: Option<OnChange<bool>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            base: gpui_base::Checkbox::new(id.clone()),
            id,
            label: None,
            accessibility_label: None,
            checked: false,
            disabled: false,
            size: Size::default(),
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Disableable for Checkbox {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Sizable for Checkbox {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, focused) = focus_of(&self.id, window, cx);
        let (edge, offset) = mark_size(self.size);
        let (checked, disabled) = (self.checked, self.disabled);
        let mark = mark(self.id, self.size, checked, disabled, window, cx);
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        self.base
            .group(GROUP)
            .checked(checked)
            .disabled(disabled)
            .track_focus(&focus)
            .when_some(self.accessibility_label.or_else(|| self.label.clone()), |view, name| {
                view.accessibility_label(name)
            })
            .when_some(self.on_change, |view, on_change| {
                view.on_change(move |next, _, window, cx| {
                    window.prevent_default();
                    on_change(&(next == gpui_base::CheckboxState::Checked), window, cx);
                })
            })
            .h_flex()
            .items_start()
            .gap(space::X2)
            .line_height(relative(1.))
            .control_text(self.size)
            .text_color(theme.foreground)
            .rounded(theme.radius / 2.)
            .when(focused, |view| view.focus_mark(window, cx))
            .child(
                div()
                    .id("box")
                    .relative()
                    .flex_shrink_0()
                    .size(edge)
                    .when(self.label.is_some(), |view| view.mt(offset))
                    .rounded(theme.radius.min(px(4.)))
                    .border_1()
                    .map(|view| paint_box(view, checked, disabled, theme))
                    .child(mark),
            )
            .when_some(self.label, |view, label| {
                view.child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .line_height(relative(text::CONTROL_LINE))
                        .when(disabled, |view| view.text_color(muted))
                        .child(label),
                )
            })
            // A click with the mouse leaves the focus where it is.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
    }
}

/// Radio buttons in a row. Each button's id is its own label.
#[derive(IntoElement)]
pub struct RadioGroup {
    id: ElementId,
    axis: Axis,
    style: StyleRefinement,
    labels: Vec<SharedString>,
    selected: Option<usize>,
    disabled: bool,
    on_change: Option<OnChange<usize>>,
}

impl RadioGroup {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            axis: Axis::Vertical,
            style: StyleRefinement::default(),
            labels: Vec::new(),
            selected: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn layout(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    pub fn children(mut self, labels: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.labels.extend(labels.into_iter().map(Into::into));
        self
    }

    pub fn selected_index(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Disableable for RadioGroup {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Styled for RadioGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for RadioGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.labels.len();
        let radios: Vec<AnyElement> = self
            .labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                radio(
                    label,
                    (index + 1, count),
                    self.selected == Some(index),
                    self.disabled,
                    self.on_change.clone().map(|change| -> OnChange<bool> {
                        Rc::new(move |_, window, cx| change(&index, window, cx))
                    }),
                    window,
                    cx,
                )
            })
            .collect();
        gpui_base::RadioGroup::new(self.id)
            .axis(self.axis)
            .flex()
            .map(|view| match self.axis {
                Axis::Vertical => view.flex_col(),
                Axis::Horizontal => view.items_center().flex_wrap(),
            })
            .gap(space::X3)
            .refine_style(&self.style)
            .children(radios)
    }
}

fn radio(
    label: SharedString,
    (position, count): (usize, usize),
    checked: bool,
    disabled: bool,
    on_change: Option<OnChange<bool>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = ElementId::from(label.clone());
    let (focus, focused) = focus_of(&id, window, cx);
    let (edge, offset) = mark_size(Size::Medium);
    let mark = mark(id.clone(), Size::Medium, checked, disabled, window, cx);
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    gpui_base::Radio::new(id)
        .group(GROUP)
        .checked(checked)
        .disabled(disabled)
        .set_position(position, count)
        .track_focus(&focus)
        .accessibility_label(label.clone())
        .h_flex()
        .items_start()
        .gap_x(space::X2)
        .line_height(relative(1.))
        .control_text(Size::Medium)
        .text_color(theme.foreground)
        .rounded(theme.radius / 2.)
        .when(focused, |view| view.focus_mark(window, cx))
        .child(
            div()
                .id("circle")
                .relative()
                .flex_shrink_0()
                .size(edge)
                .mt(offset)
                .rounded(theme.radius_full())
                .border_1()
                .map(|view| paint_box(view, checked, disabled, theme))
                .child(mark),
        )
        .child(
            div()
                .w_full()
                .line_height(relative(text::CONTROL_LINE))
                .when(disabled, |view| view.text_color(muted))
                .child(label),
        )
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .when_some(on_change, |view, on_change| {
            view.on_change(move |next, _, window, cx| {
                window.prevent_default();
                on_change(&next, window, cx);
            })
        })
        .into_any_element()
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    accessibility_label: Option<SharedString>,
    checked: bool,
    disabled: bool,
    on_change: Option<OnChange<bool>>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            accessibility_label: None,
            checked: false,
            disabled: false,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Disableable for Switch {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, focused) = focus_of(&self.id, window, cx);
        let (width, height) = control::SWITCH;
        let (thumb, inset) = (control::SWITCH_THUMB, control::SWITCH_INSET);
        let travel = if self.checked { width - thumb - inset * 2. } else { Pixels::ZERO };
        let motion = cx.theme().motion.thumb.with_travel(!self.disabled);
        let position = spring((self.id.clone(), "thumb"), travel, motion, window, cx);
        let theme = cx.theme();
        let (track, hovered) = if self.checked {
            (theme.primary, theme.primary_hover)
        } else {
            (theme.switch, theme.switch.blend(theme.foreground.opacity(alpha::LIFT)))
        };
        let radius = if theme.radius >= px(4.) { height } else { theme.radius };
        div().child(
            gpui_base::Switch::new(self.id.clone())
                .group(GROUP)
                .checked(self.checked)
                .disabled(self.disabled)
                .styles(|styles| styles.disabled(|style| style.cursor_not_allowed()))
                .when_some(self.accessibility_label, |view, name| view.accessibility_label(name))
                .when_some(self.on_change, |view, on_change| {
                    view.on_change(move |next, _, window, cx| on_change(&next, window, cx))
                })
                .track_focus(&focus)
                .h_flex()
                .items_start()
                .child(
                    gpui_base::SwitchTrack::new((self.id, "track"))
                        .checked(self.checked)
                        .disabled(self.disabled)
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .w(width)
                        .h(height)
                        .rounded(radius)
                        .border_1()
                        .border_color(transparent_black())
                        .p(inset - px(1.))
                        // Only the track fades: it would show through a faded thumb.
                        .bg(if self.disabled { track.opacity(alpha::DISABLED) } else { track })
                        .when(!self.disabled, |view| {
                            view.group_hover(GROUP, move |style| style.bg(hovered))
                        })
                        .when(focused, |view| view.focus_mark(window, cx))
                        .child(
                            gpui_base::SwitchThumb::new(self.checked)
                                .size(thumb)
                                .inset_s(position, cx)
                                .rounded(radius)
                                .bg(theme.switch_thumb),
                        ),
                ),
        )
    }
}
