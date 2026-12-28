//! Left column: capture first, then what happens afterwards. Every entry opens beside itself.
use super::flyout::{Entry, Menu};
use super::*;

/// Copy, save and annotate as switches; the stored value stays one of the four profiles.
fn profile_from(copy: bool, save: bool) -> Option<CaptureOutputProfile> {
    match (copy, save) {
        (true, true) => Some(CaptureOutputProfile::SaveAndCopy),
        (true, false) => Some(CaptureOutputProfile::CopyOnly),
        (false, true) => Some(CaptureOutputProfile::SaveOnly),
        (false, false) => None,
    }
}

fn profile_summary(profile: CaptureOutputProfile) -> &'static str {
    match profile {
        CaptureOutputProfile::SaveAndCopy => "Copy and save",
        CaptureOutputProfile::CopyOnly => "Copy",
        CaptureOutputProfile::SaveOnly => "Save",
        CaptureOutputProfile::AnnotateFirst => "Open editor",
    }
}

fn nav_button(
    cx: &App,
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    value: Option<gpui::SharedString>,
    opens: bool,
) -> Button {
    let dense = theme::current(cx).workbench || theme::current(cx).classic;
    let muted = cx.theme().muted_foreground;
    Button::new(id)
        .ghost()
        .w_full()
        .h(px(match (value.is_some(), dense) {
            (true, true) => 40.,
            (true, false) => 46.,
            (false, true) => 28.,
            (false, false) => 34.,
        }))
        .px_2()
        .accessibility_label(tr(match &value {
            Some(value) => format!("{label}: {value}"),
            None => label.into(),
        }))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .child(ui_icon(cx, icon, 16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .text_sm()
                        .child(tr(label))
                        .children(value.map(|value| {
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(muted)
                                .text_ellipsis()
                                .child(tr(value))
                        })),
                )
                .when(opens, |row| {
                    row.child(ui_icon(cx, "open-submenu", 14.).text_color(muted))
                }),
        )
}

