//! A window inside the window that waits for an answer.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Button, IconName, ScrollableElement as _, Sizable as _,
    root::WindowState,
    style::shadow,
    title_bar,
    tokens::{FOCUS_RING_WIDTH, motion, space},
    window_border::window_paddings,
};
use crate::language::tr;
use gpui::{
    Anchor, AnyElement, App, ClickEvent, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    WindowControlArea, anchored, div, point, prelude::FluentBuilder as _, px, relative, rems, size,
};
use gpui_base::{
    ElementExt as _,
    DialogClose, DialogTitle, Positioner, StyledExt as _, TestSupportExt as _,
    TextSelectionScopeId,
    actions::Confirm,
    animation::cubic_bezier,
    input::Enter,
    motion::Transition,
    v_flex,
};
use std::{rc::Rc, time::Duration};

pub(super) const DURATION: Duration = Duration::from_millis(motion::DIALOG);
const MARGIN: Pixels = px(16.);
const PADDING: Pixels = px(16.);

/// What the stack of open dialogs knows about one of them.
pub(super) struct Layer {
    pub id: usize,
    pub index: usize,
    /// Open dialogs below this one.
    pub depth: usize,
    pub topmost: bool,
    pub closing: bool,
    /// From 0 (gone) to 1 (fully shown).
    pub visibility: f32,
    pub dims_window: bool,
    pub focus: FocusHandle,
    pub selection_scope: TextSelectionScopeId,
}

type OnClose = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dialog {
    pub(super) layer: Layer,
    style: StyleRefinement,
    title: Option<SharedString>,
    width: Pixels,
    margin_top: Option<Pixels>,
    close_button: bool,
    on_close: Option<OnClose>,
    children: Vec<AnyElement>,
}

impl Dialog {
    pub(super) fn new(layer: Layer) -> Self {
        Self {
            layer,
            style: StyleRefinement::default(),
            title: None,
            width: px(448.),
            margin_top: None,
            close_button: true,
            on_close: None,
            children: Vec::new(),
        }
    }

    /// Heads the dialog and names it for screen readers.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn w(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Distance from the top of the window; a tenth of its height by default.
    pub fn margin_top(mut self, margin: Pixels) -> Self {
        self.margin_top = Some(margin);
        self
    }

    pub fn close_button(mut self, visible: bool) -> Self {
        self.close_button = visible;
        self
    }

