//! Recognized text in a small window of its own, to correct it before it is used.
use super::*;
use crate::ui::{ActiveTheme as _, TextArea, TextAreaState, TitleBar};

/// Every window keeps only its text; more than this is a mistake, not work.
const MAX: usize = 8;

#[derive(Default)]
pub(super) struct TextWindows {
    open: usize,
    /// Read, but the graphics are not attached yet.
    waiting: Vec<String>,
}

impl TextWindows {
    pub(super) fn active(&self) -> bool {
        self.open + self.waiting.len() > 0
    }
}

impl CaptureWorkspace {
    /// The text is on the clipboard already; the window only offers to correct it.
    pub(super) fn show_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.quitting || self.text_windows.open + self.text_windows.waiting.len() >= MAX {
            return;
        }
        self.text_windows.waiting.push(text);
        if !self.graphics {
            // Does nothing while they are being switched; the end of that asks again.
            self.attach_ui(UiRequest::Pins, cx);
        }
        self.open_waiting_texts(cx);
    }

    /// Called whenever the graphics may have been attached or detached.
    pub(super) fn open_waiting_texts(&mut self, cx: &mut Context<Self>) {
        if self.quitting {
            self.text_windows.waiting.clear();
        }
        if !self.graphics || self.switching_graphics {
            return;
        }
        for text in std::mem::take(&mut self.text_windows.waiting) {
            self.text_windows.open += 1;
            let owner = cx.entity().downgrade();
            // Its first frame must not read this controller while it is being updated.
            cx.defer(move |cx| {
                let bounds = Bounds::centered(None, size(px(520.), px(380.)), cx);
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(320.), px(220.))),
                    ..app_window_options(tr("Recognized text"))
                };
                let of = owner.clone();
                let opened = cx.open_kit_window(options, move |window, cx| {
                    cx.new(|cx| TextWindow::new(of, text, window, cx))
                });
                if let Err(error) = opened {
                    tracing::warn!(%error, "could not show the recognized text");
                    owner.update(cx, |this, cx| this.text_window_closed(cx)).ok();
                }
            });
        }
    }

    fn text_window_closed(&mut self, cx: &mut Context<Self>) {
        self.text_windows.open = self.text_windows.open.saturating_sub(1);
        self.finish_quit_if_idle(cx);
    }
}

struct TextWindow {
    text: gpui::Entity<TextAreaState>,
}

impl TextWindow {
    fn new(
        owner: gpui::WeakEntity<CaptureWorkspace>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                owner.update(cx, |owner, cx| owner.text_window_closed(cx)).ok();
            });
        })
        .detach();
        let text = cx.new(|cx| {
            let mut state = TextAreaState::new(window, cx);
            state.set_value(text, window, cx);
            state.focus(window, cx);
            state
        });
        Self { text }
    }

    fn copy(&self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().to_string();
        // Nothing must not replace what is copied.
        if text.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        window.remove_window();
    }
}

impl Render for TextWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let empty = self.text.read(cx).value().trim().is_empty();
        div()
            .id("text-window")
            .font_family(theme::font(cx))
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.foreground)
            .on_action(|_: &CloseOverlay, window, _| window.remove_window())
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx) {
                    this.copy(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(TitleBar::new().child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr("Recognized text")),
            ))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .child(TextArea::new(&self.text, tr("Recognized text"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .pb_3()
                    .child(
                        workspace::hint(cx, "It is copied already. Correct it here and copy it again.")
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(workspace::ui_button(
                        cx,
                        "text-window-copy",
                        "Copy and close",
                        empty,
                        true,
                        cx.listener(|this, _, window, cx| this.copy(window, cx)),
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn a_corrected_text_replaces_the_copied_one(cx: &mut gpui::TestAppContext) {
        let handle = ui_tests::open_workspace(cx);
        handle.update(cx, |this, _, cx| this.show_text("He1lo\nworld".into(), cx)).unwrap();
        cx.run_until_parked();
        let shown = cx
            .windows()
            .into_iter()
            .find_map(|window| cx.update(|cx| WindowHandle::<TextWindow>::from_handle(window, cx)))
            .expect("text window");
        handle.update(cx, |this, _, _| assert!(this.text_windows.active())).unwrap();
        shown
            .update(cx, |this, window, cx| {
                assert_eq!(this.text.read(cx).value().as_ref(), "He1lo\nworld");
                this.text.update(cx, |text, cx| text.set_value("Hello\nworld", window, cx));
            })
            .unwrap();
        cx.update_window(shown.into(), |_, window, cx| {
            use crate::ui::test::TestWindowExt as _;
            window.render_frame(cx);
            window.click("text-window-copy", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("Hello\nworld"));
        handle.update(cx, |this, _, _| assert!(!this.text_windows.active())).unwrap();

        // The keyboard does the same, but never copies nothing.
        handle.update(cx, |this, _, cx| this.show_text("again".into(), cx)).unwrap();
        cx.run_until_parked();
        let shown = cx
            .windows()
            .into_iter()
            .find_map(|window| cx.update(|cx| WindowHandle::<TextWindow>::from_handle(window, cx)))
            .expect("text window");
        let set = |text: &'static str, cx: &mut gpui::TestAppContext| {
            shown
                .update(cx, |this, window, cx| {
                    this.text.update(cx, |state, cx| state.set_value(text, window, cx));
                })
                .unwrap();
            cx.update_window(shown.into(), |_, window, cx| {
                use crate::ui::test::TestWindowExt as _;
                window.render_frame(cx);
            })
            .unwrap();
            cx.simulate_keystrokes(shown.into(), "secondary-enter");
            cx.read_from_clipboard().and_then(|item| item.text()).unwrap()
        };
        assert_eq!(set(" ", cx), "Hello\nworld");
        assert_eq!(set("by key", cx), "by key");
    }
}
