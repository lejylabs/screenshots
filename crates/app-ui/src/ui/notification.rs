//! Messages that slide in at the top right and leave on their own.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Button, Icon, IconName, Sizable as _,
    style::shadow,
    title_bar,
    tokens::{motion, space, text},
};
use crate::language::tr;
use gpui::{
    Anchor, Animation, AnimationExt as _, App, AppContext as _, ClickEvent, Context, ElementId,
    Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{
    StyledExt as _, Toast, ToastManager, ToastMotion, ToastOptions, ToastStack, ToastStackState,
    ToastTransitionStatus, animation::cubic_bezier, v_flex,
};
use std::{rc::Rc, time::Duration};

const WIDTH: Pixels = px(382.);
const MARGIN: Pixels = px(16.);
/// The way a message travels while it comes and goes.
const TRAVEL: Pixels = px(96.);
const MAX_VISIBLE: usize = 10;
/// How often the list looks at its deadlines. It only does while a message is there.
const ADVANCE: Duration = Duration::from_millis(50);

fn stack_motion() -> ToastMotion {
    ToastMotion {
        duration: Duration::from_millis(motion::TOAST),
        exit_duration: Duration::from_millis(motion::TOAST_EXIT),
        ..ToastMotion::sonner()
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Success,
    Warning,
    Error,
}

impl Kind {
    fn icon(self, cx: &App) -> Icon {
        let theme = cx.theme();
        let (icon, color) = match self {
            Self::Success => (IconName::CircleCheck, theme.success),
            Self::Warning => (IconName::TriangleAlert, theme.warning),
            Self::Error => (IconName::CircleX, theme.danger),
        };
        Icon::new(icon).text_color(color)
    }
}

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct Notification {
    kind: Kind,
    title: Option<SharedString>,
    message: SharedString,
    action: Option<(SharedString, Run)>,
}

impl Notification {
    fn new(kind: Kind, message: impl Into<SharedString>) -> Self {
        Self { kind, title: None, message: message.into(), action: None }
    }

    /// A button; the message leaves once it was used.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(run)));
        self
    }

    pub fn success(message: impl Into<SharedString>) -> Self {
        Self::new(Kind::Success, message)
    }

    pub fn warning(message: impl Into<SharedString>) -> Self {
        Self::new(Kind::Warning, message)
    }

    pub fn error(message: impl Into<SharedString>) -> Self {
        Self::new(Kind::Error, message)
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
}

pub struct Message {
    id: usize,
    content: Notification,
    status: ToastTransitionStatus,
    list: WeakEntity<NotificationList>,
}

impl Message {
    fn set_status(&mut self, status: ToastTransitionStatus, cx: &mut Context<Self>) {
        self.status = status;
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (list, id) = (self.list.clone(), self.id);
        // The list changes this message in turn, so it must not be borrowed then.
        window.defer(cx, move |window, cx| {
            list.update(cx, |list, cx| list.dismiss(id, window, cx)).ok();
        });
    }
}

impl Render for Message {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let line = text::LINE;
        let closing = self.status == ToastTransitionStatus::Ending;
        let duration = if closing { motion::TOAST_EXIT } else { motion::TOAST };
        Toast::new("notification")
            .transition_status(self.status)
            .h_flex()
            .group("message")
            .occlude()
            .relative()
            .w_full()
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .rounded(theme.radius_lg)
            .py(space::X3_5)
            .px(space::X4)
            .gap(space::X3)
            .child(
                div()
                    .flex_none()
                    .self_start()
                    .h(line)
                    .flex()
                    .items_center()
                    .child(self.content.kind.icon(cx)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .overflow_hidden()
                    .text_size(text::SM)
                    .line_height(line)
                    .when_some(self.content.title.clone(), |view, title| {
                        view.child(div().font_semibold().child(title))
                    })
                    .child(self.content.message.clone()),
            )
            .children(self.content.action.clone().filter(|_| !closing).map(|(label, run)| {
                Button::new("notification-action")
                    .label(label)
                    .outline()
                    .small()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        // A second click before the message is gone must do nothing.
                        if this.content.action.take().is_some() {
                            run(window, cx);
                            this.dismiss(window, cx);
                        }
                    }))
            }))
            .child(
                div()
                    .absolute()
                    .top(space::X1)
                    .right(space::X1)
                    .invisible()
                    .group_hover("message", |style| style.visible())
                    .child(
                        Button::new("close")
                            .icon(IconName::Close)
                            .accessibility_label(tr("Close"))
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss(window, cx);
                            })),
                    ),
            )
            .on_aux_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.is_middle_click() {
                    this.dismiss(window, cx);
                }
            }))
            .with_animation(
                ElementId::NamedInteger("slide".into(), closing as u64),
                Animation::new(Duration::from_millis(duration))
                    .with_easing({
                        let [x1, y1, x2, y2] = motion::EASE_TOAST;
                        cubic_bezier(x1, y1, x2, y2)
                    }),
                move |view, delta| {
                    let shown = if closing { 1. - delta } else { delta };
                    view.top(-TRAVEL * (1. - shown))
                        .opacity(shown)
                        .shadow(shadow([(10., 7.5, -3.), (4., 3., -4.)], shown.powi(3)))
                },
            )
    }
}

