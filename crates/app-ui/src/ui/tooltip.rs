//! Short explanations next to what the pointer rests on.
//!
//! Timing between triggers and the handover animation are adapted from GPUI
//! Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _,
    root::WindowState,
    style::shadow,
    tokens::{motion, space, text},
};
use gpui::{
    AnyElement, AnyView, App, AppContext as _, AvailableSpace, Bounds, Context, ElementId,
    GlobalElementId, IntoElement, MouseButton, ParentElement, Pixels, Render, SharedString, Size,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px, size,
};
use gpui_base::{
    ElementExt, StyledExt as _, TooltipRequest, TooltipTransition,
    animation::{EffectTransition, ease_in_out_cubic, ease_out_cubic},
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

pub struct Tooltip(SharedString);

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }

    pub fn build(self, _: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| self).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().child(
            gpui_base::Tooltip::new("tooltip-popup")
                .h_flex()
                .font_family(theme.font_family)
                .m(space::X3)
                .bg(theme.popover)
                .text_color(theme.foreground)
                .border_1()
                .border_color(theme.border)
                .shadow(shadow([(4., 6., -1.), (2., 4., -2.)], 1.))
                .rounded(theme.radius)
                .py(space::HALF)
                .px(space::X2)
                .text_size(text::SM)
                .child(div().min_w_0().overflow_hidden().child(self.0.clone())),
        )
    }
}

#[derive(Default)]
struct Motion {
    drawn: Option<Size<Pixels>>,
    switched_from: Option<(usize, Size<Pixels>)>,
}

impl Motion {
    /// The size at the start of this handover, which stays the same for its frames.
    fn switched_from(&mut self, epoch: usize) -> Option<Size<Pixels>> {
        match self.switched_from {
            Some((switch, size)) if switch == epoch => Some(size),
            _ => {
                self.switched_from = self.drawn.map(|size| (epoch, size));
                self.drawn
            }
        }
    }
}

/// Fades a tooltip in, and lets it glide from one button of a row to the next.
pub(super) fn renderer()
-> impl Fn(AnyView, TooltipTransition, &mut Window, &mut App) -> AnyElement + 'static {
    let motion = Rc::new(RefCell::new(Motion::default()));
    move |content, transition, window, cx| {
        let record = {
            let motion = motion.clone();
            move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
                motion.borrow_mut().drawn = Some(bounds.size);
            }
        };
        let (epoch, previous, current) = match transition {
            TooltipTransition::Enter { epoch } => {
                return EffectTransition::new(Duration::from_millis(motion::TOOLTIP))
                    .ease(ease_out_cubic)
                    .slide_y(px(4.), px(0.))
                    .fade(0., 1.)
                    .apply(
                        div().child(content).on_prepaint(record),
                        ElementId::NamedInteger("tooltip-enter".into(), epoch as u64),
                    )
                    .into_any_element();
            }
            TooltipTransition::Switch { epoch, previous, current } => (epoch, previous, current),
        };
        if (current.origin.y - previous.origin.y).abs() >= px(10.) {
            return div().child(content).on_prepaint(record).into_any_element();
        }
        let resize = motion
            .borrow_mut()
            .switched_from(epoch)
            .map(|from| (from, natural_size(&content, window, cx)))
            .filter(|(from, to)| from != to);
        EffectTransition::new(Duration::from_millis(motion::TOOLTIP_MOVE))
            .ease(ease_in_out_cubic)
            .slide_x(previous.center().x - current.center().x, px(0.))
            .when_some(resize, |transition, (from, to)| {
                transition.width(from.width, to.width).height(from.height, to.height)
            })
            .apply(
                div()
                    .child(content)
                    .when_some(resize, |view, (from, to)| {
                        view.overflow_hidden()
                            .when(from.height == to.height, |view| view.whitespace_nowrap())
                    })
                    .on_prepaint(record),
                ElementId::NamedInteger("tooltip-slide".into(), epoch as u64),
            )
            .into_any_element()
    }
}

fn natural_size(content: &AnyView, window: &mut Window, cx: &mut App) -> Size<Pixels> {
    div().child(content.clone()).into_any_element().layout_as_root(
        size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
        window,
        cx,
    )
}

/// Lives as long as its element is drawn.
#[derive(Default)]
struct Lifetime {
    alive: Rc<()>,
    bounds: Cell<Option<Bounds<Pixels>>>,
}

#[derive(Default)]
struct Trigger {
    id: Option<GlobalElementId>,
    lifetime: Weak<()>,
    bounds: Bounds<Pixels>,
}

pub trait TooltipExt: StatefulInteractiveElement + ElementExt + Sized {
    /// Explains this element while the pointer rests on it. A press hides the text.
    fn hint(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        let trigger = Rc::new(RefCell::new(Trigger::default()));
        let place = trigger.clone();
        let hovered = trigger.clone();
        self.on_prepaint(move |bounds, window, cx| {
            let id = window.with_global_id("tooltip-trigger".into(), |id, _| id.clone());
            let (lifetime, moved) =
                window.with_element_state(&id, |state: Option<Lifetime>, window| {
                    let state = state.unwrap_or_default();
                    let moved = state.bounds.replace(Some(bounds)).is_some_and(|last| {
                        let pointer = window.mouse_position();
                        last != bounds && (last.contains(&pointer) || bounds.contains(&pointer))
                    });
                    ((Rc::downgrade(&state.alive), moved), state)
                });
            if moved {
                WindowState::hide_tooltip(window, cx);
            }
            *place.borrow_mut() = Trigger { id: Some(id), lifetime, bounds };
        })
        .on_hover(move |over, window, cx| {
            let trigger = hovered.borrow();
            let Some(id) = &trigger.id else { return };
            let bounds = trigger.bounds;
            if *over && WindowState::is_tooltip_trigger_pressed(bounds, window, cx) {
                return;
            }
            let Some(overlay) = WindowState::tooltip_overlay_for_trigger(
                id,
                trigger.lifetime.clone(),
                *over,
                window,
                cx,
            ) else {
                return;
            };
            overlay.update(cx, |overlay, cx| {
                if *over {
                    let text = text.clone();
                    overlay.request_show(
                        TooltipRequest::new(bounds, move |window, cx| {
                            Tooltip::new(text.clone()).build(window, cx)
                        }),
                        window,
                        cx,
                    );
                } else {
                    overlay.request_hide(window, cx);
                }
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            WindowState::press_tooltip_trigger(trigger.borrow().bounds, window, cx);
            WindowState::hide_tooltip(window, cx);
        })
    }
}

impl<E: StatefulInteractiveElement + ElementExt> TooltipExt for E {}
