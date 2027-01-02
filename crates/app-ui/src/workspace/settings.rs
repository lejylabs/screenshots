//! Preferences in pages: one topic per page, searchable, every row saves on its own.
use super::nav::{marked, nav_button};
use super::*;
use crate::ui::{SettingGroup, SettingItem, SettingPage, Settings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Capture,
    #[cfg(target_os = "windows")]
    Recording,
    Files,
    Shortcuts,
    Uploads,
    System,
}

impl SettingsSection {
    pub(crate) const ALL: &'static [Self] = &[
        Self::General,
        Self::Capture,
        #[cfg(target_os = "windows")]
        Self::Recording,
        Self::Files,
        Self::Shortcuts,
        Self::Uploads,
        Self::System,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Screenshots",
            #[cfg(target_os = "windows")]
            Self::Recording => "Videos and GIFs",
            Self::Files => "Files",
            Self::Shortcuts => "Shortcuts",
            Self::Uploads => "Uploads",
            Self::System => "System",
        }
    }

    pub(super) fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::General => &["theme", "appearance", "language", "desktop message", "startup"],
            Self::Capture => &["delay", "after capture", "copy", "save", "background", "ocr"],
            #[cfg(target_os = "windows")]
            Self::Recording => &["recording", "sound", "microphone", "camera"],
            Self::Files => &["folder", "names", "jpeg", "quality", "format", "library"],
            Self::Shortcuts => &["hotkeys", "keyboard", "keys"],
            Self::Uploads => &[
                "Upload destinations", "login", "token", "server", "sharex", "automatic upload",
                "copy link", "metadata", "privacy",
            ],
            Self::System => &["updates", "nightly builds", "proxy", "backup", "diagnostics"],
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::General => "settings-page-general",
            Self::Capture => "settings-page-capture",
            #[cfg(target_os = "windows")]
            Self::Recording => "settings-page-recording",
            Self::Files => "settings-page-files",
            Self::Shortcuts => "settings-page-shortcuts",
            Self::Uploads => "settings-page-uploads",
            Self::System => "settings-page-system",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::General => "nav-settings",
            Self::Capture => "capture-options",
            #[cfg(target_os = "windows")]
            Self::Recording => "record-screen",
            Self::Files => "settings-files",
            Self::Shortcuts => "settings-shortcuts",
            Self::Uploads => "nav-uploads",
            Self::System => "check-updates",
        }
    }
}

/// Columns of the shortcut table.
pub(super) const OUTPUT_COLUMN: f32 = 150.;
pub(super) const LAST_COLUMN: f32 = 150.;

/// Name and short explanation on the left, the control on the right.
pub(super) fn row(cx: &App, title: &'static str, note: impl Into<gpui::SharedString>) -> gpui::Div {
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
                .child(div().text_sm().child(tr(title)))
                .when(!note.is_empty(), |view| view.child(hint(cx, note))),
        )
}