impl CaptureWorkspace {
    pub(super) fn render_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let dense = theme::current(cx).workbench || theme::current(cx).classic;
        let capture = self.render_menu_flyout(
            "capture-flyout",
            Entry::Capture,
            nav_button(cx, "nav-capture", "select-region", "Capture", None, true),
            capture_menu,
            cx,
        );
        let upload = self.render_menu_flyout(
            "upload-flyout",
            Entry::Upload,
            nav_button(cx, "nav-upload", "nav-uploads", "Upload", None, true),
            upload_menu,
            cx,
        );
        let tools = self.render_menu_flyout(
            "tools-flyout",
            Entry::Tools,
            nav_button(cx, "nav-tools", "nav-tools", "Tools", None, true),
            tools_menu,
            cx,
        );
        let destination = self.render_menu_flyout(
            "destination-flyout",
            Entry::Destination,
            nav_button(
                cx,
                "nav-destination",
                "nav-destination",
                "Upload to",
                Some(self.destination_name()),
                true,
            ),
            destination_menu,
            cx,
        );
        div()
            .id("workspace-nav")
            .flex_none()
            .w(px(NAV_WIDTH))
            .h_full()
            .min_h_0()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .bg(colors.sidebar)
            .border_r_1()
            .border_color(colors.border)
            .overflow_y_scroll()
            .child(
                Button::new("new-capture")
                    .primary()
                    .w_full()
                    .flex_none()
                    .h(px(if dense { 32. } else { 38. }))
                    .mb_2()
                    .icon(
                        ui_icon(cx, "capture-options", 16.)
                            .text_color(colors.primary_foreground),
                    )
                    .label(tr("New screenshot"))
                    .tooltip(tr("Freeze the screen, pick an area or window, then annotate, copy or save"))
                    .disabled(!Cmd::NewScreenshot.enabled(self))
                    .on_click(cx.listener(|this, _, _, cx| this.select_region_to_edit(cx))),
            )
            .child(capture)
            .child(upload)
            .child(tools)
            .child(div().flex_none().my_1().h(px(1.)).bg(colors.border))
            .child(self.render_after_capture(cx))
            .child(destination)
            .child(div().flex_1())
            .child(
                nav_button(cx, "sidebar-folder", "sidebar-folder", "Folder", None, false)
                    .tooltip(tr("Show the screenshots folder"))
                    .disabled(self.output_directory.is_none())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(path) = &this.output_directory {
                            cx.reveal_path(path);
                        }
                    })),
            )
            .child(
                nav_button(cx, "nav-settings", "nav-settings", "Settings", None, false).on_click(
                    cx.listener(|this, _, _, cx| this.show_page(ControlPage::Settings, cx)),
                ),
            )
    }

    fn render_after_capture(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.entity().downgrade();
        let trigger = nav_button(
            cx,
            "nav-after-capture",
            "nav-after",
            "After capture",
            Some(profile_summary(self.output_profile).into()),
            true,
        );
        self.render_flyout(
            "after-capture",
            Entry::AfterCapture,
            trigger,
            cx,
            move |popover| {
                popover.content(move |_, _, cx| {
                    owner
                        .update(cx, |this, cx| {
                            this.render_after_capture_options(cx).into_any_element()
                        })
                        .unwrap_or_else(|_| div().into_any_element())
                })
            },
        )
    }

    /// The same three choices in the menu and on the settings page.
    pub(super) fn render_after_capture_options(&self, cx: &mut Context<Self>) -> gpui::Div {
        let profile = self.output_profile;
        let blocked = self.work_blocked() || self.preview_active;
        let edits = profile == CaptureOutputProfile::AnnotateFirst;
        let (copy, save) = (profile.copies(), profile.saves());
        let option = |id: &'static str,
                      title: &'static str,
                      note: &'static str,
                      on: bool,
                      disabled: bool,
                      next: Option<CaptureOutputProfile>,
                      cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .text_sm()
                        .child(tr(title))
                        .child(hint(cx, note).text_xs()),
                )
                .child(
                    Switch::new(id)
                        .checked(on)
                        .accessibility_label(tr(title))
                        .disabled(blocked || disabled || next.is_none())
                        .on_change(cx.listener(move |this, _, _, cx| {
                            if let Some(next) = next {
                                this.choose_output_profile(next, cx);
                            }
                        })),
                )
        };
        div()
            .w(px(300.))
            .flex()
            .flex_col()
            .gap_3()
            .child(option(
                "after-capture-copy",
                "Copy to clipboard",
                "Paste it right away",
                copy,
                edits,
                profile_from(!copy, save),
                cx,
            ))
            .child(option(
                "after-capture-save",
                "Save to folder",
                "Keeps it in your images",
                save,
                edits,
                profile_from(copy, !save),
                cx,
            ))
            .child(option(
                "after-capture-edit",
                "Open the editor first",
                "You copy or save from there",
                edits,
                false,
                Some(if edits {
                    CaptureOutputProfile::SaveAndCopy
                } else {
                    CaptureOutputProfile::AnnotateFirst
                }),
                cx,
            ))
            .child(
                hint(
                    cx,
                    if self.preferences.upload_after_capture {
                        "Applies to Region, Window and Display. Captures are also uploaded."
                    } else {
                        "Applies to Region, Window and Display. Nothing uploads on its own."
                    },
                )
                .text_xs(),
            )
    }

    fn destination_name(&self) -> gpui::SharedString {
        let Some(current) = &self.upload_destination else {
            return "Not set up".into();
        };
        self.upload_named
            .iter()
            .find(|entry| entry.profile() == current)
            .map_or_else(|| current.origin().into(), |entry| entry.name().to_owned().into())
    }

    pub(super) fn add_destination(&mut self, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        self.show_settings(SettingsSection::Destinations, cx);
        self.open_destination_form(true, cx);
    }

    /// Choosing in the menu is meant to last, so it is also remembered.
    pub(super) fn choose_destination(&mut self, name: &str, cx: &mut Context<Self>) {
        self.use_named_upload_destination(name, cx);
        self.persist_upload_destination(false, cx);
    }
}

