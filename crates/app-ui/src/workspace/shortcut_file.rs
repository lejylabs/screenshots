//! Format, folder and effects that belong to one extra shortcut.
use super::{style::StyleOf, *};
use crate::ui::WindowExt as _;
use app_core::{CustomShortcut, ImageExportFormat, ImageStyle};

/// The line in the list: what differs from other screenshots.
fn summary(shortcut: &CustomShortcut) -> String {
    let folder = std::path::Path::new(&shortcut.folder);
    let parts: Vec<String> = [
        shortcut.format.map(|format| format.label().to_owned()),
        (!shortcut.folder.is_empty()).then(|| {
            folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned()
        }),
        shortcut.style.map(|style| {
            language::tr_text(if style.automatic { "Own effects" } else { "No effects" })
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        language::tr_text("Format, folder and effects…")
    } else {
        parts.join(" · ")
    }
}

struct FileDialog {
    owner: gpui::Entity<CaptureWorkspace>,
    index: usize,
    _owner_changed: gpui::Subscription,
}

impl Render for FileDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner.update(cx, |app, cx| app.shortcut_file_controls(self.index, cx))
    }
}

impl CaptureWorkspace {
    pub(super) fn render_shortcut_file(
        &self,
        index: usize,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let text = summary(&self.preferences.shortcuts[index]);
        Button::new(("extra-shortcut-file", index))
            .ghost()
            .small()
            .accessibility_label(tr(format!("Format, folder and effects: {text}")))
            .label(text)
            .disabled(disabled)
            .on_click(cx.listener(move |this, _, _, cx| this.open_shortcut_file(index, cx)))
    }

    fn open_shortcut_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(control), Some(shortcut)) =
            (self.control, self.preferences.shortcuts.get(index))
        else {
            return;
        };
        let title = tr(shortcut.action.label());
        let owner = cx.entity();
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    let content = cx.new(|cx| FileDialog {
                        index,
                        _owner_changed: cx.observe(&owner, |_, _, cx| cx.notify()),
                        owner,
                    });
                    window.open_dialog(cx, move |dialog, _, _| {
                        dialog.title(title.clone()).w(px(560.)).child(content.clone())
                    });
                })
                .ok();
        });
    }

    /// Changes one shortcut without touching the registered keys.
    fn change_shortcut_file(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut CustomShortcut),
        cx: &mut Context<Self>,
    ) {
        self.change_preferences(
            |preferences| {
                if let Some(shortcut) = preferences.shortcuts.get_mut(index) {
                    change(shortcut);
                }
            },
            cx,
        );
    }

    fn shortcut_file_controls(&self, index: usize, cx: &mut Context<Self>) -> gpui::Div {
        let Some(shortcut) = self.preferences.shortcuts.get(index) else {
            return div();
        };
        let busy = self.settings_loading || self.settings_saving;
        let general = self.preferences.style;
        let format = choice_menu(
            cx,
            ("shortcut-format", index),
            "Format".into(),
            std::iter::once("Like every screenshot".into())
                .chain(ImageExportFormat::ALL.map(|format| format.label().into()))
                .collect(),
            shortcut
                .format
                .and_then(|format| ImageExportFormat::ALL.iter().position(|one| *one == format))
                .map_or(0, |at| at + 1),
            busy,
            move |this: &mut Self, picked, cx| {
                let format =
                    picked.checked_sub(1).and_then(|at| ImageExportFormat::ALL.get(at)).copied();
                this.change_shortcut_file(index, |shortcut| shortcut.format = format, cx);
            },
        );
        let effects = choice_menu(
            cx,
            ("shortcut-effects", index),
            "Effects".into(),
            ["Like every screenshot", "No effects", "Own effects"].map(Into::into).to_vec(),
            shortcut.style.map_or(0, |style| 1 + usize::from(style.automatic)),
            busy,
            move |this: &mut Self, picked, cx| {
                let style =
                    (picked > 0).then_some(ImageStyle { automatic: picked == 2, ..general });
                this.change_shortcut_file(index, |shortcut| shortcut.style = style, cx);
            },
        );
        let own_folder = !shortcut.folder.is_empty();
        let folder =
            if own_folder { shortcut.folder.clone() } else { "Like every screenshot".into() };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(settings::row(cx, "Format", "JPEG uses the quality from the settings.").child(format))
            .child(
                settings::row(cx, "Folder", folder).child(
                    div()
                        .flex()
                        .gap_2()
                        .child(ui_button(
                            cx,
                            "shortcut-folder",
                            "Choose…",
                            busy,
                            false,
                            cx.listener(move |this, _, _, cx| this.choose_shortcut_folder(index, cx)),
                        ))
                        .when(own_folder, |view| {
                            view.child(capture_button(
                                cx,
                                "shortcut-folder-reset",
                                "Like every screenshot",
                                busy,
                                cx.listener(move |this, _, _, cx| {
                                    this.change_shortcut_file(
                                        index,
                                        |shortcut| shortcut.folder = String::new(),
                                        cx,
                                    )
                                }),
                            ))
                        }),
                ),
            )
            .child(settings::row(cx, "Effects", "Background, frame, shadow and look.").child(effects))
            .when(shortcut.style.is_some_and(|style| style.automatic), |view| {
                view.child(self.style_controls(StyleOf::Shortcut(index), cx))
            })
            .when(!self.settings_status.is_empty(), |view| {
                view.child(hint(cx, self.settings_status.clone()).text_xs())
            })
    }

    fn choose_shortcut_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Folder for this shortcut")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let Some(folder) = paths.into_iter().next() else {
                    return;
                };
                let watched = &this.preferences.watched_folders;
                // The folder template can make folders below the chosen one.
                if watched.iter().any(|watched| std::path::Path::new(watched).starts_with(&folder)) {
                    // Its new files are taken in by themselves, and maybe uploaded.
                    this.settings_status = "This folder is watched. Choose another one.".into();
                } else if let Some(folder) = folder.to_str().map(str::to_owned) {
                    this.change_shortcut_file(index, |shortcut| shortcut.folder = folder, cx);
                } else {
                    this.settings_status = "This folder name cannot be stored".into();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
