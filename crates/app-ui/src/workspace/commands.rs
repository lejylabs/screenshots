//! One list of commands for the menus, the search and the keyboard, so none of them can drift.
use super::*;
use crate::tools::{self, ScreenTool};
use crate::ui::{
    Command as Palette, CommandGroup, CommandItem, CommandState, PopupMenu, WindowExt as _,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Cmd {
    NewScreenshot,
    Region,
    PickWindow,
    PickDisplay,
    PrimaryDisplay,
    AllDisplays,
    LastRegion,
    ExactRegion,
    #[cfg(target_os = "windows")]
    SeveralAreas,
    DelayedRegion,
    #[cfg(target_os = "windows")]
    DelayedWindow,
    #[cfg(target_os = "windows")]
    DelayedDisplay,
    CancelDelay,
    ScreenText,
    ScreenQr,
    ScreenColor,
    ScreenMeasure,
    PinRegion,
    #[cfg(target_os = "windows")]
    ScrollCapture,
    #[cfg(target_os = "windows")]
    RecordVideo,
    #[cfg(target_os = "windows")]
    RecordGif,
    #[cfg(target_os = "windows")]
    RecordSound,
    #[cfg(target_os = "windows")]
    Series,
    QrCode,
    OpenImage,
    PasteImage,
    AddImages,
    UploadLatest,
    UploadFile,
    UploadFolder,
    UploadClipboard,
    UploadHistory,
    AddDestination,
    ImportShareX,
    Images,
    OpenFolder,
    CheckUpdates,
    Settings(SettingsSection),
    Quit,
}

impl Cmd {
    const CAPTURE: &'static [Self] = &[
        Self::NewScreenshot,
        Self::Region,
        Self::PickWindow,
        Self::PickDisplay,
        Self::PrimaryDisplay,
        Self::AllDisplays,
        Self::LastRegion,
        #[cfg(target_os = "windows")]
        Self::SeveralAreas,
        Self::ExactRegion,
        Self::DelayedRegion,
        #[cfg(target_os = "windows")]
        Self::DelayedWindow,
        #[cfg(target_os = "windows")]
        Self::DelayedDisplay,
    ];
    const TOOLS: &'static [Self] = &[
        Self::ScreenText,
        Self::ScreenQr,
        Self::ScreenColor,
        Self::ScreenMeasure,
        Self::PinRegion,
        #[cfg(target_os = "windows")]
        Self::ScrollCapture,
        #[cfg(target_os = "windows")]
        Self::RecordVideo,
        #[cfg(target_os = "windows")]
        Self::RecordGif,
        #[cfg(target_os = "windows")]
        Self::RecordSound,
        #[cfg(target_os = "windows")]
        Self::Series,
        Self::QrCode,
        Self::OpenImage,
        Self::PasteImage,
        Self::AddImages,
    ];
    const UPLOAD: &'static [Self] = &[
        Self::UploadLatest,
        Self::UploadFile,
        Self::UploadFolder,
        Self::UploadClipboard,
        Self::UploadHistory,
        Self::AddDestination,
        Self::ImportShareX,
    ];
    const APP: &'static [Self] = &[
        Self::Images,
        Self::OpenFolder,
        Self::CheckUpdates,
        Self::Settings(SettingsSection::General),
        Self::Settings(SettingsSection::Capture),
        #[cfg(target_os = "windows")]
        Self::Settings(SettingsSection::Recording),
        Self::Settings(SettingsSection::Files),
        Self::Settings(SettingsSection::Shortcuts),
        Self::Settings(SettingsSection::Uploads),
        Self::Settings(SettingsSection::System),
        Self::Quit,
    ];

    pub(in crate::workspace) fn label(self, app: &CaptureWorkspace) -> gpui::SharedString {
        let delay = app.capture_delay_seconds;
        match self {
            Self::NewScreenshot => "New screenshot".into(),
            Self::Region => "Region".into(),
            Self::PickWindow => "Window…".into(),
            Self::PickDisplay => "Display…".into(),
            Self::PrimaryDisplay => "Primary display".into(),
            Self::AllDisplays => "All displays".into(),
            Self::LastRegion => "Last region again".into(),
            Self::ExactRegion => "Exact region and presets…".into(),
            #[cfg(target_os = "windows")]
            Self::SeveralAreas => "Several areas…".into(),
            Self::DelayedRegion => format!("Region in {delay} s").into(),
            #[cfg(target_os = "windows")]
            Self::DelayedWindow => format!("Active window in {delay} s").into(),
            #[cfg(target_os = "windows")]
            Self::DelayedDisplay => format!("Active display in {delay} s").into(),
            Self::CancelDelay => "Cancel countdown".into(),
            Self::ScreenText => "Copy text from screen".into(),
            Self::ScreenQr => "Read QR code from screen".into(),
            Self::ScreenColor => "Pick a color".into(),
            Self::ScreenMeasure => "Measure in pixels".into(),
            Self::PinRegion => "Pin a region to the screen".into(),
            #[cfg(target_os = "windows")]
            Self::ScrollCapture => "Scrolling capture".into(),
            #[cfg(target_os = "windows")]
            Self::RecordVideo => "Record video".into(),
            #[cfg(target_os = "windows")]
            Self::RecordGif => "Record GIF".into(),
            #[cfg(target_os = "windows")]
            Self::RecordSound => "Record sound only".into(),
            #[cfg(target_os = "windows")]
            Self::Series => "Series of screenshots…".into(),
            Self::QrCode => "Create QR code…".into(),
            Self::OpenImage => "Open image in editor…".into(),
            Self::PasteImage => "Edit image from clipboard".into(),
            Self::AddImages => "Add images to library…".into(),
            Self::UploadLatest => "Upload latest screenshot".into(),
            Self::UploadFile => "Upload file…".into(),
            Self::UploadFolder => "Upload folder…".into(),
            Self::UploadClipboard => "Upload clipboard".into(),
            Self::UploadHistory => "Upload history".into(),
            Self::AddDestination => "Add destination…".into(),
            Self::ImportShareX => "Import ShareX uploader…".into(),
            Self::Images => "Images".into(),
            Self::OpenFolder => "Open screenshots folder".into(),
            Self::CheckUpdates => "Check for updates".into(),
            Self::Settings(section) => format!("Settings: {}", section.title()).into(),
            Self::Quit => "Quit Shotlet".into(),
        }
    }

    pub(in crate::workspace) fn icon(self) -> &'static str {
        match self {
            Self::NewScreenshot => "capture-options",
            Self::Region | Self::LastRegion | Self::ExactRegion => "select-region",
            #[cfg(target_os = "windows")]
            Self::SeveralAreas => "select-region",
            Self::PickWindow => "pick-window",
            Self::PickDisplay | Self::PrimaryDisplay | Self::AllDisplays => "nav-sources",
            Self::DelayedRegion | Self::CancelDelay => "delayed-region",
            #[cfg(target_os = "windows")]
            Self::DelayedWindow | Self::DelayedDisplay => "delayed-region",
            Self::ScreenText => "screen-text",
            Self::ScreenQr | Self::QrCode => "screen-qr",
            Self::ScreenColor => "screen-color",
            Self::ScreenMeasure => "screen-measure",
            Self::PinRegion => "pin-region",
            #[cfg(target_os = "windows")]
            Self::ScrollCapture => "scroll-capture",
            #[cfg(target_os = "windows")]
            Self::RecordVideo | Self::RecordGif | Self::RecordSound => "record-screen",
            #[cfg(target_os = "windows")]
            Self::Series => "delayed-region",
            Self::OpenImage => "edit-history-file",
            Self::PasteImage => "paste-image",
            Self::AddImages => "add-images",
            Self::UploadLatest | Self::UploadFile | Self::UploadFolder | Self::UploadClipboard => {
                "nav-uploads"
            },
            Self::UploadHistory => "upload-history",
            Self::AddDestination | Self::ImportShareX => "add-destination",
            Self::Images => "nav-library",
            Self::OpenFolder => "sidebar-folder",
            Self::CheckUpdates => "check-updates",
            Self::Settings(_) => "nav-settings",
            Self::Quit => "sidebar-quit",
        }
    }

    /// Extra words people may type for the same thing.
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::NewScreenshot => &["annotate", "edit", "capture"],
            Self::Region => &["quick", "area", "crop", "select"],
            Self::PickDisplay | Self::PrimaryDisplay | Self::AllDisplays => {
                &["monitor", "screen", "fullscreen"]
            }
            Self::LastRegion => &["repeat"],
            #[cfg(target_os = "windows")]
            Self::SeveralAreas => &["multiple", "monitors", "displays", "across", "regions"],
            Self::ExactRegion => &["preset", "pixels", "coordinates"],
            Self::DelayedRegion => &["timer", "countdown", "delay"],
            #[cfg(target_os = "windows")]
            Self::DelayedWindow | Self::DelayedDisplay => &["timer", "countdown", "delay"],
            Self::ScreenText => &["ocr", "recognize"],
            Self::ScreenQr => &["barcode", "scan"],
            Self::QrCode => &["generate", "make", "link"],
            Self::ScreenColor => &["picker", "hex", "pipette"],
            Self::ScreenMeasure => &["ruler", "size", "distance"],
            Self::PinRegion => &["stick", "always on top", "float"],
            #[cfg(target_os = "windows")]
            Self::ScrollCapture => &["long", "page", "whole"],
            #[cfg(target_os = "windows")]
            Self::RecordVideo => &["mp4", "screen recording", "movie"],
            #[cfg(target_os = "windows")]
            Self::RecordGif => &["animation", "screen recording"],
            #[cfg(target_os = "windows")]
            Self::RecordSound => &["audio", "microphone", "voice", "m4a"],
            #[cfg(target_os = "windows")]
            Self::Series => &["interval", "timer", "automatic", "time lapse"],
            Self::AddImages => &["import"],
            Self::AddDestination => &["host", "server", "uploader"],
            Self::ImportShareX => &["sxcu"],
            Self::CheckUpdates => &["version", "upgrade"],
            Self::Settings(section) => section.keywords(),
            Self::Quit => &["exit", "close"],
            _ => &[],
        }
    }

    /// Shown next to the label: a global shortcut, or the key inside this window.
    pub(in crate::workspace) fn shortcut(self, app: &CaptureWorkspace) -> Option<gpui::SharedString> {
        let global = |index: usize| {
            let binding = &app.hotkey_bindings.0[index];
            (!binding.is_empty()).then(|| binding.clone().into())
        };
        let local = |key: &str| {
            Some(
                format!(
                    "{}+{key}",
                    if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" }
                )
                .into(),
            )
        };
        match self {
            Self::NewScreenshot => global(2).or_else(|| local("N")),
            Self::Region => global(1),
            Self::PrimaryDisplay => global(0),
            Self::LastRegion => global(4),
            Self::OpenImage => local("O"),
            Self::PasteImage => local("Shift+V"),
            Self::Images => local("1"),
            Self::UploadHistory => local("2"),
            Self::ExactRegion => local("3"),
            Self::Settings(SettingsSection::General) => local(","),
            _ => None,
        }
    }

    pub(in crate::workspace) fn enabled(self, app: &CaptureWorkspace) -> bool {
        let ready = !app.work_blocked();
        let capture = !app.captures_blocked();
        let screen = !app.capture_input_busy() && !app.output_blocks_capture() && !app.tool_busy;
        let capabilities = app.capture_capabilities();
        let uploads = !app.uploads_blocked();
        match self {
            Self::NewScreenshot | Self::Region | Self::DelayedRegion => capture,
            #[cfg(target_os = "windows")]
            Self::DelayedWindow | Self::DelayedDisplay => capture,
            Self::PrimaryDisplay => capture && !app.xcap_displays.is_empty(),
            Self::PickWindow => capture && capabilities.capture_window,
            Self::PickDisplay => capture && capabilities.capture_display,
            Self::AllDisplays => {
                capture
                    && !(app.output_profile.requires_single_image() && app.xcap_displays.len() > 1)
            }
            Self::LastRegion => capture && !app.preview_active && app.last_region.is_some(),
            Self::ExactRegion => capabilities.capture_region,
            Self::CancelDelay => app.capture_delay.is_some(),
            Self::ScreenText | Self::ScreenQr => screen && tools::installed(),
            Self::ScreenColor | Self::ScreenMeasure | Self::PinRegion => screen,
            #[cfg(target_os = "windows")]
            Self::SeveralAreas
            | Self::ScrollCapture
            | Self::RecordVideo
            | Self::RecordGif
            | Self::RecordSound
            | Self::Series => screen,
            Self::QrCode => {
                !app.image_input_busy() && tools::installed() && app.output_directory.is_some()
            }
            Self::OpenImage | Self::PasteImage => !app.image_input_busy(),
            Self::AddImages => ready && !app.history_loading,
            Self::UploadLatest => {
                ready
                    && uploads
                    && app.upload_destination.is_some()
                    && (app.last_saved.is_some() || app.last_capture.is_some())
            }
            Self::UploadFile | Self::UploadFolder | Self::UploadClipboard => {
                ready && uploads && app.upload_destination.is_some()
            }
            Self::AddDestination | Self::ImportShareX => uploads && !app.quitting,
            Self::OpenFolder => app.output_directory.is_some(),
            Self::UploadHistory
            | Self::Images
            | Self::CheckUpdates
            | Self::Settings(_)
            | Self::Quit => true,
        }
    }

    pub(in crate::workspace) fn run(
        self,
        app: &mut CaptureWorkspace,
        window: &mut Window,
        cx: &mut Context<CaptureWorkspace>,
    ) {
        match self {
            Self::NewScreenshot => app.select_region_to_edit(cx),
            Self::Region => app.open_overlays(OverlayMode::Fullscreen, cx),
            Self::PickWindow => app.open_palette(PaletteMode::Windows, window, cx),
            Self::PickDisplay => app.open_palette(PaletteMode::Displays, window, cx),
            Self::PrimaryDisplay => app.capture_primary(cx),
            Self::AllDisplays => app.capture_all(cx),
            Self::LastRegion => app.repeat_last_region(cx),
            Self::ExactRegion => app.show_page(ControlPage::Sources, cx),
            Self::DelayedRegion => app.start_delayed_region(cx),
            #[cfg(target_os = "windows")]
            Self::DelayedWindow => app.start_delayed_capture(DelayedCapture::ActiveWindow, cx),
            #[cfg(target_os = "windows")]
            Self::DelayedDisplay => app.start_delayed_capture(DelayedCapture::ActiveDisplay, cx),
            Self::CancelDelay => app.cancel_capture_delay(cx),
            Self::ScreenText => app.start_screen_tool(ScreenTool::Text, cx),
            Self::ScreenQr => app.start_screen_tool(ScreenTool::Qr, cx),
            Self::ScreenColor => app.start_screen_tool(ScreenTool::Color, cx),
            Self::ScreenMeasure => app.start_screen_tool(ScreenTool::Measure, cx),
            Self::PinRegion => app.start_screen_tool(ScreenTool::Pin, cx),
            #[cfg(target_os = "windows")]
            Self::SeveralAreas => app.start_screen_tool(ScreenTool::Areas, cx),
            #[cfg(target_os = "windows")]
            Self::ScrollCapture => app.start_screen_tool(ScreenTool::Scroll, cx),
            #[cfg(target_os = "windows")]
            Self::RecordVideo => app.start_screen_tool(ScreenTool::Video, cx),
            #[cfg(target_os = "windows")]
            Self::RecordGif => app.start_screen_tool(ScreenTool::Gif, cx),
            #[cfg(target_os = "windows")]
            Self::RecordSound => app.start_sound_recording(cx),
            #[cfg(target_os = "windows")]
            Self::Series => app.start_screen_tool(ScreenTool::Series, cx),
            Self::QrCode => app.open_qr_dialog(None, cx),
            Self::OpenImage => app.open_image(cx),
            Self::PasteImage => app.paste_image(cx),
            Self::AddImages => {
                app.show_page(ControlPage::History, cx);
                app.import_history_images(cx);
            }
            Self::UploadLatest => app.start_upload(cx),
            Self::UploadFile => app.upload_file(cx),
            Self::UploadFolder => app.upload_folder(cx),
            Self::UploadClipboard => app.upload_clipboard(cx),
            Self::UploadHistory => app.show_page(ControlPage::Uploads, cx),
            Self::AddDestination => app.add_destination(cx),
            Self::ImportShareX => {
                app.show_settings(SettingsSection::Uploads, cx);
                app.import_sharex_destination(cx);
            }
            Self::Images => app.show_page(ControlPage::History, cx),
            Self::OpenFolder => {
                if let Some(path) = &app.output_directory {
                    cx.reveal_path(path);
                }
            }
            Self::Settings(section) => app.show_settings(section, cx),
            Self::CheckUpdates => {
                app.show_settings(SettingsSection::System, cx);
                app.check_for_updates(true, cx);
            }
            Self::Quit => cx.defer(close_application),
        }
    }

    pub(in crate::workspace) fn menu_item(
        self,
        owner: &gpui::WeakEntity<CaptureWorkspace>,
        app: &CaptureWorkspace,
        cx: &App,
    ) -> PopupMenuItem {
        let label = self.label(app);
        let shown = tr(label.clone());
        let item = match self.shortcut(app) {
            None => PopupMenuItem::new(shown),
            Some(keys) => PopupMenuItem::element(move |_, cx| {
                div()
                    .id(label.clone())
                    .test_support()
                    .role(gpui::Role::Label)
                    .aria_label(shown.clone())
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_6()
                    .child(div().flex_1().child(shown.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(keys.clone()),
                    )
            }),
        };
        let owner = owner.clone();
        item.icon(ui_icon(cx, self.icon(), 16.))
            .disabled(!self.enabled(app))
            .on_click(move |_, window, cx| {
                owner
                    .update(cx, |this, cx| self.run(this, window, cx))
                    .ok();
            })
    }
}

