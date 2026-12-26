//! Preferences in kit pages: one topic per page, searchable, every row saves on its own.
use super::*;
use gpui::component::{
    group_box::GroupBoxVariant,
    setting::{SelectIndex, SettingGroup, SettingItem, SettingPage, Settings},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Capture,
    Files,
    Shortcuts,
    Destinations,
}

impl SettingsSection {
    const ALL: [Self; 5] = [
        Self::General,
        Self::Capture,
        Self::Files,
        Self::Shortcuts,
        Self::Destinations,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Files => "Files",
            Self::Shortcuts => "Shortcuts",
            Self::Destinations => "Upload destinations",
        }
    }

    pub(super) fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::General => &["theme", "appearance", "startup", "backup", "diagnostics"],
            Self::Capture => &["delay", "after capture", "copy", "save"],
            Self::Files => &["folder", "names", "jpeg", "quality", "format"],
            Self::Shortcuts => &["hotkeys", "keyboard", "keys"],
            Self::Destinations => &["login", "token", "server", "sharex", "metadata"],
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::General => "nav-settings",
            Self::Capture => "capture-options",
            Self::Files => "settings-files",
            Self::Shortcuts => "settings-shortcuts",
            Self::Destinations => "nav-destination",
        }
    }
}

/// Name and short explanation on the left, the control on the right.
fn row(cx: &App, title: &'static str, note: impl Into<gpui::SharedString>) -> gpui::Div {
    let note = note.into();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_4()
        .gap_y_2()
        .child(
            div()
                .flex_1()
                .min_w(px(220.))
                .flex()
                .flex_col()
                .child(div().text_sm().child(title))
                .when(!note.is_empty(), |view| view.child(hint(cx, note))),
        )
}

