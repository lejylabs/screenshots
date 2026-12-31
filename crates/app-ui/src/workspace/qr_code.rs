//! Makes a QR code from typed text.
use super::*;
use crate::ui::{InputEvent, InputState, WindowExt as _};

const SIDE: f32 = 260.;

struct QrDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    input: gpui::Entity<InputState>,
    /// The code for the text it was made from.
    shown: Option<(String, Arc<image::RgbaImage>, Arc<gpui::RenderImage>)>,
    error: Option<String>,
    working: bool,
    _changed: gpui::Subscription,
}

impl QrDialog {
    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    /// Prepares the code for the current text; typing meanwhile is picked up afterwards.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if self.working
            || self
                .shown
                .as_ref()
                .is_some_and(|(shown, ..)| *shown == text)
        {
            return;
        }
        self.error = None;
        if text.is_empty() {
            if let Some((.., picture)) = self.shown.take() {
                window.drop_image(picture).ok();
            }
            cx.notify();
            return;
        }
        self.working = true;
        cx.spawn_in(window, async move |this, cx| {
            let made = text.clone();
            let result = cx
                .background_spawn(async move {
                    let pixels = crate::tools::qr_code(&made)?;
                    let picture = thumbnail_render_image(pixels.clone());
                    Ok::<_, String>((Arc::new(pixels), picture))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                let before = match result {
                    Ok((pixels, picture)) => this.shown.replace((text.clone(), pixels, picture)),
                    Err(error) => {
                        this.error = Some(error);
                        this.shown.take()
                    }
                };
                if let Some((.., picture)) = before {
                    window.drop_image(picture).ok();
                }
                // A text without a code is not tried again until it changes.
                if this.text(cx) != text {
                    this.refresh(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for QrDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let busy = self
            .owner
            .read_with(cx, |app, _| app.image_input_busy())
            .unwrap_or(true);
        let text = self.text(cx);
        let ready = self
            .shown
            .as_ref()
            .is_some_and(|(shown, ..)| *shown == text);
        let run = |copy: bool| {
            move |this: &mut Self,
                  _: &gpui::ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<Self>| {
                let Some((_, pixels, _)) = &this.shown else {
                    return;
                };
                let pixels = pixels.clone();
                this.owner
                    .update(cx, |app, cx| {
                        app.output_made("qr", "QR code", copy, move || Ok(pixels), cx)
                    })
                    .ok();
                window.close_dialog(cx);
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Input::new(&self.input)
                    .id("qr-code-text")
                    .aria_label(tr("Text or link")),
            )
            .child(
                div()
                    .h(px(SIDE))
                    .rounded(px(theme::current(cx).radius))
                    .bg(colors.background)
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|view| match (&self.error, &self.shown) {
                        (Some(error), _) => view.child(hint(cx, error.clone())),
                        (None, Some((.., picture))) => view.child(
                            img(picture.clone())
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain),
                        ),
                        _ => view.child(hint(cx, "The code appears while you type.")),
                    }),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("qr-code-copy")
                            .label(tr("Copy"))
                            .disabled(busy || !ready)
                            .on_click(cx.listener(run(true))),
                    )
                    .child(
                        Button::new("qr-code-save")
                            .primary()
                            .label(tr("Save as new image"))
                            .disabled(busy || !ready)
                            .on_click(cx.listener(run(false))),
                    ),
            )
    }
}

impl CaptureWorkspace {
    /// `text` is already filled in, for the link of an upload.
    pub(crate) fn open_qr_dialog(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        let Some(control) = self.control else {
            return;
        };
        let owner = cx.entity().downgrade();
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    let content = cx.new(|cx| {
                        let input = cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(tr("Text or link"))
                                .validate(|value, _| value.len() <= 2048)
                        });
                        let changed = cx.subscribe_in(
                            &input,
                            window,
                            |this: &mut QrDialog, _, event: &InputEvent, window, cx| {
                                if matches!(event, InputEvent::Change) {
                                    this.refresh(window, cx);
                                    cx.notify();
                                }
                            },
                        );
                        QrDialog {
                            owner,
                            input,
                            shown: None,
                            error: None,
                            working: false,
                            _changed: changed,
                        }
                    });
                    let input = content.read(cx).input.clone();
                    let opened = content.clone();
                    window.open_dialog(cx, move |dialog, _, _| {
                        let shown = content.clone();
                        dialog
                            .title(tr("Create QR code"))
                            .w(px(420.))
                            .on_close(move |_, window, cx| {
                                if let Some((.., picture)) =
                                    shown.update(cx, |content, _| content.shown.take())
                                {
                                    window.drop_image(picture).ok();
                                }
                            })
                            .child(content.clone())
                    });
                    input.update(cx, |input, cx| {
                        if let Some(text) = text {
                            input.set_value(text, window, cx);
                        }
                        input.focus(window, cx);
                    });
                    opened.update(cx, |content, cx| content.refresh(window, cx));
                })
                .ok();
        });
    }

    /// The ticked images in the order they were ticked.
    pub(super) fn combine_selected_images(
        &mut self,
        horizontal: bool,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        if self.history_revision != revision || self.history_loading || !self.can_combine() {
            return;
        }
        let Some(entries) = self.chosen_images() else {
            return;
        };
        let paths: Vec<_> = entries.iter().map(|entry| entry.path.clone()).collect();
        self.output_made(
            "combined",
            "Combined image",
            false,
            move || {
                app_core::combine_image_files(&paths, horizontal)
                    .map(Arc::new)
                    .map_err(|error| format!("{error:#}"))
            },
            cx,
        );
    }

    pub(super) fn can_combine(&self) -> bool {
        (2..=app_core::MAX_COMBINED_IMAGES).contains(&self.history_selected.len())
            && self.chosen_images().is_some()
    }
}