pub(super) struct NotificationList {
    messages: ToastManager<usize, Entity<Message>>,
    next_id: usize,
    stack: ToastStackState,
    focus: FocusHandle,
    advancing: bool,
}

impl NotificationList {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            messages: ToastManager::new(stack_motion()),
            next_id: 0,
            stack: ToastStackState::default(),
            focus: cx.focus_handle().tab_stop(true),
            advancing: false,
        }
    }

    pub fn push(&mut self, content: Notification, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        let list = cx.weak_entity();
        let stay =
            if content.action.is_some() { motion::TOAST_STAY_ACTION } else { motion::TOAST_STAY };
        let message = cx.new(|_| Message {
            id,
            content,
            status: ToastTransitionStatus::Starting,
            list,
        });
        self.messages.push(
            id,
            message,
            ToastOptions { timeout: Some(Duration::from_millis(stay)) },
            cx.background_executor().now(),
        );
        self.start_advancing(window, cx);
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    fn dismiss(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.messages.dismiss(&id, cx.background_executor().now()) {
            self.set_status(&[id], ToastTransitionStatus::Ending, cx);
            self.start_advancing(window, cx);
            cx.notify();
        }
    }

    fn set_status(&self, ids: &[usize], status: ToastTransitionStatus, cx: &mut Context<Self>) {
        for message in ids.iter().filter_map(|id| self.messages.get(id)) {
            message.update(cx, |message, cx| message.set_status(status, cx));
        }
    }

    /// Runs until the last message is gone, then stops.
    fn start_advancing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.advancing, true) {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(ADVANCE).await;
                let running = this.update(cx, |this, cx| {
                    this.advance(cx);
                    this.advancing = !this.messages.is_empty();
                    this.advancing
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let changes =
            self.messages.advance(cx.background_executor().now(), self.stack.is_expanded());
        self.set_status(&changes.presented, ToastTransitionStatus::Present, cx);
        self.set_status(&changes.ending, ToastTransitionStatus::Ending, cx);
        if changes.changed {
            cx.notify();
        }
    }
}

impl Render for NotificationList {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let height = window.fully_visible_bounds().size.height;
        let stack = (!self.messages.is_empty()).then(|| {
            self.messages
                .visible(MAX_VISIBLE)
                .fold(
                    ToastStack::new("notification-list", self.stack.clone()),
                    |stack, (id, message, _)| stack.item(("message", *id), message.clone()),
                )
                .motion(stack_motion())
                .placement(Anchor::TopRight)
                .focus_handle(self.focus.clone())
                .v_flex()
                .w(WIDTH)
                .max_h(height)
                .absolute()
                .top(title_bar::HEIGHT + MARGIN)
                .right(MARGIN)
        });
        div().size_full().children(stack)
    }
}