/// One searchable row; the kit builds it after the workspace has rendered.
fn item<E: IntoElement>(
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    keywords: &[&'static str],
    build: impl Fn(&CaptureWorkspace, Page, &mut Context<CaptureWorkspace>) -> E + 'static,
) -> SettingItem {
    let owner = owner.clone();
    SettingItem::render(move |_, window, cx| {
        let width = f32::from(window.viewport_size().width);
        owner
            .update(cx, |this, cx| {
                let page = Page {
                    busy: this.busy(),
                    unavailable: this.work_blocked(),
                    width,
                };
                build(this, page, cx).into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    })
    .keywords(keywords.iter().copied())
}

impl CaptureWorkspace {
    pub(super) fn render_settings(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let owner = cx.entity().downgrade();
        let selected = SettingsSection::ALL
            .iter()
            .position(|section| *section == self.settings_section)
            .unwrap_or(0);
        let compact = page.width < 660.;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(self.back_to_images(cx))
                    .child(
                        hint(cx, self.settings_status.clone())
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis(),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Settings::new(("workspace-settings", self.settings_visit))
                        .sidebar_width(px(if compact { 180. } else { 220. }))
                        .with_group_variant(GroupBoxVariant::Outline)
                        .default_selected_index(SelectIndex {
                            page_ix: selected,
                            group_ix: None,
                        })
                        .pages(SettingsSection::ALL.map(|section| {
                            SettingPage::new(section.title())
                                .icon(ui_icon(cx, section.icon(), 16.))
                                .resettable(false)
                                .groups(section_groups(section, &owner))
                        })),
                ),
            )
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> gpui::Div {
        div().child(
            RadioGroup::new("appearance")
                .layout(gpui::Axis::Horizontal)
                .children(["Dark (default)", "Oldschool", "Classic"])
                .selected_index(Some(theme::appearance_index(theme::selected(cx))))
                .disabled(
                    self.settings_loading
                        || self.settings_saving
                        || self.output_directory.is_none(),
                )
                .on_change(
                    cx.listener(|this, ix, _, cx| this.choose_theme(theme::appearance_at(*ix), cx)),
                ),
        )
    }

    fn render_autostart(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (on, note) = match self.autostart {
            Some("enabled") => (true, "Waits in the tray so the shortcuts work right away."),
            Some("conflict") => (
                false,
                "Another entry with the same name exists. It was left untouched.",
            ),
            Some(_) => (false, "Waits in the tray so the shortcuts work right away."),
            None if crate::tools::installed() => (false, "Checking…"),
            None => (false, "Not available in this build."),
        };
        let fixed = !matches!(self.autostart, Some("enabled" | "disabled"));
        row(cx, "Start with the system", note).child(
            Switch::new("start-with-system")
                .checked(on)
                .accessibility_label("Start with the system")
                .disabled(fixed || self.autostart_busy)
                .on_change(cx.listener(|this, on, _, cx| {
                    this.query_autostart(if *on { "enable" } else { "disable" }, cx)
                })),
        )
    }

    fn render_backup(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Settings file",
            "Without images, history, upload destinations or secrets.",
        )
        .child(ui_button(
            cx,
            "export-settings",
            "Export…",
            page.unavailable,
            false,
            cx.listener(|this, _, _, cx| this.export_settings(cx)),
        ))
        .child(ui_button(
            cx,
            "import-settings",
            "Import…",
            page.unavailable,
            false,
            cx.listener(|this, _, _, cx| this.import_settings(cx)),
        ))
    }

    fn render_quit(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Quit screenshots",
            "Shortcuts stop working until the next start.",
        )
        .child(ui_button(
            cx,
            "sidebar-quit",
            "Quit",
            false,
            false,
            |_, _, cx| cx.defer(close_application),
        ))
    }

    fn render_output_profile(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        div().child(
            RadioGroup::new("capture-output-profile")
                .layout(gpui::Axis::Horizontal)
                .children(CaptureOutputProfile::LABELS)
                .selected_index(
                    CaptureOutputProfile::ALL
                        .iter()
                        .position(|profile| *profile == self.output_profile),
                )
                .disabled(page.busy || self.preview_active || self.output_directory.is_none())
                .on_change(cx.listener(|this, ix, _, cx| {
                    if let Some(profile) = CaptureOutputProfile::ALL.get(*ix) {
                        this.choose_output_profile(*profile, cx);
                    }
                })),
        )
    }

    fn render_delay(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        row(
            cx,
            "Delay",
            format!(
                "1–60 seconds for delayed captures, currently {}",
                self.capture_delay_seconds
            ),
        )
        .children(self.capture_delay_input.iter().map(|input| {
            div().w(px(72.)).child(
                Input::new(input)
                    .id("capture-delay-seconds")
                    .aria_label("Capture delay in seconds, 1 to 60")
                    .disabled(blocked),
            )
        }))
        .child(ui_button(
            cx,
            "apply-capture-delay",
            "Save",
            blocked,
            false,
            cx.listener(|this, _, _, cx| this.apply_capture_delay(cx)),
        ))
    }

    fn render_folder(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let folder = self
            .output_directory
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Loading save folder…".into());
        row(cx, "Save folder", folder).child(ui_button(
            cx,
            "choose-output-directory",
            "Change…",
            page.busy,
            false,
            cx.listener(|this, _, _, cx| this.choose_output_directory(cx)),
        ))
    }

    fn render_file_names(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        row(
            cx,
            "File names",
            "Use {date} and {time} (UTC). Leave empty for default names.",
        )
        .children(self.filename_template_input.iter().map(|input| {
            div().w(px(200.)).child(
                Input::new(input)
                    .id("capture-filename-template")
                    .aria_label("Capture filename template")
                    .disabled(blocked),
            )
        }))
        .child(ui_button(
            cx,
            "save-filename-template",
            "Save",
            blocked,
            false,
            cx.listener(|this, _, _, cx| this.save_filename_template(cx)),
        ))
    }

    fn render_save_format(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "“Save as” format",
            "Suggested format. Typing another extension overrides it.",
        )
        .child(
            div().flex_none().child(
                RadioGroup::new("save-as-format")
                    .layout(gpui::Axis::Horizontal)
                    .children(
                        app_core::ImageExportFormat::ALL.map(app_core::ImageExportFormat::label),
                    )
                    .selected_index(
                        app_core::ImageExportFormat::ALL
                            .iter()
                            .position(|format| *format == self.export_format),
                    )
                    .disabled(page.unavailable || self.preview_active)
                    .on_change(cx.listener(|this, index, _, cx| {
                        if let Some(format) = app_core::ImageExportFormat::ALL.get(*index) {
                            this.choose_export_format(*format, cx);
                        }
                    })),
            ),
        )
    }

    fn render_jpeg_quality(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        row(
            cx,
            "JPEG quality",
            format!("1–100, currently {}", self.jpeg_quality),
        )
        .children(self.jpeg_quality_input.iter().map(|input| {
            div().w(px(72.)).child(
                Input::new(input)
                    .id("jpeg-export-quality")
                    .aria_label("JPEG quality (1–100)")
                    .disabled(blocked),
            )
        }))
        .child(ui_button(
            cx,
            "save-jpeg-quality",
            "Save",
            blocked,
            false,
            cx.listener(|this, _, _, cx| this.save_jpeg_quality(cx)),
        ))
    }

    fn render_strip_metadata(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Remove metadata",
            if self.strip_metadata_on_upload {
                "Saved images are sent as PNG without metadata. The file on disk stays unchanged."
            } else {
                "Saved images are sent as they are, including embedded metadata."
            },
        )
        .child(
            Switch::new("strip-upload-metadata")
                .checked(self.strip_metadata_on_upload)
                .accessibility_label("Remove metadata")
                .disabled(self.settings_loading || self.settings_saving || self.uploads_blocked())
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.persist_strip_metadata_on_upload(*checked, cx)
                })),
        )
    }

    /// Shortcut and result of every capture command in one table.
    fn render_commands(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let output_disabled = page.busy || self.preview_active || self.output_directory.is_none();
        #[cfg(target_os = "windows")]
        let service_missing = self.hotkey.is_none();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let service_missing = self.unix_services.is_none() || self.unix_shortcuts_busy;
        let disabled = self.settings_loading
            || self.settings_saving
            || self.quitting
            || service_missing
            || self.output_directory.is_none();
        let labels: Vec<gpui::SharedString> = [
            "Default",
            "Copy only",
            "Save only",
            "Save and copy",
            "Annotate first",
        ]
        .map(Into::into)
        .to_vec();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(hint(
                cx,
                "Global shortcuts work while the app is in the background. Leave a field empty to turn it off. Example: Ctrl+Shift+4 or PrintScreen.",
            ))
            .child(
                div()
                    .id("capture-output-task-profiles")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(app_core::CaptureHotkeys::LABELS.into_iter().enumerate().map(
                        |(task, label)| {
                            let selected = self.output_task_profiles[task].map_or(0, |profile| {
                                CaptureOutputProfile::ALL
                                    .iter()
                                    .position(|item| *item == profile)
                                    .map_or(0, |index| index + 1)
                            });
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w(px(150.)).text_sm().child(label))
                                .children(self.hotkey_inputs.iter().map(|inputs| {
                                    div().w(px(180.)).child(
                                        Input::new(&inputs[task])
                                            .id(("capture-hotkey", task))
                                            .aria_label(label)
                                            .disabled(disabled),
                                    )
                                }))
                                .child(div().w(px(150.)).child(choice_menu(
                                    cx,
                                    ("capture-output-task", task),
                                    format!("After {label}"),
                                    labels.clone(),
                                    selected,
                                    output_disabled,
                                    move |this, index, cx| {
                                        this.choose_output_task_profile(task, index, cx)
                                    },
                                )))
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(150.))
                            .child(hint(cx, self.hotkey_status.clone())),
                    )
                    .child(capture_button(
                        cx,
                        "restore-hotkeys",
                        "Restore defaults",
                        disabled,
                        cx.listener(|this, _, _, cx| {
                            this.save_hotkeys(app_core::CaptureHotkeys::default(), cx)
                        }),
                    ))
                    .child(ui_button(
                        cx,
                        "save-hotkeys",
                        "Save shortcuts",
                        disabled,
                        false,
                        cx.listener(|this, _, _, cx| {
                            if let Some(inputs) = &this.hotkey_inputs {
                                let bindings =
                                    app_core::CaptureHotkeys(std::array::from_fn(|index| {
                                        inputs[index].read(cx).value().to_string()
                                    }));
                                this.save_hotkeys(bindings, cx);
                            }
                        }),
                    )),
            )
    }

    fn render_diagnostics(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(ui_button(
                cx,
                "toggle-diagnostics",
                if self.diagnostics {
                    "Hide diagnostics"
                } else {
                    "Show diagnostics"
                },
                false,
                false,
                cx.listener(|this, _, _, cx| {
                    this.diagnostics = !this.diagnostics;
                    cx.notify();
                }),
            ))
            .when(self.diagnostics, |view| {
                view.child(hint(cx, self.tray_status.clone()))
                    .child(hint(
                        cx,
                        format!("{} overlay window(s)", self.overlays.len()),
                    ))
                    .child(capture_button(
                        cx,
                        "open-probe",
                        "Open test overlay",
                        page.unavailable,
                        cx.listener(|this, _, _, cx| this.open_overlays(OverlayMode::Probe, cx)),
                    ))
                    .child(capture_button(
                        cx,
                        "close-overlays",
                        "Close overlays",
                        false,
                        cx.listener(|this, _, _, cx| this.cancel_overlays(cx)),
                    ))
            })
    }
}