/// One searchable row; it is built after the workspace has rendered.
fn item<E: IntoElement>(
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    keywords: &[&'static str],
    build: impl Fn(&CaptureWorkspace, Page, &mut Context<CaptureWorkspace>) -> E + 'static,
) -> SettingItem {
    let owner = owner.clone();
    let words =
        keywords.iter().copied().map(gpui::SharedString::from).chain(language::keywords(keywords));
    SettingItem::new(words, move |window, cx| {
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
}

impl CaptureWorkspace {
    pub(super) fn render_settings(&self, padding: f32, cx: &mut Context<Self>) -> gpui::Div {
        let owner = cx.entity().downgrade();
        let shown = owner.clone();
        let selected = SettingsSection::ALL
            .iter()
            .position(|section| *section == self.settings_section)
            .unwrap_or(0);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div().flex_1().min_h_0().child(
                    Settings::new(
                        ("workspace-settings", self.settings_visit),
                        SettingsSection::ALL
                            .iter()
                            .map(|section| {
                                SettingPage::new(
                                    tr(section.title()),
                                    section_groups(*section, &owner),
                                )
                            })
                            .collect(),
                        |page, open, cx| {
                            let section = SettingsSection::ALL[page];
                            let entry =
                                nav_button(cx, section.id(), section.icon(), section.title(), None, false);
                            marked(entry, open, cx)
                        },
                    )
                    .header(nav_button(cx, "back-to-images", "back", "Images", None, false).on_click(
                        cx.listener(|this, _, _, cx| this.show_page(ControlPage::History, cx)),
                    ))
                    .on_page(move |page, cx| {
                        if let Some(section) = SettingsSection::ALL.get(page) {
                            shown.update(cx, |this, cx| this.settings_page_shown(*section, cx)).ok();
                        }
                    })
                    .sidebar_width(px(NAV_WIDTH))
                    .padding(px(padding))
                    .first_page(selected),
                ),
            )
    }

    fn render_language(&self, cx: &mut Context<Self>) -> gpui::Div {
        use app_core::Language;
        row(cx, "Language", "Error details from the system may stay in English.").child(choice_menu(
            cx,
            ("app-language", 0),
            "Language".into(),
            Language::ALL.map(|language| language.label().into()).to_vec(),
            Language::ALL
                .iter()
                .position(|language| *language == self.preferences.language)
                .unwrap_or(0),
            self.settings_loading || self.settings_saving,
            |this, index, cx| {
                if let Some(language) = Language::ALL.get(index) {
                    this.change_preferences(|preferences| preferences.language = *language, cx);
                }
            },
        ))
    }

    fn render_autostart(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (on, note) = match self.autostart {
            Some("enabled") => (true, "Waits in the tray so the shortcuts work right away."),
            Some("conflict") => (
                false,
                "Another entry with the same name exists. It was left untouched.",
            ),
            Some("blocked") => (
                false,
                "Switched off in Windows. Allow it there under Settings → Apps → Startup.",
            ),
            Some(_) => (false, "Waits in the tray so the shortcuts work right away."),
            None if crate::tools::installed() => (false, "Checking…"),
            None => (false, "Not available in this build."),
        };
        let fixed = !matches!(self.autostart, Some("enabled" | "disabled"));
        row(cx, "Start with the system", note).child(
            Switch::new("start-with-system")
                .checked(on)
                .accessibility_label(tr("Start with the system"))
                .disabled(fixed || self.autostart_busy)
                .on_change(cx.listener(|this, on, _, cx| {
                    this.query_autostart(if *on { "enable" } else { "disable" }, cx)
                })),
        )
    }

    #[cfg(target_os = "windows")]
    fn render_explorer_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let on = self.explorer_menu == Some("enabled");
        let note = match self.explorer_menu {
            Some("conflict") => "Another entry with the same name exists. It was left untouched.",
            Some("blocked") => "Not possible with the version from the Microsoft Store.",
            Some(_) => {
                "Adds “Upload with Shotlet” to the right-click menu of files and folders. Windows 11 shows it under “Show more options”."
            }
            None if crate::tools::installed() => "Checking…",
            None => "Not available in this build.",
        };
        let fixed = !matches!(self.explorer_menu, Some("enabled" | "disabled"));
        row(cx, "Explorer menu", note).child(
            Switch::new("explorer-menu")
                .checked(on)
                .accessibility_label(tr("Explorer menu"))
                .disabled(fixed || self.explorer_menu_busy)
                .on_change(cx.listener(|this, on, _, cx| {
                    this.query_explorer_menu(if *on { "enable" } else { "disable" }, cx)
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
            "Quit Shotlet",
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
                .children(CaptureOutputProfile::LABELS.map(tr))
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
                    .aria_label(tr("Capture delay in seconds, 1 to 60"))
                    .disabled(blocked),
            )
        }))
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

    /// A pattern with a menu that writes a placeholder where the cursor is.
    fn name_field(
        &self,
        id: &'static str,
        name: &'static str,
        input: &Option<gpui::Entity<crate::ui::InputState>>,
        blocked: bool,
        in_file: bool,
    ) -> impl Iterator<Item = gpui::Div> + use<> {
        input.clone().into_iter().map(move |input| {
            let target = input.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div().w(px(240.)).child(
                        Input::new(&input).id(id).aria_label(tr(name)).disabled(blocked),
                    ),
                )
                .child(
                    Button::new((id, 1_usize))
                        .outline()
                        .small()
                        .accessibility_label(format!("{}: {}", tr(name), tr("Insert")))
                        .label(tr("Insert"))
                        .dropdown_caret(true)
                        .disabled(blocked)
                        .dropdown_menu(move |menu, _, _| {
                            app_core::NAME_PLACEHOLDERS
                                .iter()
                                // Neither a counter nor random characters for folders.
                                .take(if in_file { usize::MAX } else { 3 })
                                .enumerate()
                                .fold(menu, |menu, (index, group)| {
                                    let menu = if index == 0 { menu } else { menu.separator() };
                                    group.iter().fold(menu, |menu, (placeholder, meaning)| {
                                        let target = target.clone();
                                        menu.item(
                                            PopupMenuItem::new(format!(
                                                "{} – {placeholder}",
                                                tr(*meaning)
                                            ))
                                            .on_click(move |_, window, cx| {
                                                target.update(cx, |input, cx| {
                                                    input.insert(*placeholder, window, cx);
                                                    input.focus(window, cx);
                                                });
                                            }),
                                        )
                                    })
                                })
                        }),
                )
        })
    }

    fn render_file_names(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        let input = &self.filename_template_input;
        row(cx, "Normal names", "For screenshots, videos and GIFs. A taken name gets a number: (2).")
            .children(self.name_field(
                "capture-filename-template",
                "Normal names",
                input,
                blocked,
                true,
            ))
    }

    fn render_window_names(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        let input = &self.window_name_input;
        row(cx, "Names with a program", "Used instead when the program in the picture is known.")
            .children(self.name_field(
                "window-name-template",
                "Names with a program",
                input,
                blocked,
                true,
            ))
    }

    fn render_folder_template(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        let input = &self.folder_template_input;
        row(cx, "Subfolder", "Sorts new files, for example {year}/{month}.").children(
            self.name_field("folder-template", "Subfolder", input, blocked, false),
        )
    }

    /// What the typed patterns produce, before they are saved.
    fn render_name_example(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.preview_active;
        let typed = self.typed_naming(cx).unwrap_or_else(|| self.naming());
        let size = app_core::NameDetails { width: 1920, height: 1080, ..Default::default() };
        let title = tr("Window title");
        let window = app_core::NameDetails {
            app: "Firefox",
            title: &title,
            ..size
        };
        let number = self.capture_number.unwrap_or(1);
        let example = |details| typed.example(details, number, "png");
        let lines = example(size).and_then(|plain| {
            let named = Some(example(window)?).filter(|named| *named != plain);
            Ok(std::iter::once(plain).chain(named).collect::<Vec<_>>())
        });
        let wrong = lines.is_err();
        let lines = lines.unwrap_or_else(|error| vec![tr(format!("{error:#}")).to_string()]);
        let colors = cx.theme().colors;
        let unchanged = typed == self.naming();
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
                    .child(div().text_sm().child(tr("Example")))
                    .children(lines.into_iter().map(|line| {
                        div()
                            .text_xs()
                            .text_color(if wrong { colors.danger } else { colors.muted_foreground })
                            .child(line)
                    })),
            )
            .child(ui_button(
                cx,
                "save-filename-template",
                "Save",
                blocked || wrong || unchanged,
                false,
                cx.listener(|this, _, _, cx| this.save_filename_template(cx)),
            ))
    }

    fn render_counter(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let number = self.capture_number.unwrap_or(1);
        row(cx, "Counter", format!("The next file with {{counter}} gets number {number}.")).child(
            ui_button(
                cx,
                "restart-counter",
                "Start again at 1",
                page.unavailable || number == 1,
                false,
                cx.listener(|this, _, _, cx| this.restart_capture_number(cx)),
            ),
        )
    }

    fn render_upload_name(&self, cx: &mut Context<Self>) -> gpui::Div {
        let names = app_core::UploadName::ALL;
        let selected = names.iter().position(|name| *name == self.preferences.upload_name);
        row(
            cx,
            "Name on the server",
            "“Like the file” may reveal a window title. Other clouds, S3 and FTP always get a random name.",
        )
        .child(super::choice_menu(
            cx,
            ("upload-name", 0),
            tr("Name on the server").to_string(),
            names.iter().map(|name| name.label().into()).collect(),
            selected.unwrap_or_default(),
            self.settings_saving,
            |this, index, cx| {
                if let Some(name) = app_core::UploadName::ALL.get(index) {
                    this.change_preferences(|preferences| preferences.upload_name = *name, cx);
                }
            },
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
                    .aria_label(tr("JPEG quality (1–100)"))
                    .disabled(blocked),
            )
        }))
    }

    /// One switch of the shared preference block.
    fn preference(
        &self,
        id: &'static str,
        title: &'static str,
        note: &'static str,
        on: bool,
        set: fn(&mut app_core::CapturePreferences, bool),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        row(cx, title, note).child(
            Switch::new(id)
                .checked(on)
                .accessibility_label(tr(title))
                .disabled(self.settings_loading || self.settings_saving)
                .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                    let checked = *checked;
                    this.change_preferences(|preferences| set(preferences, checked), cx)
                })),
        )
    }

    fn render_upload_after_capture(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "upload-after-capture",
            "Upload right away",
            if self.upload_destination.is_none() {
                "Sends every new capture to your destination. Set up a destination first."
            } else {
                "Sends every new capture to your destination without asking."
            },
            self.preferences.upload_after_capture,
            |preferences, on| preferences.upload_after_capture = on,
            cx,
        )
    }

    fn render_copy_link(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "copy-upload-link",
            "Copy the link",
            "A finished upload puts its link in the clipboard.",
            self.preferences.copy_upload_link,
            |preferences, on| preferences.copy_upload_link = on,
            cx,
        )
    }

    fn render_link_format(&self, cx: &mut Context<Self>) -> gpui::Div {
        use app_core::LinkFormat;
        let blocked = self.settings_loading || self.settings_saving;
        let chosen = self.preferences.link_format;
        row(
            cx,
            "Link format",
            "How the link is copied. Your own format can contain {url} and {name}.",
        )
        .child(choice_menu(
            cx,
            ("link-format", 0),
            "Link format".into(),
            LinkFormat::ALL.map(|format| format.label().into()).to_vec(),
            LinkFormat::ALL.iter().position(|format| *format == chosen).unwrap_or(0),
            blocked || !self.preferences.copy_upload_link,
            |this, index, cx| match LinkFormat::ALL.get(index) {
                Some(LinkFormat::Own) => this.save_own_link_format(cx),
                Some(format) => {
                    this.change_preferences(|preferences| preferences.link_format = *format, cx)
                }
                None => {}
            },
        ))
        .children(self.link_format_input.iter().map(|input| {
            div().w(px(190.)).child(
                Input::new(input)
                    .id("own-link-format")
                    .aria_label(tr("Own format"))
                    .disabled(blocked),
            )
        }))
        .child(ui_button(
            cx,
            "save-own-link-format",
            "Use own format",
            blocked,
            false,
            cx.listener(|this, _, _, cx| this.save_own_link_format(cx)),
        ))
    }

    fn save_own_link_format(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.link_format_input else {
            return;
        };
        let own = input.read(cx).value().trim().to_owned();
        if !app_core::LinkFormat::own_is_valid(&own) {
            self.settings_status = "Your own link format must contain {url}".into();
            cx.notify();
            return;
        }
        self.change_preferences(
            |preferences| {
                preferences.link_format = app_core::LinkFormat::Own;
                preferences.own_link_format = own;
            },
            cx,
        );
    }

    fn render_desktop_message(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "desktop-message",
            "Show a message on the desktop",
            "After a capture or upload, unless this window is in front.",
            self.preferences.desktop_message,
            |preferences, on| preferences.desktop_message = on,
            cx,
        )
    }

    /// One of several values in the shared preference block.
    #[cfg(target_os = "windows")]
    #[allow(clippy::too_many_arguments)]
    fn preference_choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        title: &'static str,
        note: &'static str,
        choices: &'static [T],
        label: impl Fn(T) -> gpui::SharedString,
        field: fn(&mut app_core::CapturePreferences) -> &mut T,
        usable: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let current = *field(&mut self.preferences.clone());
        row(cx, title, note).child(choice_menu(
            cx,
            (id, 0),
            title.into(),
            choices.iter().copied().map(label).collect(),
            choices.iter().position(|choice| *choice == current).unwrap_or(0),
            !usable || self.settings_loading || self.settings_saving,
            move |this, index, cx| {
                if let Some(choice) = choices.get(index) {
                    this.change_preferences(|preferences| *field(preferences) = *choice, cx);
                }
            },
        ))
    }

    /// A choice about the desktop message.
    #[cfg(target_os = "windows")]
    fn message_choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        title: &'static str,
        note: &'static str,
        choices: &'static [T],
        label: impl Fn(T) -> gpui::SharedString,
        field: fn(&mut app_core::CapturePreferences) -> &mut T,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let usable = self.preferences.desktop_message;
        self.preference_choice(id, title, note, choices, label, field, usable, cx)
    }

    fn capture_step(&self, index: usize, cx: &mut Context<Self>) -> gpui::Div {
        let steps = &self.preferences.after_capture;
        match index {
            0 => self.preference(
                "ask-after-capture",
                "Ask what to do",
                "Opens a menu at the mouse pointer: edit, pin, upload, copy text, own programs and more.",
                steps.ask,
                |preferences, on| preferences.after_capture.ask = on,
                cx,
            ),
            1 => self.preference(
                "pin-after-capture",
                "Pin to the screen",
                "Keeps every new screenshot above the other windows until you close it.",
                steps.pin,
                |preferences, on| preferences.after_capture.pin = on,
                cx,
            ),
            _ => self.preference(
                "reveal-after-capture",
                "Show in folder",
                "Opens the folder with the saved file selected.",
                steps.reveal,
                |preferences, on| preferences.after_capture.reveal = on,
                cx,
            ),
        }
    }

    #[cfg(target_os = "windows")]
    fn render_sounds(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "capture-sounds",
            "Play a sound",
            "After a capture and after an upload, even if sounds are off in Windows.",
            self.preferences.sounds,
            |preferences, on| preferences.sounds = on,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn window_switch(&self, index: usize, cx: &mut Context<Self>) -> gpui::Div {
        match index {
            0 => self.preference(
                "window-content-only",
                "Windows without title bar",
                "Captures only the content of a window. For the active window and a window from the list.",
                self.preferences.window_content_only,
                |preferences, on| preferences.window_content_only = on,
                cx,
            ),
            _ => self.preference(
                "window-shadow",
                "Shadow around windows",
                "Adds a soft shadow on a transparent background to a captured window.",
                self.preferences.window_shadow,
                |preferences, on| preferences.window_shadow = on,
                cx,
            ),
        }
    }

    #[cfg(target_os = "windows")]
    fn render_series_interval(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference_choice(
            "series-interval",
            "Every",
            "Time between two screenshots of the chosen area.",
            &[1, 2, 5, 10, 30, 60, 300, 900],
            |seconds: u16| match seconds {
                1 => "1 second".into(),
                60 => "1 minute".into(),
                seconds if seconds > 60 => format!("{} minutes", seconds / 60).into(),
                _ => format!("{seconds} seconds").into(),
            },
            |preferences| &mut preferences.series.interval_seconds,
            true,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_series_count(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference_choice(
            "series-count",
            "Number",
            "Ends earlier when you stop it. All of them are saved.",
            &[5, 10, 25, 50, 100, 250, 1000],
            |count: u16| format!("{count} screenshots").into(),
            |preferences| &mut preferences.series.count,
            true,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_device(&self, camera: bool, cx: &mut Context<Self>) -> gpui::Div {
        use crate::screen_jobs::Devices;
        if matches!(self.recording_devices, Devices::Unknown) {
            // After this frame; nothing may change while it is drawn.
            let owner = cx.entity().downgrade();
            cx.defer(move |cx| {
                owner.update(cx, |this, cx| this.ask_for_devices(cx)).ok();
            });
        }
        let recording = &self.preferences.recording;
        let (id, title, first, chosen, used) = if camera {
            let chosen = &recording.camera_device;
            ("camera-device", "Which camera", "First camera", chosen, recording.camera)
        } else {
            let chosen = &recording.microphone_device;
            let used = recording.microphone;
            ("microphone-device", "Which microphone", "Default of Windows", chosen, used)
        };
        let known = match &self.recording_devices {
            Devices::Known(devices) if camera => devices.cameras.clone(),
            Devices::Known(devices) => devices.microphones.clone(),
            _ => Vec::new(),
        };
        let asked = matches!(self.recording_devices, Devices::Known(_));
        let mut labels = vec![gpui::SharedString::from(first)];
        labels.extend(known.iter().map(|device| device.name.clone().into()));
        let mut selected = 0;
        if let Some(chosen) = chosen {
            selected = match known.iter().position(|device| device.id == chosen.id) {
                Some(index) => index + 1,
                None => {
                    labels.push(if asked {
                        format!("{} (not connected)", chosen.name).into()
                    } else {
                        chosen.name.clone().into()
                    });
                    labels.len() - 1
                }
            };
        }
        row(cx, title, "").child(choice_menu(
            cx,
            (id, 0),
            title.into(),
            labels,
            selected,
            !used || !asked || self.settings_loading || self.settings_saving,
            move |this, index, cx| {
                let device = match index.checked_sub(1) {
                    None => None,
                    Some(index) => match known.get(index) {
                        Some(device) => Some(device.clone()),
                        // The one that is not connected stays chosen.
                        None => return,
                    },
                };
                this.change_preferences(
                    |preferences| {
                        let recording = &mut preferences.recording;
                        if camera {
                            recording.camera_device = device;
                        } else {
                            recording.microphone_device = device;
                        }
                    },
                    cx,
                );
            },
        ))
    }

    #[cfg(target_os = "windows")]
    fn render_camera_corner(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference_choice(
            "camera-corner",
            "Camera position",
            "Corner of the recording that shows the camera.",
            &app_core::ScreenCorner::ALL,
            |corner: app_core::ScreenCorner| corner.label().into(),
            |preferences| &mut preferences.recording.camera_corner,
            self.preferences.recording.camera,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_camera_shape(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference_choice(
            "camera-shape",
            "Camera shape",
            "A circle shows the middle of the camera picture.",
            &app_core::CameraShape::ALL,
            |shape: app_core::CameraShape| shape.label().into(),
            |preferences| &mut preferences.recording.camera_shape,
            self.preferences.recording.camera,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_video_quality(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference_choice(
            "video-quality",
            "Video quality",
            "High keeps more detail and makes larger files. Also used by Trim or convert.",
            &app_core::VideoQuality::ALL,
            |quality: app_core::VideoQuality| quality.label().into(),
            |preferences| &mut preferences.recording.quality,
            true,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_video_format(&self, cx: &mut Context<Self>) -> gpui::Div {
        use crate::screen_jobs::H265;
        if self.h265 == H265::Unknown {
            // After this frame; nothing may change while it is drawn.
            let owner = cx.entity().downgrade();
            cx.defer(move |cx| {
                owner.update(cx, |this, cx| this.ask_for_h265(cx)).ok();
            });
        }
        let (note, usable) = match self.h265 {
            H265::Known(true) => {
                ("H.265 makes smaller files, but some programs and websites cannot play it.", true)
            }
            H265::Known(false) => ("This PC cannot record H.265.", false),
            _ => ("Checking what this PC can do…", false),
        };
        self.preference_choice(
            "video-format",
            "Video format",
            note,
            &[false, true],
            |h265| if h265 { "H.265" } else { "H.264" }.into(),
            |preferences| &mut preferences.recording.h265,
            // Settings from another PC can always be changed back.
            usable || self.preferences.recording.h265,
            cx,
        )
    }

    fn render_open_link(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "open-upload-link",
            "Open the link",
            "Shows every finished upload in your browser.",
            self.preferences.open_upload_link,
            |preferences, on| preferences.open_upload_link = on,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_message_preview(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.message_choice(
            "message-preview",
            "Preview",
            "The picture in the message. Click it to edit.",
            &app_core::MessagePreview::ALL,
            |size| size.label().into(),
            |preferences| &mut preferences.message_preview,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_message_seconds(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.message_choice(
            "message-seconds",
            "Show for",
            "Waits while the mouse is on the message or an upload is running.",
            &[3, 6, 10, 20, 60, 0],
            |seconds| match seconds {
                0 => "Until closed".into(),
                _ => format!("{seconds} seconds").into(),
            },
            |preferences| &mut preferences.message_seconds,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_message_corner(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.message_choice(
            "message-corner",
            "Position",
            "Corner of the primary display.",
            &app_core::ScreenCorner::ALL,
            |corner| corner.label().into(),
            |preferences| &mut preferences.message_corner,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn render_capture_pointer(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "capture-pointer",
            "Include the mouse pointer",
            "",
            self.preferences.capture_pointer,
            |preferences, on| preferences.capture_pointer = on,
            cx,
        )
    }

    #[cfg(target_os = "windows")]
    fn recording_switch(&self, index: usize, cx: &mut Context<Self>) -> gpui::Div {
        let recording = &self.preferences.recording;
        match index {
            0 => self.preference(
                "record-computer-sound",
                "Computer sound",
                "Records what you hear. A GIF has no sound.",
                recording.computer_sound,
                |preferences, on| preferences.recording.computer_sound = on,
                cx,
            ),
            1 => self.preference(
                "record-microphone",
                "Microphone",
                "Records your voice. A GIF has no sound.",
                recording.microphone,
                |preferences, on| preferences.recording.microphone = on,
                cx,
            ),
            2 => self.preference(
                "record-camera",
                "Camera",
                "Shows your camera in a corner of the recording.",
                recording.camera,
                |preferences, on| preferences.recording.camera = on,
                cx,
            ),
            3 => self.preference(
                "record-smooth",
                "Smooth recording",
                "Records 60 instead of 30 pictures per second, or 50 in a GIF. The file gets larger.",
                recording.smooth,
                |preferences, on| preferences.recording.smooth = on,
                cx,
            ),
            5 => self.preference(
                "record-highlight-pointer",
                "Highlight the mouse",
                "Marks the pointer with a yellow circle and every click with a red one. Needs the mouse pointer in the recording.",
                recording.highlight_pointer,
                |preferences, on| preferences.recording.highlight_pointer = on,
                cx,
            ),
            _ => self.preference(
                "record-pointer",
                "Mouse pointer",
                "",
                recording.pointer,
                |preferences, on| preferences.recording.pointer = on,
                cx,
            ),
        }
    }

    #[cfg(target_os = "windows")]
    fn render_recording_start(&self, cx: &mut Context<Self>) -> gpui::Div {
        const WAIT: [u8; 4] = [0, 3, 5, 10];
        let recording = &self.preferences.recording;
        let blocked = self.settings_loading || self.settings_saving;
        row(cx, "Start", "Time to get ready after choosing the area.").child(choice_menu(
            cx,
            ("recording-countdown", 0),
            "Start".into(),
            ["Start at once", "Start after 3 s", "Start after 5 s", "Start after 10 s"]
                .map(Into::into)
                .to_vec(),
            WAIT.iter()
                .position(|wait| *wait == recording.countdown_seconds)
                .unwrap_or(0),
            blocked,
            |this, index, cx| {
                this.change_preferences(
                    |preferences| preferences.recording.countdown_seconds = WAIT[index.min(3)],
                    cx,
                )
            },
        ))
    }

    #[cfg(target_os = "windows")]
    fn render_recording_length(&self, cx: &mut Context<Self>) -> gpui::Div {
        const LENGTH: [(&str, u16); 7] = [
            ("Until stopped", 0),
            ("10 seconds", 10),
            ("30 seconds", 30),
            ("1 minute", 60),
            ("5 minutes", 300),
            ("15 minutes", 900),
            ("30 minutes", 1800),
        ];
        let recording = &self.preferences.recording;
        let blocked = self.settings_loading || self.settings_saving;
        row(
            cx,
            "Length",
            "A video ends after 60 minutes, a GIF after 60 seconds at the latest.",
        )
        .child(choice_menu(
            cx,
            ("recording-length", 0),
            "Length".into(),
            LENGTH.map(|(label, _)| label.into()).to_vec(),
            LENGTH
                .iter()
                .position(|(_, length)| *length == recording.length_seconds)
                .unwrap_or(0),
            blocked,
            |this, index, cx| {
                this.change_preferences(
                    |preferences| preferences.recording.length_seconds = LENGTH[index.min(6)].1,
                    cx,
                )
            },
        ))
    }

    #[cfg(target_os = "windows")]
    fn render_watched_folders(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.settings_loading || self.settings_saving;
        let folders = &self.preferences.watched_folders;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                row(cx, "Folders", "New PNG, JPEG and WebP files appear in the library.").child(
                    ui_button(
                        cx,
                        "add-watched-folder",
                        "Add folder…",
                        blocked || folders.len() >= app_core::MAX_WATCHED_FOLDERS,
                        false,
                        cx.listener(|this, _, _, cx| this.add_watched_folder(cx)),
                    ),
                ),
            )
            .children(folders.iter().enumerate().map(|(index, folder)| {
                let problem = self
                    .watched
                    .problems
                    .iter()
                    .find(|(path, _)| path == std::path::Path::new(folder))
                    .map(|(_, error)| error.clone());
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .child(div().text_ellipsis().child(folder.clone()))
                            .children(problem.map(|error| {
                                hint(cx, format!("Not watched: {error}")).text_xs()
                            })),
                    )
                    .child(
                        Button::new(("remove-watched-folder", index))
                            .ghost()
                            .small()
                            .label(tr("Remove"))
                            .accessibility_label(tr(format!("Stop watching {folder}")))
                            .disabled(blocked)
                            .on_click(cx.listener({
                                let folder = folder.clone();
                                move |this, _, _, cx| {
                                    this.change_preferences(
                                        |preferences| {
                                            preferences.watched_folders.retain(|kept| *kept != folder)
                                        },
                                        cx,
                                    )
                                }
                            })),
                    )
            }))
    }

    #[cfg(target_os = "windows")]
    fn render_upload_watched(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "upload-watched",
            "Upload new files",
            "Sends every new picture, GIF and MP4 of these folders to the chosen destination.",
            self.preferences.upload_watched,
            |preferences, on| preferences.upload_watched = on,
            cx,
        )
    }

    fn render_style_automatic(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "style-automatic",
            "Frame every new screenshot",
            "Uses the background and effects below, also when you finish the tools.",
            self.preferences.style.automatic,
            |preferences, on| preferences.style.automatic = on,
            cx,
        )
    }

    fn render_remember_window(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.preference(
            "remember-window",
            "Remember window and program",
            "Lets you search for them in the library. Stays on this computer.",
            self.preferences.remember_window,
            |preferences, on| preferences.remember_window = on,
            cx,
        )
    }

    fn render_capture_format(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Screenshot format",
            "For screenshots saved automatically. JPEG uses the quality below.",
        )
        .child(
            div().flex_none().child(
                RadioGroup::new("capture-format")
                    .layout(gpui::Axis::Horizontal)
                    .children(
                        app_core::ImageExportFormat::ALL.map(app_core::ImageExportFormat::label),
                    )
                    .selected_index(app_core::ImageExportFormat::ALL.iter().position(|format| {
                        Some(*format) == self.capture_format
                    }))
                    .disabled(page.unavailable || self.capture_format.is_none())
                    .on_change(cx.listener(|this, index, _, cx| {
                        if let Some(format) = app_core::ImageExportFormat::ALL.get(*index) {
                            this.choose_capture_format(*format, cx);
                        }
                    })),
            ),
        )
    }

    fn render_color_format(&self, cx: &mut Context<Self>) -> gpui::Div {
        use app_core::ColorFormat;
        let labels = ColorFormat::ALL.map(|format| format.write([255, 128, 0]).into());
        let chosen = self.preferences.color_format;
        row(cx, "Color format", "F changes it while you pick a color.").child(choice_menu(
            cx,
            ("color-format", 0),
            "Color format".into(),
            labels.to_vec(),
            ColorFormat::ALL.iter().position(|format| *format == chosen).unwrap_or(0),
            self.settings_saving,
            |this, index, cx| {
                let format = ColorFormat::ALL[index % ColorFormat::ALL.len()];
                this.change_preferences(|preferences| preferences.color_format = format, cx);
            },
        ))
    }

    #[cfg(target_os = "windows")]
    fn render_text_language(&self, cx: &mut Context<Self>) -> gpui::Div {
        let found = self.text_languages.clone().unwrap_or_default();
        let mut labels: Vec<gpui::SharedString> = vec!["Automatic".into()];
        labels.extend(found.iter().map(|(_, name)| name.clone().into()));
        let selected = found
            .iter()
            .position(|(tag, _)| *tag == self.preferences.text_language)
            .map_or(0, |index| index + 1);
        row(
            cx,
            "Text language",
            if found.is_empty() {
                "Uses the languages of your system."
            } else {
                "For copying text from the screen. Add languages in Windows Settings."
            },
        )
        .child(choice_menu(
            cx,
            ("text-language", 0),
            "Text language".into(),
            labels,
            selected,
            found.is_empty() || self.settings_saving,
            move |this, index, cx| {
                let tag = index
                    .checked_sub(1)
                    .and_then(|index| found.get(index))
                    .map(|(tag, _)| tag.clone())
                    .unwrap_or_default();
                this.change_preferences(|preferences| preferences.text_language = tag, cx);
            },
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
                .accessibility_label(tr("Remove metadata"))
                .disabled(self.settings_loading || self.settings_saving || self.uploads_blocked())
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.persist_strip_metadata_on_upload(*checked, cx)
                })),
        )
    }

    fn render_proxy(&self, cx: &mut Context<Self>) -> gpui::Div {
        use app_core::NetworkProxy;
        let chosen = NetworkProxy::parse(&self.preferences.proxy).unwrap_or(NetworkProxy::System);
        let blocked = self.settings_loading || self.settings_saving;
        row(
            cx,
            "Proxy",
            "For HTTP uploads, S3 and updates. FTP and SFTP always connect directly.",
        )
        .child(choice_menu(
            cx,
            ("network-proxy", 0),
            "Proxy".into(),
            vec!["Like the system".into(), "None".into(), "Own address".into()],
            match chosen {
                NetworkProxy::System => 0,
                NetworkProxy::Direct => 1,
                NetworkProxy::Address(_) => 2,
            },
            blocked,
            |this, index, cx| match index {
                0 => this.change_preferences(|preferences| preferences.proxy.clear(), cx),
                1 => this.change_preferences(|preferences| preferences.proxy = "direct".into(), cx),
                _ => this.save_proxy_address(cx),
            },
        ))
        .children(self.proxy_input.iter().map(|input| {
            div().w(px(190.)).child(
                Input::new(input)
                    .id("proxy-address")
                    .aria_label(tr("Address of your proxy"))
                    .disabled(blocked),
            )
        }))
        .child(ui_button(
            cx,
            "save-proxy-address",
            "Use address",
            blocked,
            false,
            cx.listener(|this, _, _, cx| this.save_proxy_address(cx)),
        ))
    }

    fn save_proxy_address(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.proxy_input else {
            return;
        };
        let address = input.read(cx).value().trim().to_owned();
        if address.is_empty() {
            self.settings_status = "Enter the address of your proxy first".into();
            cx.notify();
            return;
        }
        self.change_preferences(|preferences| preferences.proxy = address, cx);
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
        let labels: Vec<gpui::SharedString> = OUTPUT_CHOICES.map(Into::into).to_vec();
        // Every row keeps the same columns, and a narrow window wraps them.
        let last_column = !self.upload_named.is_empty() || !self.preferences.shortcuts.is_empty();
        const CARD: f32 = 34.;
        let room = (page.width - NAV_WIDTH - 48.).min(crate::ui::SETTINGS_WIDTH.into()) - CARD;
        let table = room >= 550. + if last_column { LAST_COLUMN + 8. } else { 0. };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(table.then(|| {
                // Names of the columns below.
                let name = |text: &'static str, width| hint(cx, text).text_xs().w(px(width));
                div()
                    .flex()
                    .gap_2()
                    .child(name("Command", 0.).flex_1())
                    .child(name("Shortcut", 210.))
                    .child(name("Result", OUTPUT_COLUMN))
                    .when(last_column, |view| view.child(name("Upload to", LAST_COLUMN)))
            }))
            .child(
                div()
                    .id("capture-output-task-profiles")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(app_core::CaptureHotkeys::LABELS.into_iter().enumerate().map(
                        |(task, label)| {
                            let selected = output_choice(self.output_task_profiles[task]);
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w(px(150.)).text_sm().child(tr(label)))
                                .child(self.render_shortcut_field(task, disabled, cx))
                                .child(div().w(px(OUTPUT_COLUMN)).child(choice_menu(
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
                                .when(last_column && (table || !self.upload_named.is_empty()), |row| {
                                    row.child(
                                        div()
                                            .w(px(LAST_COLUMN))
                                            .children(self.render_task_destination(task, cx)),
                                    )
                                })
                                .children(self.shortcut_note(task).map(|note| {
                                    div()
                                        .id(("shortcut-note", task))
                                        .test_support()
                                        .aria_label(tr(note.clone()))
                                        .w_full()
                                        .child(hint(cx, note).text_xs())
                                }))
                        },
                    )),
            )
            .when(!self.upload_named.is_empty(), |view| {
                view.child(hint(
                    cx,
                    "The destination is selected when that command starts. This alone does not upload anything.",
                ))
            })
            .map(|_page| {
                #[cfg(target_os = "windows")]
                let _page = _page.child(self.render_extra_shortcuts(disabled, cx));
                _page
            })
            .map(|_page| {
                #[cfg(target_os = "windows")]
                let _page = _page.child(self.preference(
                    "pause-in-fullscreen",
                    "Pause for full screen programs",
                    "Games and videos get the keys while they fill a display. The shortcut that pauses keeps working.",
                    self.preferences.pause_in_fullscreen,
                    |preferences, on| preferences.pause_in_fullscreen = on,
                    cx,
                ));
                _page
            })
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
                    .map(|_row| {
                        #[cfg(target_os = "windows")]
                        let _row = _row.child(capture_button(
                            cx,
                            "pause-shortcuts",
                            if self.shortcuts_paused() {
                                "Resume shortcuts"
                            } else {
                                "Pause shortcuts"
                            },
                            disabled,
                            cx.listener(|this, _, _, cx| this.toggle_shortcuts(cx)),
                        ));
                        _row
                    })
                    .child(capture_button(
                        cx,
                        "restore-hotkeys",
                        "Restore defaults",
                        disabled,
                        cx.listener(|this, _, _, cx| {
                            this.save_hotkeys(app_core::CaptureHotkeys::default(), cx)
                        }),
                    )),
            )
    }

    fn render_diagnostics(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(row(
                cx,
                "Diagnostics",
                "State of the tray icon and the capture windows, and a test of them.",
            )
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
            )))
            .when(self.diagnostics, |view| {
                view.child(hint(cx, self.tray_status.clone()))
                    .child(hint(
                        cx,
                        format!("{} overlay window(s)", self.overlays.len()),
                    ))
                    .child(div().flex().flex_wrap().gap_2().child(capture_button(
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
                    )))
            })
    }
}

/// The Store keeps its copy up to date by itself, so nothing can be chosen there.
fn updates(owner: &gpui::WeakEntity<CaptureWorkspace>) -> SettingGroup {
    let group = SettingGroup::new(tr("Updates"))
        .item(item(
            owner,
            &["update", "version", "Check for updates"],
            |this, _, cx| this.render_update_status(cx),
        ));
    if app_core::from_store() {
        return group;
    }
    group
        .item(item(
            owner,
            &["Check automatically", "automatic updates", "github"],
            |this, _, cx| this.render_update_automatic(cx),
        ))
        .item(item(
            owner,
            &["Nightly builds", "beta", "preview versions", "development"],
            |this, _, cx| this.render_update_nightlies(cx),
        ))
}

fn section_groups(
    section: SettingsSection,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
) -> Vec<SettingGroup> {
    let group = |title: &'static str| SettingGroup::new(tr(title));
    let message = group("Desktop message")
        .item(item(
            owner,
            &["Show a message on the desktop", "desktop message", "notification", "toast"],
            |this, _, cx| this.render_desktop_message(cx),
        ));
    #[cfg(target_os = "windows")]
    let message = message
        .item(item(
            owner,
            &["Preview", "desktop message", "toast"],
            |this, _, cx| this.render_message_preview(cx),
        ))
        .item(item(
            owner,
            &["Show for", "desktop message", "toast", "duration", "seconds"],
            |this, _, cx| this.render_message_seconds(cx),
        ))
        .item(item(
            owner,
            &["Position", "desktop message", "toast", "corner"],
            |this, _, cx| this.render_message_corner(cx),
        ));
    let taking = group("Taking a screenshot")
        .item(item(
            owner,
            &["Delay", "timer", "countdown"],
            |this, page, cx| this.render_delay(page, cx),
        ));
    #[cfg(target_os = "windows")]
    let taking = taking
        .item(item(
            owner,
            &["Include the mouse pointer", "mouse pointer", "cursor"],
            |this, _, cx| this.render_capture_pointer(cx),
        ))
        .item(item(
            owner,
            &["Windows without title bar", "window frame", "client area", "content"],
            |this, _, cx| this.window_switch(0, cx),
        ))
        .item(item(owner, &["Shadow around windows", "Shadow", "window frame"], |this, _, cx| {
            this.window_switch(1, cx)
        }));
    let after = group("After a capture")
        .description(tr("Used for every screenshot, and by Enter in the tools. Hold Ctrl while releasing the mouse to annotate one."))
        .item(item(
            owner,
            &["after capture", "copy", "save", "annotate"],
            |this, page, cx| this.render_output_profile(page, cx),
        ));
    #[cfg(target_os = "windows")]
    let after = after.item(item(
        owner,
        &["Ask what to do", "after capture", "quick menu", "tasks"],
        |this, _, cx| this.capture_step(0, cx),
    ));
    let after = after
        .item(item(
            owner,
            &["In the clipboard", "clipboard", "ocr", "file path", "after capture"],
            |this, _, cx| this.render_capture_clipboard(cx),
        ))
        .item(item(owner, &["Pin to the screen", "after capture"], |this, _, cx| {
            this.capture_step(1, cx)
        }))
        .item(item(owner, &["Show in folder", "after capture", "explorer"], |this, _, cx| {
            this.capture_step(2, cx)
        }))
        .item(item(
            owner,
            &["Own programs", "after capture", "actions", "open with", "command"],
            |this, _, cx| this.render_capture_programs(cx),
        ));
    #[cfg(target_os = "windows")]
    let after =
        after.item(item(owner, &["Play a sound", "sound", "notification"], |this, _, cx| {
            this.render_sounds(cx)
        }));
    match section {
        SettingsSection::General => vec![
            group("Appearance")
                .item(item(
                    owner,
                    &["Theme", "color", "dark", "light", "oldschool", "classic"],
                    |this, _, cx| this.render_theme(cx),
                ))
                .item(item(
                    owner,
                    &["Own themes", "color", "import theme", "export theme", "share", "json"],
                    |this, _, cx| this.render_own_themes(cx),
                )),
            group("Language and start")
                // Also findable in the language somebody is looking for.
                .item(item(
                    owner,
                    &[
                        "Language", "translation", "german", "deutsch", "sprache",
                        "spanish", "español", "idioma",
                        "french", "français", "langue",
                        "portuguese", "português", "língua",
                        "chinese", "中文", "简体中文", "语言",
                        "hindi", "हिन्दी", "भाषा",
                        "russian", "русский", "язык",
                        "indonesian", "bahasa indonesia",
                        "bengali", "বাংলা", "ভাষা",
                        "japanese", "日本語", "言語",
                        "korean", "한국어", "언어",
                    ],
                    |this, _, cx| this.render_language(cx),
                ))
                .item(item(
                    owner,
                    &["Start with the system", "startup", "autostart", "login", "tray"],
                    |this, _, cx| this.render_autostart(cx),
                )),
            message,
        ],
        SettingsSection::Capture => vec![
            after,
            taking,
            #[cfg(target_os = "windows")]
            group("Series of screenshots")
                .item(item(
                    owner,
                    &["Every", "series", "interval", "time lapse"],
                    |this, _, cx| this.render_series_interval(cx),
                ))
                .item(item(
                    owner,
                    &["Number", "series", "count"],
                    |this, _, cx| this.render_series_count(cx),
                )),
            group("Background and effects")
                .description(tr("For one image: More actions in the library, Background and effects."))
                .item(item(
                    owner,
                    &["Frame every new screenshot", "beautify", "automatic effects", "watermark"],
                    |this, _, cx| this.render_style_automatic(cx),
                ))
                .item(item(
                    owner,
                    &["Space", "Round corners", "Shadow", "Border", "background", "corners", "sepia", "grayscale", "Look"],
                    |this, _, cx| this.style_controls(style::StyleOf::Screenshots, cx),
                )),
            #[cfg(target_os = "windows")]
            group("Copy text from screen")
                .item(item(
                    owner,
                    &["Text language", "ocr", "recognize"],
                    |this, _, cx| this.render_text_language(cx),
                ))
                .item(item(
                    owner,
                    &["Correct the text", "ocr", "recognize", "window"],
                    |this, _, cx| {
                        this.preference(
                            "correct-text",
                            "Correct the text",
                            "Also opens the copied text in a small window where you can change it.",
                            this.preferences.correct_text,
                            |preferences, on| preferences.correct_text = on,
                            cx,
                        )
                    },
                )),
            group("Pick a color").item(item(
                owner,
                &["Color format", "hex", "rgb", "hsl", "hsv", "cmyk"],
                |this, _, cx| this.render_color_format(cx),
            )),
        ],
        #[cfg(target_os = "windows")]
        SettingsSection::Recording => vec![
            group("Sound")
                .item(item(
                    owner,
                    &["Computer sound", "audio", "video"],
                    |this, _, cx| this.recording_switch(0, cx),
                ))
                .item(item(
                    owner,
                    &["Microphone", "audio", "voice"],
                    |this, _, cx| this.recording_switch(1, cx),
                ))
                .item(item(
                    owner,
                    &["Which microphone", "audio", "voice", "device"],
                    |this, _, cx| this.render_device(false, cx),
                )),
            group("Picture")
                .item(item(
                    owner,
                    &["Mouse pointer", "mouse", "cursor"],
                    |this, _, cx| this.recording_switch(4, cx),
                ))
                .item(item(
                    owner,
                    &["Highlight the mouse", "mouse", "click", "cursor"],
                    |this, _, cx| this.recording_switch(5, cx),
                ))
                .item(item(
                    owner,
                    &["Camera", "webcam"],
                    |this, _, cx| this.recording_switch(2, cx),
                ))
                .item(item(
                    owner,
                    &["Which camera", "webcam", "device"],
                    |this, _, cx| this.render_device(true, cx),
                ))
                .item(item(
                    owner,
                    &["Camera position", "webcam", "corner"],
                    |this, _, cx| this.render_camera_corner(cx),
                ))
                .item(item(
                    owner,
                    &["Smooth recording", "frames per second", "fps", "60", "gif", "video"],
                    |this, _, cx| this.recording_switch(3, cx),
                )),
            group("Start and length")
                .item(item(
                    owner,
                    &["Start", "countdown", "delay"],
                    |this, _, cx| this.render_recording_start(cx),
                ))
                .item(item(
                    owner,
                    &["Length", "duration", "gif"],
                    |this, _, cx| this.render_recording_length(cx),
                )),
            group("Quality")
                .item(item(
                    owner,
                    &["Video quality", "bitrate", "size", "small"],
                    |this, _, cx| this.render_video_quality(cx),
                ))
                .item(item(
                    owner,
                    &["Video format", "h265", "hevc", "h264", "codec"],
                    |this, _, cx| this.render_video_format(cx),
                ))
                .item(item(
                    owner,
                    &["Camera shape", "webcam", "circle", "round"],
                    |this, _, cx| this.render_camera_shape(cx),
                )),
        ],
        SettingsSection::Files => vec![
            group("Folder and names")
                .item(item(
                    owner,
                    &["Save folder", "directory", "path"],
                    |this, page, cx| this.render_folder(page, cx),
                ))
                .item(item(
                    owner,
                    &["Normal names", "File names", "template", "date", "counter", "random", "cuid2"],
                    |this, page, cx| this.render_file_names(page, cx),
                ))
                .item(item(
                    owner,
                    &["Names with a program", "window title", "Program", "template"],
                    |this, page, cx| this.render_window_names(page, cx),
                ))
                .item(item(
                    owner,
                    &["Subfolder", "One folder per month", "month folders"],
                    |this, page, cx| this.render_folder_template(page, cx),
                ))
                .item(item(
                    owner,
                    &["Example", "Save", "File names", "Subfolder"],
                    |this, page, cx| this.render_name_example(page, cx),
                ))
                .item(item(
                    owner,
                    &["Counter", "number"],
                    |this, page, cx| this.render_counter(page, cx),
                )),
            group("Formats")
                .item(item(
                    owner,
                    &["Screenshot format", "png", "jpeg", "webp"],
                    |this, page, cx| this.render_capture_format(page, cx),
                ))
                .item(item(
                    owner,
                    &["“Save as” format", "png", "jpeg", "webp"],
                    |this, page, cx| this.render_save_format(page, cx),
                ))
                .item(item(
                    owner,
                    &["JPEG quality", "compression"],
                    |this, page, cx| this.render_jpeg_quality(page, cx),
                )),
            group("Library")
                .item(item(
                    owner,
                    &["Remember window and program", "window title", "privacy"],
                    |this, _, cx| this.render_remember_window(cx),
                )),
            #[cfg(target_os = "windows")]
            group("Watched folders")
                .item(item(
                    owner,
                    &["Folders", "watch folder", "import", "automatic"],
                    |this, _, cx| this.render_watched_folders(cx),
                ))
                .item(item(
                    owner,
                    &["Upload new files", "automatic upload"],
                    |this, _, cx| this.render_upload_watched(cx),
                )),
        ],
        SettingsSection::Shortcuts => vec![
            group("Shortcuts and results")
                .description(tr("Click a shortcut and press the new keys. They work while the app is in the background."))
                .item(item(
                    owner,
                    &["Shortcuts", "hotkeys", "keyboard", "after capture", "destination", "full screen", "game", "pause"],
                    |this, page, cx| this.render_commands(page, cx),
                )),
        ],
        SettingsSection::Uploads => vec![
            group("Destinations")
                .item(item(
                    owner,
                    &["Shotlet Cloud", "account", "sign in", "sign out", "cloud", "Login"],
                    |this, _, cx| this.render_cloud(cx),
                ))
                .item(item(
                    owner,
                    &["Current destination", "destination", "server", "test", "Login", "token", "password", "api key", "credentials"],
                    |this, _, cx| this.render_destination(cx),
                ))
                .item(item(
                    owner,
                    &["Saved destinations", "names", "profiles"],
                    |this, _, cx| this.render_saved_destinations(cx),
                ))
                .item(item(
                    owner,
                    &["Add a destination", "Set up", "server", "sharex", "s3", "ftp", "sftp", "profile", "Import ShareX…"],
                    |this, _, cx| this.render_new_destination(cx),
                ))
                .item(item(
                    owner,
                    &["Import and export", "import destinations", "export destinations", "sharex", "backup"],
                    |this, _, cx| this.render_destination_files(cx),
                )),
            group("After a capture")
                .item(item(
                    owner,
                    &["Upload right away", "after capture", "automatic upload", "share"],
                    |this, _, cx| this.render_upload_after_capture(cx),
                )),
            group("Every upload")
                .item(item(
                    owner,
                    &["Copy the link", "copy link", "clipboard"],
                    |this, _, cx| this.render_copy_link(cx),
                ))
                .item(item(
                    owner,
                    &["Link format", "markdown", "html", "bbcode", "forum"],
                    |this, _, cx| this.render_link_format(cx),
                ))
                .item(item(
                    owner,
                    &["Open the link", "browser"],
                    |this, _, cx| this.render_open_link(cx),
                ))
                .item(item(
                    owner,
                    &["Name on the server", "file name", "random", "privacy"],
                    |this, _, cx| this.render_upload_name(cx),
                ))
                .item(item(
                    owner,
                    &["Remove metadata", "privacy", "exif"],
                    |this, _, cx| this.render_strip_metadata(cx),
                )),
            #[cfg(target_os = "windows")]
            group("Explorer")
                .item(item(
                    owner,
                    &["Explorer menu", "context menu", "right click", "files", "folder"],
                    |this, _, cx| this.render_explorer_menu(cx),
                )),
        ],
        SettingsSection::System => vec![
            updates(owner),
            group("Advanced")
                .item(item(
                    owner,
                    &["Proxy", "network", "company", "internet"],
                    |this, _, cx| this.render_proxy(cx),
                ))
                .item(item(
                    owner,
                    &["Settings file", "backup", "export settings", "import settings"],
                    |this, page, cx| this.render_backup(page, cx),
                ))
                .item(item(
                    owner,
                    &["Diagnostics", "troubleshooting", "overlay"],
                    |this, page, cx| this.render_diagnostics(page, cx),
                ))
                .item(item(
                    owner,
                    &["Quit Shotlet", "quit", "exit"],
                    |this, _, cx| this.render_quit(cx),
                )),
        ],
    }
}