/// Adds commands to a menu, reading their state at the moment the menu opens.
pub(in crate::workspace) fn commands(
    menu: PopupMenu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    list: &[Cmd],
    cx: &App,
) -> PopupMenu {
    let Some(app) = owner.upgrade() else {
        return menu;
    };
    let app = app.read(cx);
    list.iter()
        .fold(menu, |menu, cmd| menu.item(cmd.menu_item(owner, app, cx)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteMode {
    Commands,
    Windows,
    Displays,
}

#[derive(Clone)]
enum Choice {
    Run(Cmd),
    Capture(CaptureJob),
}

/// Search over all commands, or over the windows and displays that can be captured.
struct Finder {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    state: gpui::Entity<CommandState>,
    mode: PaletteMode,
    _owner_changed: gpui::Subscription,
}

type Section = (&'static str, Vec<(CommandItem, Choice)>);

impl Finder {
    fn command_sections(app: &CaptureWorkspace) -> Vec<Section> {
        [
            ("Capture", Cmd::CAPTURE),
            ("Tools", Cmd::TOOLS),
            ("Upload", Cmd::UPLOAD),
            ("App", Cmd::APP),
        ]
        .map(|(title, list)| {
            let items = list
                .iter()
                .map(|cmd| {
                    let name = cmd.label(app);
                    let label = tr(name.clone());
                    let keys = cmd.shortcut(app);
                    let icon = cmd.icon();
                    let enabled = cmd.enabled(app);
                    let text = label.clone();
                    let item = CommandItem::new(label, move |_, cx| {
                        choice_row(
                            cx,
                            icon,
                            text.clone(),
                            keys.clone().unwrap_or_default(),
                            enabled,
                        )
                    })
                    // English names are found in every language.
                    .keywords(
                        cmd.keywords()
                            .iter()
                            .copied()
                            .map(gpui::SharedString::from)
                            .chain([name])
                            .chain(language::keywords(cmd.keywords())),
                    )
                    .disabled(!enabled);
                    (item, Choice::Run(*cmd))
                })
                .collect();
            (title, items)
        })
        .into()
    }

    fn sources(app: &CaptureWorkspace, mode: PaletteMode) -> Vec<Section> {
        let enabled = !app.captures_blocked();
        let item = |icon, label: String, detail: String, job| {
            let (label, detail) = (
                gpui::SharedString::from(label),
                gpui::SharedString::from(detail),
            );
            let (name, keyword) = (label.clone(), detail.clone());
            let item = CommandItem::new(name, move |_, cx| {
                choice_row(cx, icon, label.clone(), detail.clone(), enabled)
            })
            .keywords([keyword])
            .disabled(!enabled);
            (item, Choice::Capture(job))
        };
        if mode == PaletteMode::Displays {
            let displays = app
                .xcap_displays
                .iter()
                .map(|display| {
                    item(
                        "nav-sources",
                        display.name.clone(),
                        format!(
                            "{}{} × {}",
                            if display.is_primary { tr("Primary · ") } else { "".into() },
                            display.width,
                            display.height
                        ),
                        CaptureJob::Display(display.id.clone()),
                    )
                })
                .collect();
            return vec![("Displays", displays)];
        }
        let windows = app
            .xcap_windows
            .iter()
            .filter(|window| {
                !window.is_minimized
                    && !window.title.is_empty()
                    && window.pid != std::process::id()
            })
            .map(|window| {
                item(
                    "pick-window",
                    window.title.chars().take(120).collect(),
                    window.app_name.chars().take(40).collect(),
                    CaptureJob::Window(window.id.clone()),
                )
            })
            .collect();
        vec![("Windows", windows)]
    }
}

fn choice_row(
    cx: &App,
    icon: &'static str,
    label: gpui::SharedString,
    detail: gpui::SharedString,
    enabled: bool,
) -> impl IntoElement + use<> {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .when(!enabled, |row| row.opacity(0.5))
        .child(ui_icon(cx, icon, 16.))
        .child(div().flex_1().min_w_0().text_ellipsis().child(label))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(detail),
        )
}

impl Render for Finder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div().into_any_element();
        };
        let app = owner.read(cx);
        let sections = match self.mode {
            PaletteMode::Commands => Self::command_sections(app),
            mode => Self::sources(app, mode),
        };
        let empty: gpui::SharedString = match self.mode {
            PaletteMode::Commands => "No matching command".into(),
            _ if app.refreshing => "Looking for windows and displays…".into(),
            PaletteMode::Windows => "No window to show".into(),
            PaletteMode::Displays => "No display to show".into(),
        };
        let mut choices = Vec::new();
        let mut palette = Palette::new(&self.state)
            .placeholder(tr(match self.mode {
                PaletteMode::Commands => "Search commands…",
                PaletteMode::Windows => "Which window?",
                PaletteMode::Displays => "Which display?",
            }))
            .max_h(px(380.))
            .empty(tr(empty));
        for (title, items) in sections {
            let (items, section): (Vec<_>, Vec<_>) = items.into_iter().unzip();
            choices.push(section);
            palette = palette.group(CommandGroup::new(tr(title), items));
        }
        let owner = self.owner.clone();
        palette
            .on_confirm(move |index, window, cx| {
                let choice = choices
                    .get(index.section)
                    .and_then(|section| section.get(index.row))
                    .cloned();
                window.close_dialog(cx);
                if let Some(choice) = choice {
                    owner
                        .update(cx, |this, cx| match choice {
                            Choice::Run(cmd) => cmd.run(this, window, cx),
                            Choice::Capture(job) => this.start_capture(vec![job], cx),
                        })
                        .ok();
                }
            })
            .into_any_element()
    }
}

impl CaptureWorkspace {
    pub(crate) fn open_palette(
        &mut self,
        mode: PaletteMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) || self.quitting {
            return;
        }
        self.dismiss_flyout(window, cx);
        if mode != PaletteMode::Commands {
            self.refresh_xcap_lists(cx);
        }
        let entity = cx.entity();
        let state = cx.new(|cx| CommandState::new(window, cx));
        let input = state.clone();
        let finder = cx.new(|cx| Finder {
            owner: entity.downgrade(),
            state,
            mode,
            _owner_changed: cx.observe(&entity, |_, _, cx| cx.notify()),
        });
        // The dialog takes focus first; the search field follows once, on its first frame.
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                let input = input.clone();
                window.defer(cx, move |window, cx| {
                    input.update(cx, |state, cx| state.focus(window, cx))
                });
            }
            dialog
                .close_button(false)
                .w(px(560.))
                .margin_top(px(72.))
                .p_0()
                .child(finder.clone())
        });
    }
}
