//! Left column: the pages, tools that start with one click, and menus for everything else.
use super::flyout::{Entry, Menu};
use super::*;

pub(super) fn nav_button(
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

/// Marks the entry whose page is open.
pub(super) fn marked(button: Button, shown: bool, cx: &App) -> Button {
    button.toggled(shown).when(shown, |button| {
        button.bg(cx.theme().accent).font_weight(gpui::FontWeight::MEDIUM)
    })
}

fn nav_title(cx: &App, title: &'static str) -> gpui::Div {
    hint(cx, title).flex_none().px_2().pt_3().pb_1().text_xs()
}

impl CaptureWorkspace {
    /// An entry that stays marked while its page is open.
    fn page_entry(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        page: ControlPage,
        cx: &mut Context<Self>,
    ) -> Button {
        marked(nav_button(cx, id, icon, label, None, false), self.page == page, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.show_page(page, cx)))
    }

    pub(super) fn render_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const TOOLS: [(&str, &str, Cmd); 5] = [
            ("tool-screen-text", "Copy text", Cmd::ScreenText),
            ("tool-screen-qr", "Read QR code", Cmd::ScreenQr),
            ("tool-screen-color", "Pick a color", Cmd::ScreenColor),
            ("tool-screen-measure", "Measure", Cmd::ScreenMeasure),
            ("tool-pin-region", "Pin to screen", Cmd::PinRegion),
        ];
        let colors = cx.theme().colors;
        let divided = theme::current(cx).sidebar == theme::current(cx).surface;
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
            nav_button(cx, "nav-tools", "nav-tools", "More tools", None, true),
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
        // In a low window this part scrolls; folder and settings stay in view.
        let entries = div()
            .id("workspace-nav-entries")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .overflow_y_scroll()
            .child(self.page_entry("nav-images", "nav-captures", "Images", ControlPage::History, cx))
            .child(self.page_entry(
                "nav-upload-history",
                "upload-history",
                "Upload history",
                ControlPage::Uploads,
                cx,
            ))
            .child(nav_title(cx, "Tools"))
            .children(TOOLS.map(|(id, label, cmd)| {
                nav_button(cx, id, cmd.icon(), label, None, false)
                    .tooltip(tr(cmd.label(self)))
                    .disabled(!cmd.enabled(self))
                    .on_click(cx.listener(move |this, _, window, cx| cmd.run(this, window, cx)))
            }))
            .child(tools)
            .child(nav_title(cx, "Sharing"))
            .child(upload)
            .child(destination);
        div()
            .id("workspace-nav")
            .flex_none()
            .w(px(NAV_WIDTH))
            .h_full()
            .min_h_0()
            .p_2()
            .flex()
            .flex_col()
            .gap(px(2.))
            .bg(colors.sidebar)
            .when(divided, |view| view.border_r_1().border_color(colors.border))
            .child(entries)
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
        self.show_settings(SettingsSection::Uploads, cx);
        self.open_destination_form(true, cx);
    }

    /// Choosing in the menu is meant to last, so it is also remembered.
    pub(super) fn choose_destination(&mut self, name: &str, cx: &mut Context<Self>) {
        self.use_named_upload_destination(name, cx);
        self.persist_upload_destination(false, cx);
    }
}

pub(super) fn capture_menu(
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
    let menu = commands(
        menu,
        owner,
        &[Cmd::UploadLatest, Cmd::UploadFile, Cmd::UploadFolder, Cmd::UploadClipboard],
        cx,
    );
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
    #[cfg(target_os = "windows")]
    let menu = commands(
        menu.label(tr("Record")),
        owner,
        &[
            Cmd::ScrollCapture,
            Cmd::RecordVideo,
            Cmd::RecordGif,
            Cmd::RecordSound,
            Cmd::Series,
        ],
        cx,
    );
    #[cfg(target_os = "windows")]
    let menu = menu.separator();
    commands(
        menu.label(tr("Images")),
        owner,
        &[Cmd::OpenImage, Cmd::PasteImage, Cmd::AddImages, Cmd::QrCode],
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
            Cmd::Settings(SettingsSection::Uploads),
        ],
        cx,
    )
}