    pub fn on_close(
        mut self,
        callback: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(callback));
        self
    }

    pub(super) fn transition(cx: &App) -> Transition {
        let duration = if cx.reduce_motion() { Duration::ZERO } else { DURATION };
        Transition::new(duration).ease({
            let [x1, y1, x2, y2] = motion::EASE_DIALOG;
            cubic_bezier(x1, y1, x2, y2)
        })
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Dialog {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let Layer {
            id,
            index,
            depth,
            topmost,
            closing,
            visibility,
            dims_window,
            focus,
            selection_scope,
        } = self.layer;
        let frame = window_paddings(window);
        let view = window.viewport_size()
            - size(frame.left + frame.right, frame.top + frame.bottom);
        let offset = px(depth as f32 * 16.);
        let width = self.width.min((view.width - MARGIN * 2.).max(px(0.)));
        let x = frame.left + (view.width - width) / 2.;
        let y = self.margin_top.unwrap_or(view.height / 10.) + offset;
        let max_height = (view.height - MARGIN * 2. - offset).max(px(0.));
        let font = window.text_style().font_size;
        let rem = window.rem_size();
        let own = &self.style.padding;
        let padding =
            |own: Option<gpui::DefiniteLength>| own.map_or(PADDING, |own| own.to_pixels(font, rem));
        let (top, right) = (padding(own.top), padding(own.right));
        let (bottom, left) = (padding(own.bottom), padding(own.left));
        let on_close = self.on_close;

        let surface = v_flex()
            .id("surface")
            .test_support()
            .key_context("DialogContent")
            // Enter in a field answers the dialog.
            .on_action(|action: &Enter, window, cx| {
                if action.secondary || action.shift {
                    cx.propagate();
                } else {
                    window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
                }
            })
            .debug_selector(move || format!("dialog-{index}"))
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius_lg)
            .min_h(rems(6.))
            .pt(top)
            .pb(bottom)
            .gap(top.max(px(8.)))
            .shadow(shadow([(20., 25., -5.), (8., 10., -6.)], visibility))
            .refine_style(&self.style)
            .px_0()
            .occlude()
            .w(width)
            .max_h(max_height)
            .child(
                v_flex()
                    .flex_1()
                    .overflow_hidden()
                    // Leaves room for the focus band, which would be cut off.
                    .py(FOCUS_RING_WIDTH)
                    .my(-FOCUS_RING_WIDTH)
                    .gap_y(space::X2)
                    .when_some(self.title.clone(), |view, title| {
                        view.child(
                            DialogTitle::new()
                                .text_size(rems(1.))
                                .font_semibold()
                                .line_height(relative(1.25))
                                .pl(left)
                                .pr(right)
                                .child(title),
                        )
                    })
                    .when(!self.children.is_empty(), |view| {
                        view.child(
                            div().flex_1().overflow_hidden().my(-FOCUS_RING_WIDTH).child(
                                v_flex()
                                    .size_full()
                                    .overflow_y_scrollbar()
                                    .py(FOCUS_RING_WIDTH)
                                    .pl(left)
                                    .pr(right)
                                    .children(self.children),
                            ),
                        )
                    }),
            )
            .when(self.close_button, |view| {
                let inset = |padding: Pixels| (padding - px(10.)).max(px(8.));
                view.child(
                    DialogClose::new().absolute().top(inset(top)).right(inset(right)).trigger(
                        |button| {
                            Button::from_base("close", button)
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .accessibility_label(tr("Close"))
                        },
                    ),
                )
            })
            // What is on its way out no longer takes part.
            .when(closing, |view| {
                view.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
                    .capture_key_down(|_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .capture_key_up(|_, _, cx| cx.stop_propagation())
                    .child(div().absolute().inset_0().occlude())
            })
            .opacity(visibility)
            .text_selection_scope(selection_scope);

        let mut base = gpui_base::Dialog::new(cx)
            .stacked_layer(id, index, topmost)
            .top(frame.top)
            .left(frame.left)
            .w(view.width)
            .h(view.height)
            .focus_handle(focus)
            .close_on_escape(!closing)
            .close_on_backdrop_press(!closing)
            // The title bar of the window stays usable.
            .dismiss_below_y(title_bar::HEIGHT)
            .on_ok(move |_, _, _| !closing)
            .on_cancel(move |_, _, _| !closing)
            .on_close(move |event, window, cx| {
                if let Some(on_close) = &on_close {
                    on_close(event, window, cx);
                }
            })
            .request_close(move |deferred, window, cx| {
                if closing {
                    return;
                }
                WindowState::update(window, cx, |state, window, cx| {
                    if deferred {
                        state.defer_close_dialog(window, cx);
                    } else {
                        state.close_dialog(window, cx);
                    }
                });
            })
            .popup(
                Positioner::corner(Anchor::TopLeft, point(x, frame.top + y * visibility))
                    .margin(MARGIN)
                    .child(surface),
            );
        if let Some(title) = self.title {
            base = base.accessibility_label(title);
        }
        if !closing {
            base = base
                .backdrop(div().absolute().size_full().window_control_area(WindowControlArea::Drag));
        }
        let overlay = cx.theme().overlay;
        anchored().position(point(frame.left, frame.top)).snap_to_window().child(
            div()
                .id("dialog")
                .test_support()
                .when(!closing, |view| view.occlude())
                .w(view.width)
                .h(view.height)
                .when(dims_window, |view| view.child(div().absolute().inset_0().bg(overlay)))
                .child(base)
                .opacity(visibility),
        )
    }
}