fn capture_menu(
    menu: Menu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    window: &mut Window,
    cx: &mut Context<Menu>,
) -> Menu {
    let menu = commands(
        menu,
        owner,
        &[
            Cmd::Region,
            Cmd::PickWindow,
            Cmd::PickDisplay,
            Cmd::PrimaryDisplay,
            Cmd::AllDisplays,
            #[cfg(target_os = "windows")]
            Cmd::SeveralAreas,
            Cmd::LastRegion,
        ],
        cx,
    )
    .separator();
    let delay = owner.clone();
    let icon = Some(ui_icon(cx, "delayed-region", 16.));
    let menu = menu.submenu_with_icon(icon, tr("With delay"), window, cx, move |menu, _, cx| {
        let Some(app) = delay.upgrade() else {
            return menu;
        };
        let app = app.read(cx);
        let (current, blocked, counting) = (
            app.capture_delay_seconds,
            app.capture_input_busy() || app.output_blocks_capture(),
            app.capture_delay.is_some(),
        );
        let menu = commands(
            menu,
            &delay,
            if counting {
                &[Cmd::CancelDelay]
            } else {
                &[
                    Cmd::DelayedRegion,
                    #[cfg(target_os = "windows")]
                    Cmd::DelayedWindow,
                    #[cfg(target_os = "windows")]
                    Cmd::DelayedDisplay,
                ]
            },
            cx,
        )
        .separator()
        .label(tr("Wait for"));
        [2, 3, 5, 10]
            .into_iter()
            .fold(menu, |menu, seconds| {
                let owner = delay.clone();
                menu.item(
                    PopupMenuItem::new(tr(format!("{seconds} seconds")))
                        .checked(current == seconds)
                        .disabled(blocked)
                        .on_click(move |_, _, cx| {
                            owner
                                .update(cx, |this, cx| this.set_capture_delay(seconds, cx))
                                .ok();
                        }),
                )
            })
    });
    commands(menu, owner, &[Cmd::ExactRegion], cx)
}

fn upload_menu(
    menu: Menu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    _: &mut Window,
    cx: &mut Context<Menu>,
) -> Menu {
    let ready = owner
        .upgrade()
        .is_some_and(|app| app.read(cx).upload_destination.is_some());
    let menu = commands(menu, owner, &[Cmd::UploadLatest, Cmd::UploadFile, Cmd::UploadClipboard], cx);
    let menu = if ready {
        menu
    } else {
        commands(menu, owner, &[Cmd::AddDestination], cx)
    };
    commands(menu.separator(), owner, &[Cmd::UploadHistory], cx)
}

fn tools_menu(
    menu: Menu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    _: &mut Window,
    cx: &mut Context<Menu>,
) -> Menu {
    let menu = commands(
        menu.label(tr("From the screen")),
        owner,
        &[
            Cmd::ScreenText,
            Cmd::ScreenQr,
            Cmd::ScreenColor,
            Cmd::ScreenMeasure,
            Cmd::PinRegion,
        ],
        cx,
    );
    #[cfg(target_os = "windows")]
    let menu = commands(
        menu.separator().label(tr("Record")),
        owner,
        &[Cmd::ScrollCapture, Cmd::RecordVideo, Cmd::RecordGif],
        cx,
    );
    commands(
        menu.separator().label(tr("Images")),
        owner,
        &[Cmd::OpenImage, Cmd::PasteImage, Cmd::AddImages],
        cx,
    )
}

fn destination_menu(
    menu: Menu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    _: &mut Window,
    cx: &mut Context<Menu>,
) -> Menu {
    let Some(app) = owner.upgrade() else {
        return menu;
    };
    let app = app.read(cx);
    let blocked = app.uploads_blocked() || app.quitting;
    let mut listed = false;
    let mut menu = menu;
    for entry in &app.upload_named {
        let current = app.upload_destination.as_ref() == Some(entry.profile());
        listed |= current;
        let (name, owner) = (entry.name().to_owned(), owner.clone());
        menu = menu.item(
            PopupMenuItem::new(name.clone())
                .checked(current)
                .disabled(blocked)
                .on_click(move |_, _, cx| {
                    owner
                        .update(cx, |this, cx| this.choose_destination(&name, cx))
                        .ok();
                }),
        );
    }
    if let Some(current) = app.upload_destination.as_ref().filter(|_| !listed) {
        menu = menu.item(
            PopupMenuItem::new(current.origin())
                .checked(true)
                .disabled(true),
        );
    }
    let menu = if app.upload_destination.is_some() || !app.upload_named.is_empty() {
        menu.separator()
    } else {
        menu
    };
    commands(
        menu,
        owner,
        &[
            Cmd::AddDestination,
            Cmd::ImportShareX,
            Cmd::Settings(SettingsSection::Destinations),
        ],
        cx,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_switches_map_to_stored_profiles_and_never_to_nothing() {
        for profile in [
            CaptureOutputProfile::CopyOnly,
            CaptureOutputProfile::SaveOnly,
            CaptureOutputProfile::SaveAndCopy,
        ] {
            assert_eq!(
                profile_from(profile.copies(), profile.saves()),
                Some(profile)
            );
        }
        assert_eq!(profile_from(false, false), None);
    }
}