fn section_groups(
    section: SettingsSection,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
) -> Vec<SettingGroup> {
    let group = |title: &'static str| SettingGroup::new().title(title);
    match section {
        SettingsSection::General => vec![
            group("Appearance").item(item(
                owner,
                &["appearance", "theme", "dark", "oldschool", "classic"],
                |this, _, cx| this.render_appearance(cx),
            )),
            group("Startup")
                .item(item(
                    owner,
                    &["start with the system", "autostart", "login", "tray"],
                    |this, _, cx| this.render_autostart(cx),
                ))
                .item(item(owner, &["quit", "exit"], |this, _, cx| {
                    this.render_quit(cx)
                })),
            group("Backup").item(item(
                owner,
                &["backup", "export settings", "import settings"],
                |this, page, cx| this.render_backup(page, cx),
            )),
            group("Troubleshooting").item(item(
                owner,
                &["diagnostics", "overlay"],
                |this, page, cx| this.render_diagnostics(page, cx),
            )),
        ],
        SettingsSection::Capture => vec![
            group("After a capture")
                .description(
                    "For Region, Window and Display. New screenshot always opens the tools first. Nothing uploads on its own.",
                )
                .item(item(
                    owner,
                    &["after capture", "copy", "save", "annotate"],
                    |this, page, cx| this.render_output_profile(page, cx),
                )),
            group("Countdown").item(item(
                owner,
                &["delay", "timer", "countdown"],
                |this, page, cx| this.render_delay(page, cx),
            )),
        ],
        SettingsSection::Files => vec![
            group("Screenshots")
                .item(item(
                    owner,
                    &["save folder", "directory", "path"],
                    |this, page, cx| this.render_folder(page, cx),
                ))
                .item(item(
                    owner,
                    &["file names", "template", "date"],
                    |this, page, cx| this.render_file_names(page, cx),
                )),
            group("Save as")
                .item(item(
                    owner,
                    &["save as format", "png", "jpeg", "webp"],
                    |this, page, cx| this.render_save_format(page, cx),
                ))
                .item(item(
                    owner,
                    &["jpeg quality", "compression"],
                    |this, page, cx| this.render_jpeg_quality(page, cx),
                )),
        ],
        SettingsSection::Shortcuts => vec![group("Shortcuts and results").item(item(
            owner,
            &["shortcuts", "hotkeys", "keyboard", "after capture"],
            |this, page, cx| this.render_commands(page, cx),
        ))],
        SettingsSection::Destinations => vec![
            group("Current destination").item(item(
                owner,
                &["destination", "upload", "server", "sharex", "test"],
                |this, _, cx| this.render_destination(cx),
            )),
            group("Saved destinations").item(item(
                owner,
                &["saved destinations", "names", "profiles"],
                |this, _, cx| this.render_saved_destinations(cx),
            )),
            group("Login").item(item(
                owner,
                &["login", "token", "password", "api key", "credentials"],
                |this, _, cx| this.render_login(cx),
            )),
            group("Privacy").item(item(
                owner,
                &["remove metadata", "privacy", "exif"],
                |this, _, cx| this.render_strip_metadata(cx),
            )),
            group("Destination per command").item(item(
                owner,
                &["destination per command", "task"],
                |this, _, cx| this.render_task_destinations(cx),
            )),
            group("Import and export")
                .description("Exported files never contain passwords or tokens.")
                .item(item(
                    owner,
                    &["import destinations", "export destinations", "sharex"],
                    |this, _, cx| this.render_destination_files(cx),
                )),
        ],
    }
}
