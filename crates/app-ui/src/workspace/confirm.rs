//! Asks before something that cannot be undone here.
use super::*;
use crate::ui::WindowExt as _;
use std::rc::Rc;

type Action = Rc<dyn Fn(&mut CaptureWorkspace, &mut Context<CaptureWorkspace>)>;

impl CaptureWorkspace {
    pub(crate) fn ask_first(
        &mut self,
        title: &'static str,
        question: impl Into<gpui::SharedString>,
        confirm: &'static str,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(control) = self.control else {
            return;
        };
        let owner = cx.entity().downgrade();
        let question = question.into();
        let action: Action = Rc::new(action);
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    window.open_dialog(cx, move |dialog, _, _| {
                        let (owner, action) = (owner.clone(), action.clone());
                        dialog
                            .title(tr(title))
                            .w(px(420.))
                            .child(div().text_sm().child(tr(question.clone())))
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("confirm-cancel")
                                            .label(tr("Cancel"))
                                            .on_click(|_, window, cx| window.close_dialog(cx)),
                                    )
                                    .child(
                                        Button::new("confirm-action")
                                            .primary()
                                            .label(tr(confirm))
                                            .on_click(move |_, window, cx| {
                                                window.close_dialog(cx);
                                                owner.update(cx, |this, cx| action(this, cx)).ok();
                                            }),
                                    ),
                            )
                    });
                })
                .ok();
        });
    }
}
