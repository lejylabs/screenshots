//! Phase 0 spike: GPUI overlay + XCap still capture on Windows.

use anyhow::Context as _;
#[cfg(all(target_os = "windows", screenshots_native_drop_acceptance))]
pub use gpui_platform_windows::run_native_drop_acceptance as run_windows_native_drop_acceptance;
#[cfg(target_os = "windows")]
pub use gpui_platform_windows::{
    NATIVE_DROP_CHILD_ARGUMENT as WINDOWS_NATIVE_DROP_ARGUMENT,
    NativeDropProcess as WindowsNativeDropProcess, NativeDropSpawner as WindowsNativeDropSpawner,
    install_native_drop_spawner as install_windows_native_drop_spawner,
    native_drop_receiver as run_windows_native_drop_receiver,
};
#[cfg(all(target_os = "windows", screenshots_native_drop_acceptance))]
mod windows_drop_acceptance;
#[cfg(all(target_os = "windows", screenshots_native_drop_acceptance))]
pub use windows_drop_acceptance::run as run_windows_native_drop_editor_acceptance;
/// Installs the existing isolated native worker for explicit Unix drop acquisition.
/// Startup stores one function pointer and reads no selection or pasteboard.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn install_unix_native_drop_reader() -> anyhow::Result<()> {
    gpui::install_native_drop_reader(|source, image, cancel| {
        use app_core::{NativeDropMime as Mime, NativeDropSource as Source};
        use std::sync::atomic::Ordering;
        let source = match source {
            gpui::NativeDropSource::X11 {
                display,
                source,
                target,
                types,
                extended,
                timestamp,
            } => Source::X11 {
                display: display.to_string(),
                source,
                target,
                types,
                extended,
                timestamp,
            },
            gpui::NativeDropSource::MacPasteboard { name, change_count } => Source::MacPasteboard {
                name: name.to_string(),
                change_count,
            },
        };
        let result = app_core::acquire_native_drop(source, image, &|| {
            if cancel.load(Ordering::Acquire) {
                Err(app_core::CaptureError::NativeCanceled)
            } else {
                Ok(())
            }
        })
        .ok()?;
        let data = if result.mime == Mime::UriList {
            gpui::NativeDropData::UriList(Arc::new(result.bytes))
        } else {
            let format = match result.mime {
                Mime::Png => gpui::ImageFormat::Png,
                Mime::Jpeg => gpui::ImageFormat::Jpeg,
                Mime::Webp => gpui::ImageFormat::Webp,
                Mime::Bmp => gpui::ImageFormat::Bmp,
                Mime::Tiff => gpui::ImageFormat::Tiff,
                Mime::UriList => unreachable!(),
            };
            gpui::NativeDropData::Image {
                format,
                bytes: (!result.bytes.is_empty()).then(|| Arc::new(result.bytes)),
            }
        };
        Some(gpui::NativeDropRead {
            data,
            root_offset: result.root_offset,
        })
    })
}

mod after_capture;
#[cfg(target_os = "windows")]
mod area_pick;
#[cfg(target_os = "windows")]
mod watched_folders;
mod assets;
mod language;
use language::tr;
mod caption;
mod capture_lifecycle;
mod desktop_message;
mod format_catalog;
mod output_queue;
mod selection;
mod pins;
mod shortcut_tasks;
mod tray_activity;
#[cfg(target_os = "windows")]
mod screen_jobs;
#[cfg(target_os = "windows")]
mod series;
mod text_window;
mod tools;
mod upload_source;
use upload_source::UploadSource;
pub use tools::{ImageTools, install_image_tools};
#[cfg(all(feature = "native-drop-probe", target_os = "linux"))]
mod native_drop_probe;
#[cfg(all(test, target_os = "linux"))]
mod native_probe;
#[cfg(all(feature = "native-drop-probe", target_os = "linux"))]
pub use native_drop_probe::run_native_x11_drop_probe;
#[cfg(all(test, target_os = "windows"))]
mod ui_gallery;
#[cfg(test)]
mod ui_tests;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix_native_services;
mod workspace;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use unix_native_services::rollback_unix_shortcuts;
use workspace::{capture_button, ui_button};
mod redaction_editor;
mod theme;
mod ui;
mod window;
use redaction_editor::{EditorOrigin, OutputMode, RedactionEditor};
use window::{OpenKitWindow, UiWindow as WindowHandle, app_window_options};

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
};

use app_core::CaptureRequest as CaptureJob;
use app_core::{
    CaptureBackend, CaptureOutputProfile, CapturedImage, DisplayInfo, WindowInfo, XcapBackend,
};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, DisplayId, FocusHandle, Focusable, IntoElement,
    KeyBinding, Pixels, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, actions, div, img, point, prelude::*, px, rgb, rgba, size,
};

actions!(
    spike,
    [
        OpenProbeOverlays,
        OpenFullscreenOverlays,
        CloseOverlay,
        CapturePrimary,
        CaptureAll,
        CaptureCenterRegion,
        NewScreenshot,
        OpenImage,
        PasteImage,
        ShowLibrary,
        ShowUploads,
        ShowSources,
        ShowSettings,
        ShowCommands,
        EditImage,
        CopyImage,
        RemoveImage,
        PreviousImage,
        NextImage,
        ImageAbove,
        ImageBelow,
        Quit
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OverlayMode {
    Probe,
    Fullscreen,
}

enum EditorImage {
    Captured(Box<CapturedImage>),
    SavedPng(PathBuf),
    File(PathBuf),
    Clipboard(app_core::NativeClipboardBackend),
    Encoded(Arc<Vec<u8>>),
    Url(app_core::ImageUrlSource),
}

#[derive(Clone, Copy)]
enum DelayedCapture {
    Region,
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    ActiveWindow,
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    ActiveDisplay,
}

struct ResidentController(gpui::Entity<CaptureWorkspace>);
impl gpui::Global for ResidentController {}

#[cfg(all(test, target_os = "windows"))]
struct ControlLatencyProbe {
    started: std::time::Instant,
    frames_ms: Arc<Mutex<Vec<f64>>>,
}
#[cfg(all(test, target_os = "windows"))]
impl gpui::Global for ControlLatencyProbe {}

#[cfg(all(test, target_os = "windows"))]
#[derive(Clone)]
struct RegionLatencyProbe {
    started: std::time::Instant,
    events: Arc<Mutex<Vec<(&'static str, f64)>>>,
}
#[cfg(all(test, target_os = "windows"))]
impl gpui::Global for RegionLatencyProbe {}
#[cfg(all(test, target_os = "windows"))]
impl RegionLatencyProbe {
    fn mark(&self, stage: &'static str) {
        self.events
            .lock()
            .unwrap()
            .push((stage, self.started.elapsed().as_secs_f64() * 1000.0));
    }
}

enum UiRequest {
    Control,
    Overlay(OverlayMode),
    RepeatRegion,
    Capture(Vec<CaptureJob>, CaptureOutputProfile, Option<bool>),
    Message,
    Pins,
    /// A recording without a picture.
    #[cfg(target_os = "windows")]
    Sound,
}

impl UiRequest {
    fn takes_no_picture(&self) -> bool {
        #[cfg(target_os = "windows")]
        if matches!(self, Self::Sound) {
            return true;
        }
        matches!(self, Self::Control | Self::Message | Self::Pins)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlPage {
    /// Saved images plus the latest capture.
    History,
    /// Exact pixel regions and presets.
    Sources,
    /// Links of finished uploads.
    Uploads,
    Settings,
}

#[derive(Clone, Copy)]
enum HistoryCommand {
    Edit,
    Style,
    Change(workspace::ImageChange),
    CopyImage,
    ReadText,
    ReadQr,
    Pin,
    Hash,
    Export,
    CopyPath,
    #[cfg(target_os = "windows")]
    CopyFile,
    Open,
    Reveal,
    Upload,
    Relink,
    Remove,
    #[cfg(target_os = "windows")]
    Recycle,
    #[cfg(target_os = "windows")]
    Trim,
}

#[derive(Clone, Copy)]
enum FileClipboardKind {
    Path,
    #[cfg(target_os = "windows")]
    File,
}

pub struct CaptureWorkspace {
    page: ControlPage,
    control: Option<AnyWindowHandle>,
    resident: bool,
    // Native UI backend ready; Unix GPU resources themselves are created per live window.
    graphics: bool,
    switching_graphics: bool,
    /// A global shortcut or a click on the tray icon is being handled: no menu of this program
    /// is closing on the screen.
    #[cfg(target_os = "windows")]
    from_shortcut: bool,
    #[cfg(target_os = "windows")]
    early_frames: Option<EarlyFrames>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_show_pending: bool,
    preview_active: bool,
    /// The next selection belongs to New screenshot and uses its settings; consumed like the tool.
    edit_selection: bool,
    /// Area preselected in the next selection, and whether it repeats the last one.
    preset_region: Option<(app_core::RememberedRegion, bool)>,
    /// Chosen before the frozen selection opens; consumed when its frame arrives.
    screen_tool: Option<tools::ScreenTool>,
    tool_busy: bool,
    tray_state: tray_activity::TrayState,
    /// The app window stays hidden while an area of the screen is being watched.
    screen_job: bool,
    #[cfg(target_os = "windows")]
    recording: Option<screen_jobs::Recording>,
    /// Whether videos can be H.265 here; asked when the setting is first shown.
    #[cfg(target_os = "windows")]
    h265: screen_jobs::H265,
    #[cfg(target_os = "windows")]
    recording_devices: screen_jobs::Devices,
    #[cfg(target_os = "windows")]
    series: Option<series::Series>,
    #[cfg(target_os = "windows")]
    cutting: Option<workspace::Cutting>,
    #[cfg(target_os = "windows")]
    watched: watched_folders::WatchedFolders,
    /// Chosen in the Explorer and waiting for their upload.
    #[cfg(target_os = "windows")]
    requested_uploads: std::collections::VecDeque<PathBuf>,
    /// What Windows said about the entry in the Explorer menu.
    #[cfg(target_os = "windows")]
    explorer_menu: Option<&'static str>,
    #[cfg(target_os = "windows")]
    explorer_menu_busy: bool,
    /// A click on the tray icon that can still become a double-click.
    #[cfg(target_os = "windows")]
    tray_click: Option<gpui::Task<()>>,
    /// Arrived while windows were being opened or closed.
    #[cfg(target_os = "windows")]
    waiting_event: Option<app_core::DesktopEvent>,
    autostart: Option<&'static str>,
    autostart_busy: bool,
    settings_section: workspace::SettingsSection,
    settings_visit: usize,
    status: workspace::StatusLine,
    grid_focus: FocusHandle,
    grid_columns: usize,
    library_grid: workspace::LibraryGrid,
    /// Shortcuts need a focused element; belongs to the window it was made for.
    focus_guard: Option<(gpui::WindowId, gpui::Subscription)>,
    focus_handle: FocusHandle,
    overlays: Vec<WindowHandle<Overlay>>,
    editor: Option<WindowHandle<RedactionEditor>>,
    editor_closing: bool,
    messages: desktop_message::Messages,
    pins: pins::Pins,
    text_windows: text_window::TextWindows,
    /// The extra shortcut whose capture is starting or running.
    shortcut_task: Option<shortcut_tasks::ShortcutTask>,
    /// Exists only while the settings want the pause for full screen programs.
    #[cfg(target_os = "windows")]
    fullscreen_watch: Option<app_core::FullscreenWatch>,
    /// Such a program is in front; false again once the user decided about the pause.
    #[cfg(target_os = "windows")]
    fullscreen_program: bool,
    /// The present pause was not chosen by the user and ends with the program.
    #[cfg(target_os = "windows")]
    paused_for_fullscreen: bool,
    backend: XcapBackend,
    #[cfg(test)]
    test_capture_capabilities: Option<app_core::CaptureCapabilities>,
    #[cfg(test)]
    test_library_load_cancel: Option<(Arc<std::sync::atomic::AtomicUsize>, usize)>,
    #[cfg(test)]
    test_selection_topology_after_prepare: bool,
    native_capture_cancel: Option<app_core::NativeCaptureCancellation>,
    native_sources_cancel: Option<app_core::NativeCaptureCancellation>,
    pick_targets_cancel: Option<app_core::NativeCaptureCancellation>,
    /// Windows behind the open selection, topmost first.
    selection_windows: Vec<WindowInfo>,
    capture_origin: CaptureOrigin,
    xcap_displays: Vec<DisplayInfo>,
    xcap_windows: Vec<WindowInfo>,
    refreshing: bool,
    diagnostics: bool,
    settings_loading: bool,
    settings_saving: bool,
    output_directory: Option<PathBuf>,
    pending_open_image: Option<PathBuf>,
    settings_status: String,
    hotkey_bindings: app_core::CaptureHotkeys,
    output_profile: CaptureOutputProfile,
    jpeg_quality: u8,
    export_format: app_core::ImageExportFormat,
    format_catalog: format_catalog::FormatCatalog,
    /// Format of automatic saves; read from its own file when the settings page needs it.
    capture_format: Option<app_core::ImageExportFormat>,
    text_languages: Option<Vec<(String, String)>>,
    export_size: app_core::ExportSize,
    export_dimension_input: Option<gpui::Entity<crate::ui::InputState>>,
    export_height_input: Option<gpui::Entity<crate::ui::InputState>>,
    filename_template: String,
    filename_template_input: Option<gpui::Entity<crate::ui::InputState>>,
    window_name_input: Option<gpui::Entity<crate::ui::InputState>>,
    folder_template_input: Option<gpui::Entity<crate::ui::InputState>>,
    /// What `{counter}` writes next, once the settings have read it.
    capture_number: Option<u64>,
    proxy_input: Option<gpui::Entity<crate::ui::InputState>>,
    link_format_input: Option<gpui::Entity<crate::ui::InputState>>,
    program_fields: workspace::ProgramFields,
    /// Belongs to the entry in the detail panel.
    /// Open while a tag is typed for this entry.
    tags_input: Option<(i64, gpui::Entity<crate::ui::InputState>, gpui::Subscription)>,
    tags_saving: bool,
    jpeg_quality_input: Option<gpui::Entity<crate::ui::InputState>>,
    last_region: Option<app_core::RememberedRegion>,
    /// Writes of the last region, one after the other.
    region_write: gpui::Task<()>,
    exact_region_inputs: Option<[gpui::Entity<crate::ui::InputState>; 4]>,
    exact_region_status: String,
    region_presets: Vec<app_core::RegionPreset>,
    region_preset_name: Option<gpui::Entity<crate::ui::InputState>>,
    upload_task_defaults: [String; 6],
    output_task_profiles: [Option<CaptureOutputProfile>; 6],
    strip_metadata_on_upload: bool,
    preferences: app_core::CapturePreferences,
    shortcuts: workspace::ShortcutFields,
    history_database: Option<PathBuf>,
    /// Exists only while the library is open.
    history_library: Option<Arc<app_core::HistoryLibrary>>,
    history_visible: bool,
    history_filter: app_core::HistoryFilter,
    history_query: String,
    flyouts: workspace::Flyouts,
    parts: Option<workspace::Parts>,
    /// Width of the pages and whether the window is low, for the capture tiles.
    tile_room: (f32, bool),
    updates: workspace::Updates,
    history_search_input: Option<gpui::Entity<crate::ui::InputState>>,
    history_search_subscription: Option<gpui::Subscription>,
    history_revision: u64,
    history_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    history_loading: bool,
    /// Reads the next page below the entries that are shown.
    history_append: Option<Arc<std::sync::atomic::AtomicBool>>,
    history_mutating: bool,
    history_action_status: String,
    history_refresh_pending: bool,
    history_has_more: bool,
    history_entries: Vec<app_core::HistoryEntry>,
    history_selected: Vec<i64>,
    /// Image shown in the detail panel; none means the latest capture.
    history_focus: Option<i64>,
    history_preview: Option<(i64, Arc<gpui::RenderImage>)>,
    history_preview_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    history_preview_status: String,
    history_thumbs: HashMap<i64, Arc<gpui::RenderImage>>,
    history_thumb_failed: HashSet<i64>,
    /// Known once the picture of a recording was read.
    history_lengths: HashMap<i64, std::time::Duration>,
    history_thumb_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    history_thumb_loading: Option<i64>,
    history_export_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    upload_destination: Option<app_core::UploadDestination>,
    upload_form_open: bool,
    storage_form: Option<workspace::StorageForm>,
    cloud: workspace::Cloud,
    /// The running or last upload is not the latest capture.
    upload_other: bool,
    card_uploads: upload_source::CardUploads,
    upload_form_inputs: Option<[gpui::Entity<crate::ui::InputState>; 3]>,
    upload_form_method: app_core::UploadMethod,
    upload_form_json: bool,
    upload_form_allow_http: bool,
    upload_credential_open: bool,
    upload_credential_inputs: Option<[gpui::Entity<crate::ui::InputState>; 3]>,
    upload_credential_auth: app_core::UploadAuthentication,
    upload_named_open: bool,
    upload_named_input: Option<gpui::Entity<crate::ui::InputState>>,
    upload_named: Vec<app_core::NamedUploadDestination>,
    upload_config_loading: bool,
    upload_profile_checked: bool,
    upload_cancel: Option<app_core::UploadCancellation>,
    upload_generation: u64,
    upload_cancel_requested: bool,
    upload_probe: bool,
    upload_status: String,
    upload_url: Option<String>,
    upload_thumbnail: Option<String>,
    upload_deletion: Option<String>,
    /// The entry that is being deleted at its destination.
    upload_deleting: Option<i64>,
    upload_history_visible: bool,
    upload_history_loading: bool,
    upload_history_revision: u64,
    upload_history_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    upload_history_entries: Vec<app_core::UploadHistoryEntry>,
    /// Small pictures for the shown page.
    upload_history_pictures: HashMap<i64, Arc<gpui::RenderImage>>,
    upload_history_more: bool,
    upload_history_status: String,
    history_status: String,
    list_status: String,
    capture_status: String,
    last_capture: Option<CapturedImage>,
    /// Releases an image that was only copied; see [`CaptureWorkspace::expire_last_capture`].
    last_capture_expiry: Option<gpui::Task<()>>,
    /// A window was open during the current wait, so the image gets another full one.
    last_capture_used: bool,
    failed_capture_saves: Vec<CapturedImage>,
    outputs: output_queue::Outputs,
    last_saved: Option<PathBuf>,
    last_render: Option<Arc<gpui::RenderImage>>,
    capturing: bool,
    capture_generation: u64,
    topology_generation: u64,
    capture_display_generation: Option<u64>,
    _display_subscription: gpui::Subscription,
    capture_delay: Option<gpui::Task<()>>,
    capture_delay_seconds: u8,
    capture_delay_input: Option<gpui::Entity<crate::ui::InputState>>,
    clipboard: Arc<Mutex<app_core::ImageClipboard>>,
    copying: bool,
    saving: bool,
    quitting: bool,
    save_status: String,
    clipboard_status: String,
    #[cfg(target_os = "windows")]
    hotkey: Option<app_core::CaptureHotkey>,
    hotkey_status: String,
    #[cfg(target_os = "windows")]
    tray: Option<app_core::SpikeTray>,
    tray_status: String,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_services: Option<app_core::UnixDesktopServices>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_native_allowed: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_shortcuts_initialized: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_shortcuts_busy: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_services_stopping: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_shortcut_preparing: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_quit_paused: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix_tray_observed: bool,
}

fn native_capture_context(cx: &App) -> app_core::NativeCaptureContext {
    #[cfg(target_os = "linux")]
    return app_core::NativeCaptureContext {
        wayland_session: cx.compositor_name() == "Wayland"
            || cx
                .graphical_environment()
                .is_some_and(|environment| environment.wayland_session),
    };
    #[cfg(not(target_os = "linux"))]
    {
        let _ = cx;
        app_core::NativeCaptureContext::default()
    }
}

#[cfg(target_os = "linux")]
fn focused_clipboard_backend(native_read: bool, client: &str) -> app_core::NativeClipboardBackend {
    if !native_read && client == "X11" {
        app_core::NativeClipboardBackend::FocusedX11
    } else {
        app_core::NativeClipboardBackend::Automatic
    }
}

/// Decoded pictures ready for drawing, by file.
type Renders = HashMap<PathBuf, Arc<gpui::RenderImage>>;

struct CaptureCompletion {
    result: Result<(Vec<CapturedImage>, Renders), app_core::CaptureError>,
    /// Windows listed together with the frozen pixels; without them they are listed afterwards.
    outlines: Option<Vec<WindowInfo>>,
    preview: bool,
    profile: CaptureOutputProfile,
    preset_region: Option<app_core::RememberedRegion>,
    repeating_region: bool,
}

#[cfg(target_os = "windows")]
type FrozenDesktop = (Vec<CapturedImage>, Vec<WindowInfo>);

/// The displays as they were when the shortcut was pressed, taken while the graphics still start.
/// Anything that makes them doubtful drops them, and the capture runs as usual afterwards.
#[cfg(target_os = "windows")]
struct EarlyFrames {
    topology: u64,
    cancel: app_core::NativeCaptureCancellation,
    frames: Option<gpui::Task<Result<FrozenDesktop, app_core::CaptureError>>>,
}

#[cfg(target_os = "windows")]
impl Drop for EarlyFrames {
    fn drop(&mut self) {
        // Frames that a capture took over follow its cancellation instead.
        if self.frames.is_some() {
            self.cancel.cancel();
        }
    }
}

/// What an opened selection is for.
#[derive(Default)]
struct SelectionSetup {
    tool: Option<tools::ScreenTool>,
    color_format: app_core::ColorFormat,
    profile: CaptureOutputProfile,
    /// Preselected display and area.
    area: Option<(String, app_core::PixelRegion)>,
}

/// Which window a capture shows; resolved on the save worker.
#[derive(Clone, Default)]
enum CaptureOrigin {
    #[default]
    Unknown,
    Window(String),
    Named {
        title: String,
        app: String,
    },
}

impl CaptureOrigin {
    /// Looks up the names of a window; a window that is gone stays unknown.
    fn resolve(self, backend: &XcapBackend) -> Self {
        let Self::Window(id) = self else {
            return self;
        };
        let windows = list_windows_when_free(backend, &Default::default()).unwrap_or_default();
        match windows.into_iter().find(|window| window.id == id) {
            Some(window) => Self::Named { title: window.title, app: window.app_name },
            None => Self::Unknown,
        }
    }

    /// Title and program; empty while they are not known.
    fn names(&self) -> (&str, &str) {
        match self {
            Self::Named { title, app } => (title, app),
            Self::Unknown | Self::Window(_) => ("", ""),
        }
    }

    /// Title and program are a help for searching, so a failure never affects the image.
    fn record(
        self,
        backend: &XcapBackend,
        library: &app_core::HistoryLibrary,
        path: &std::path::Path,
    ) {
        let Self::Named { title, app } = self.resolve(backend) else {
            return;
        };
        if let Err(error) = app_core::record_capture_window(library, path, &title, &app) {
            tracing::warn!(%error, "the window of this capture was not remembered");
        }
    }
}

/// Runs on a worker. A capture interrupts a listing and two listings exclude each other, which
/// happens when a new selection opens while the last screenshot is still being saved.
fn list_windows_when_free(
    backend: &XcapBackend,
    cancellation: &app_core::NativeCaptureCancellation,
) -> Result<Vec<app_core::WindowInfo>, app_core::CaptureError> {
    let mut tries = 0;
    loop {
        match backend.list_windows() {
            Err(app_core::CaptureError::NativeBusy | app_core::CaptureError::NativeCanceled)
                if tries < 10 && cancellation.check().is_ok() =>
            {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            listed => return listed,
        }
    }
}

struct CaptureSaveAttempt {
    capture: CapturedImage,
    result: Result<(), String>,
    history_warning: Option<String>,
}

impl CaptureWorkspace {
    fn attach_ui(&mut self, request: UiRequest, cx: &mut Context<Self>) {
        let show_quit_status = cfg!(any(target_os = "linux", target_os = "macos"))
            && matches!(request, UiRequest::Control);
        if self.switching_graphics || (self.quitting && !show_quit_status) {
            return;
        }
        self.switching_graphics = true;
        #[cfg(target_os = "windows")]
        let early = matches!(request, UiRequest::Overlay(OverlayMode::Fullscreen))
            && self.start_early_frames(cx);
        #[cfg(not(target_os = "windows"))]
        let early = false;
        if !early && !request.takes_no_picture() {
            // The capture process starts while the graphics do, not after them.
            cx.background_spawn(async { app_core::prepare_native_capture() })
                .detach();
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .update(|cx| {
                    cx.request_windowing(gpui::WindowingRequest::Windowed(
                        gpui::GraphicalEnvironment::detect(),
                    ))
                })
                .await;
            this.update(cx, |this, cx| {
                this.switching_graphics = false;
                match result {
                    Ok(()) => {
                        this.graphics = true;
                        this.backend = this
                            .backend
                            .clone()
                            .with_native_context(native_capture_context(cx));
                        #[cfg(all(test, target_os = "windows"))]
                        if let Some(probe) = cx.try_global::<RegionLatencyProbe>() {
                            probe.mark("graphics_ready");
                        }
                        if this.quitting && !show_quit_status {
                            #[cfg(target_os = "windows")]
                            {
                                this.early_frames = None;
                            }
                            this.finish_quit_if_idle(cx);
                            return;
                        }
                        match request {
                            UiRequest::Control => this.open_control(cx),
                            UiRequest::Overlay(mode) => this.open_overlays(mode, cx),
                            UiRequest::RepeatRegion => this.repeat_last_region(cx),
                            UiRequest::Capture(jobs, profile, focused) => {
                                this.start_capture_work(jobs, false, profile, focused, cx)
                            }
                            UiRequest::Message => this.open_message(cx),
                            #[cfg(target_os = "windows")]
                            UiRequest::Sound => this.start_sound_recording(cx),
                            UiRequest::Pins => {}
                        }
                        this.open_waiting_pins(cx);
                        this.open_waiting_texts(cx);
                        // Not taken by a capture: it was refused in the meantime.
                        #[cfg(target_os = "windows")]
                        {
                            this.early_frames = None;
                        }
                    }
                    Err(error) => {
                        #[cfg(target_os = "windows")]
                        {
                            this.early_frames = None;
                        }
                        this.screen_tool = None;
                        this.shortcut_task = None;
                        tracing::error!(%error, "could not attach graphical UI");
                        this.capture_status = format!("UI unavailable: {error}");
                        #[cfg(target_os = "windows")]
                        if this.tray.is_none() {
                            this.quitting = true;
                        }
                        this.finish_quit_if_idle(cx);
                    }
                }
                #[cfg(target_os = "windows")]
                this.run_waiting_event(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn show_control(&mut self, cx: &mut Context<Self>) {
        self.restore_upload_destination(cx);
        if self.quitting || self.capturing || self.preview_active || self.switching_graphics {
            return;
        }
        self.open_control(cx);
    }

    // Reopen must also expose provisional Quit status without admitting new capture work.
    fn open_control(&mut self, cx: &mut Context<Self>) {
        if self.switching_graphics {
            return;
        }
        if !self.graphics {
            self.attach_ui(UiRequest::Control, cx);
            return;
        }
        if self.control.is_some() {
            self.restore_control(cx);
            return;
        }
        let entity = cx.entity();
        let focus = self.focus_handle.clone();
        let owner = entity.downgrade();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1060.0), px(760.0)),
                cx,
            ))),
            window_min_size: Some(size(px(680.), px(480.))),
            ..app_window_options("Shotlet")
        };
        self.switching_graphics = true;
        let completion = owner.clone();
        cx.defer(move |cx| {
            let result = cx.open_kit_window(options, move |window, cx| {
                window.on_window_should_close(cx, move |_window, cx| {
                    let owner = owner.clone();
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    let handle = _window.window_handle();
                    cx.defer(move |cx| {
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        handle
                            .update(cx, |_, window, cx| {
                                owner
                                    .update(cx, |this, cx| this.close_unix_control(window, cx))
                                    .ok();
                            })
                            .ok();
                        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                        owner.update(cx, |this, cx| this.retire_ui(cx)).ok();
                    });
                    false
                });
                entity.update(cx, |this, cx| this.init_history_input(window, cx));
                window.focus(&focus, cx);
                #[cfg(all(test, target_os = "windows"))]
                if let Some(probe) = cx.try_global::<ControlLatencyProbe>() {
                    let started = probe.started;
                    let frames = probe.frames_ms.clone();
                    window.on_next_frame(move |window, _| {
                        frames
                            .lock()
                            .unwrap()
                            .push(started.elapsed().as_secs_f64() * 1000.0);
                        window.on_next_frame(move |_, _| {
                            frames
                                .lock()
                                .unwrap()
                                .push(started.elapsed().as_secs_f64() * 1000.0);
                        });
                    });
                }
                entity
            });
            completion
                .update(cx, |this, cx| {
                    this.switching_graphics = false;
                    match result {
                        Ok(handle) => {
                            this.control = Some(handle.into());
                            this.show_library_if_active(cx);
                            this.restore_control(cx);
                        }
                        Err(error) => {
                            tracing::error!(%error, "could not open control window");
                            this.retire_ui(cx);
                        }
                    }
                    #[cfg(target_os = "windows")]
                    this.run_waiting_event(cx);
                    this.finish_quit_if_idle(cx);
                })
                .ok();
        });
    }

    /// Without graphics there is no window of this program that would have to leave the screen
    /// first, so the pixels can be read before the graphics are ready.
    #[cfg(target_os = "windows")]
    fn start_early_frames(&mut self, cx: &mut Context<Self>) -> bool {
        self.early_frames = None;
        // A menu that was still open needs a moment to leave the screen.
        if app_core::close_pick_menu() || !self.from_shortcut {
            return false;
        }
        let jobs = Self::display_jobs(cx);
        if jobs.is_empty() {
            return false;
        }
        let cancel = app_core::NativeCaptureCancellation::default();
        let backend = self
            .with_pointer_choice(self.backend.clone())
            .with_cancellation(cancel.clone());
        #[cfg(test)]
        let probe = cx.try_global::<RegionLatencyProbe>().cloned();
        self.early_frames = Some(EarlyFrames {
            topology: self.topology_generation,
            cancel,
            frames: Some(cx.background_spawn(async move {
                let outlines = app_core::window_outlines();
                let shots = backend.capture_batch(jobs)?;
                #[cfg(test)]
                if let Some(probe) = &probe {
                    probe.mark("early_capture_complete");
                }
                Ok((shots, outlines))
            })),
        });
        true
    }

    /// Text, QR, color and size read the screen itself, so the pointer would only be in the way.
    fn with_pointer_choice(&self, backend: XcapBackend) -> XcapBackend {
        if !cfg!(target_os = "windows")
            || !self.screen_tool.is_none_or(tools::ScreenTool::takes_screenshot)
        {
            return backend;
        }
        let mut options = app_core::CaptureOptions::default();
        if self.preferences.capture_pointer {
            options.cursor = app_core::CaptureCursor::Include;
        }
        if self.preferences.window_content_only {
            options.window_frame = app_core::CaptureWindowFrame::Client;
        }
        if options == app_core::CaptureOptions::default() {
            return backend;
        }
        backend.with_options(options).expect("these options are always valid")
    }

    fn retire_ui(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.editor_closing {
            self.capture_status = "Finish or cancel editing before closing this window".into();
            cx.notify();
            return;
        }
        self.cancel_capture_delay(cx);
        #[cfg(target_os = "windows")]
        if self.resident && self.tray.is_none() {
            cx.defer(close_application);
            return;
        }
        if !self.resident
            || self.switching_graphics
            || (self.capturing && self.history_preview_cancel.is_none())
            || (cfg!(any(target_os = "linux", target_os = "macos"))
                && self.control.is_none()
                && self.overlays.is_empty())
        {
            return;
        }
        self.preview_active = false;
        self.save_typed_numbers(cx);
        self.exact_region_inputs = None;
        self.region_preset_name = None;
        self.jpeg_quality_input = None;
        self.drop_name_inputs();
        self.export_dimension_input = None;
        self.export_height_input = None;
        self.capture_delay_input = None;
        self.close_upload_forms();
        self.exact_region_status.clear();
        self.shortcuts = Default::default();
        self.hide_history(cx);
        self.hide_upload_history(cx);
        self.last_render = None;
        let mut windows: Vec<AnyWindowHandle> = self.overlays.drain(..).map(Into::into).collect();
        self.last_capture_used |= self.control.is_some();
        windows.extend(self.control.take());
        windows.extend(self.messages.drain());
        let owner = cx.entity().downgrade();
        self.switching_graphics = true;
        cx.defer(move |cx| {
            #[cfg(target_os = "windows")]
            let hidden: Result<Vec<_>, String> = windows
                .iter()
                .map(|handle| {
                    handle
                        .update(cx, |_, window, _| {
                            let native = native_window(window)?;
                            native
                                .request_visible(false)
                                .map_err(|error| error.to_string())?;
                            Ok(native)
                        })
                        .map_err(|error| error.to_string())
                        .and_then(|result| result)
                })
                .collect();
            cx.spawn(async move |cx| {
                #[cfg(target_os = "windows")]
                let settled = cx
                    .background_spawn(async move {
                        let hidden = hidden?;
                        for window in &hidden {
                            window
                                .wait_until_hidden()
                                .map_err(|error| error.to_string())?;
                        }
                        app_core::wait_for_desktop_compositor()
                            .map_err(|error| error.to_string())?;
                        app_core::wait_for_desktop_compositor()
                            .map_err(|error| error.to_string())?;
                        Ok::<_, String>(hidden)
                    })
                    .await;
                #[cfg(not(target_os = "windows"))]
                let settled = Ok::<(), String>(());
                if let Err(error) = settled {
                    owner
                        .update(cx, |this, cx| {
                            this.switching_graphics = false;
                            this.control = windows
                                .iter()
                                .find(|handle| {
                                    WindowHandle::<CaptureWorkspace>::from_handle(**handle, cx)
                                        .is_some()
                                })
                                .copied();
                            this.overlays = windows
                                .iter()
                                .filter_map(|handle| {
                                    WindowHandle::<Overlay>::from_handle(*handle, cx)
                                })
                                .collect();
                            this.capture_status = format!("Could not close UI: {error}");
                            this.restore_control(cx);
                            #[cfg(target_os = "windows")]
                            this.run_waiting_event(cx);
                        })
                        .ok();
                    return;
                }
                cx.update(|cx| {
                    for handle in windows {
                        handle
                            .update(cx, |_, window, _| window.remove_window())
                            .ok();
                    }
                });
                #[cfg(target_os = "windows")]
                if let Err(error) = cx
                    .background_spawn(async move {
                        for window in settled.unwrap() {
                            window
                                .wait_until_destroyed()
                                .map_err(|error| error.to_string())?;
                        }
                        Ok::<_, String>(())
                    })
                    .await
                {
                    tracing::error!(%error, "native window teardown did not finish");
                    owner
                        .update(cx, |this, cx| {
                            this.switching_graphics = false;
                            this.capture_status = format!("Could not detach UI: {error}");
                            this.run_waiting_event(cx);
                            this.finish_quit_if_idle(cx);
                        })
                        .ok();
                    return;
                }
                // Unix keeps native event/clipboard and Dock ownership; window Drop retires renderers.
                // Linux also retires its last-window shared GPU context.
                // Pinned images stay on the desktop, so the graphics stay with them.
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                let pinned = owner.update(cx, |this, _| this.pins.active() || this.text_windows.active()).unwrap_or(false);
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                let result = if pinned {
                    Ok(())
                } else {
                    cx.update(|cx| cx.request_windowing(gpui::WindowingRequest::Headless))
                        .await
                };
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                let result = Ok::<(), anyhow::Error>(());
                owner
                    .update(cx, |this, cx| {
                        this.switching_graphics = false;
                        if result.is_ok() {
                            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                            {
                                this.graphics = pinned;
                            }
                        } else {
                            tracing::warn!(?result, "could not detach graphics");
                        }
                        #[cfg(target_os = "windows")]
                        if this.waiting_event.is_some() {
                            this.hide_message(cx);
                            this.run_waiting_event(cx);
                        } else {
                            this.show_waiting_message(cx);
                        }
                        this.finish_quit_if_idle(cx);
                    })
                    .ok();
            })
            .detach();
        });
    }

    #[cfg(any(target_os = "linux", all(test, target_os = "windows")))]
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_controller(Some(window.window_handle()), cx)
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    fn new_controller(control: Option<AnyWindowHandle>, cx: &mut Context<Self>) -> Self {
        Self::with_native_services(control, true, cx)
    }

    #[cfg(any(test, screenshots_native_drop_acceptance))]
    fn isolated_ui(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_native_services(Some(window.window_handle()), false, cx)
    }

    fn with_native_services(
        control: Option<AnyWindowHandle>,
        native_services: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        // A test that saves settings must never reach the files of the person running it.
        #[cfg(test)]
        app_core::CaptureSettings::use_test_folder(ui_tests::settings_folder());
        let mac = cfg!(target_os = "macos");
        cx.bind_keys([
            KeyBinding::new(
                if mac { "cmd-n" } else { "ctrl-n" },
                NewScreenshot,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new(
                if mac { "cmd-o" } else { "ctrl-o" },
                OpenImage,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new(
                if mac { "cmd-shift-v" } else { "ctrl-shift-v" },
                PasteImage,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new(
                if mac { "cmd-1" } else { "ctrl-1" },
                ShowLibrary,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new(
                if mac { "cmd-2" } else { "ctrl-2" },
                ShowUploads,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new(
                if mac { "cmd-k" } else { "ctrl-k" },
                ShowCommands,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new("enter", EditImage, Some("LibraryGrid")),
            KeyBinding::new(
                if mac { "cmd-c" } else { "ctrl-c" },
                CopyImage,
                Some("LibraryGrid"),
            ),
            KeyBinding::new("delete", RemoveImage, Some("LibraryGrid")),
            KeyBinding::new("left", PreviousImage, Some("LibraryGrid")),
            KeyBinding::new("right", NextImage, Some("LibraryGrid")),
            KeyBinding::new("up", ImageAbove, Some("LibraryGrid")),
            KeyBinding::new("down", ImageBelow, Some("LibraryGrid")),
            KeyBinding::new(
                if mac { "cmd-3" } else { "ctrl-3" },
                ShowSources,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new(
                if mac { "cmd-," } else { "ctrl-," },
                ShowSettings,
                Some("CaptureWorkspace"),
            ),
        ]);
        let backend = XcapBackend::new(app_core::capture_output_dir())
            .with_native_context(native_capture_context(cx));
        let caps = backend.capabilities();
        tracing::info!(
            list_displays = caps.list_displays,
            list_windows = caps.list_windows,
            capture_display = caps.capture_display,
            capture_region = caps.capture_region,
            "xcap capabilities"
        );

        let owner = cx.entity().downgrade();
        let display_subscription = cx.observe_displays(move |event, cx| {
            if capture_lifecycle::invalidates_selection(event) {
                owner
                    .update(cx, |this, cx| this.invalidate_capture_topology(cx))
                    .ok();
            }
        });
        let mut shell = Self {
            resident: control.is_none(),
            graphics: control.is_some(),
            switching_graphics: false,
            #[cfg(target_os = "windows")]
            from_shortcut: false,
            #[cfg(target_os = "windows")]
            early_frames: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_show_pending: false,
            control,
            preview_active: false,
            edit_selection: false,
            preset_region: None,
            screen_tool: None,
            tool_busy: false,
            tray_state: Default::default(),
            screen_job: false,
            #[cfg(target_os = "windows")]
            recording: None,
            #[cfg(target_os = "windows")]
            h265: screen_jobs::H265::Unknown,
            #[cfg(target_os = "windows")]
            recording_devices: screen_jobs::Devices::Unknown,
            #[cfg(target_os = "windows")]
            series: None,
            #[cfg(target_os = "windows")]
            cutting: None,
            #[cfg(target_os = "windows")]
            watched: Default::default(),
            #[cfg(target_os = "windows")]
            requested_uploads: Default::default(),
            #[cfg(target_os = "windows")]
            explorer_menu: None,
            #[cfg(target_os = "windows")]
            explorer_menu_busy: false,
            #[cfg(target_os = "windows")]
            tray_click: None,
            #[cfg(target_os = "windows")]
            waiting_event: None,
            autostart: None,
            autostart_busy: false,
            settings_section: workspace::SettingsSection::General,
            settings_visit: 0,
            status: workspace::StatusLine::default(),
            grid_focus: cx.focus_handle().tab_stop(true),
            grid_columns: 1,
            library_grid: Default::default(),
            focus_guard: None,
            focus_handle: cx.focus_handle(),
            overlays: Vec::new(),
            editor: None,
            editor_closing: false,
            messages: Default::default(),
            pins: Default::default(),
            text_windows: Default::default(),
            shortcut_task: None,
            #[cfg(target_os = "windows")]
            fullscreen_watch: None,
            #[cfg(target_os = "windows")]
            fullscreen_program: false,
            #[cfg(target_os = "windows")]
            paused_for_fullscreen: false,
            backend,
            #[cfg(test)]
            test_capture_capabilities: None,
            #[cfg(test)]
            test_library_load_cancel: None,
            #[cfg(test)]
            test_selection_topology_after_prepare: false,
            native_capture_cancel: None,
            native_sources_cancel: None,
            pick_targets_cancel: None,
            selection_windows: Vec::new(),
            capture_origin: CaptureOrigin::Unknown,
            xcap_displays: Vec::new(),
            xcap_windows: Vec::new(),
            refreshing: false,
            page: ControlPage::History,
            diagnostics: false,
            settings_loading: !cfg!(test),
            settings_saving: false,
            output_directory: if cfg!(test) {
                Some(app_core::capture_output_dir())
            } else {
                None
            },
            pending_open_image: None,
            settings_status: String::new(),
            hotkey_bindings: app_core::CaptureHotkeys::default(),
            output_profile: CaptureOutputProfile::default(),
            jpeg_quality: app_core::DEFAULT_JPEG_QUALITY,
            export_format: app_core::ImageExportFormat::default(),
            format_catalog: format_catalog::FormatCatalog::default(),
            capture_format: None,
            text_languages: None,
            export_size: app_core::ExportSize::Original,
            export_dimension_input: None,
            export_height_input: None,
            filename_template: String::new(),
            filename_template_input: None,
            window_name_input: None,
            folder_template_input: None,
            capture_number: None,
            proxy_input: None,
            link_format_input: None,
            program_fields: Default::default(),
            tags_input: None,
            tags_saving: false,
            jpeg_quality_input: None,
            last_region: None,
            region_write: gpui::Task::ready(()),
            exact_region_inputs: None,
            exact_region_status: String::new(),
            region_presets: Vec::new(),
            region_preset_name: None,
            upload_task_defaults: std::array::from_fn(|_| String::new()),
            output_task_profiles: [None; 6],
            strip_metadata_on_upload: false,
            preferences: app_core::CapturePreferences::default(),
            shortcuts: Default::default(),
            history_database: if cfg!(test) {
                None
            } else {
                app_core::history_database_path().ok()
            },
            history_library: None,
            history_visible: false,
            history_filter: app_core::HistoryFilter::All,
            history_query: String::new(),
            flyouts: Default::default(),
            parts: None,
            tile_room: Default::default(),
            updates: workspace::Updates::new(
                native_services
                    && !app_core::from_store()
                    && !cfg!(any(test, screenshots_native_drop_acceptance)),
            ),
            history_search_input: None,
            history_search_subscription: None,
            history_revision: 0,
            history_cancel: None,
            history_loading: false,
            history_append: None,
            history_mutating: false,
            history_action_status: String::new(),
            history_refresh_pending: false,
            history_has_more: false,
            history_entries: Vec::new(),
            history_selected: Vec::new(),
            history_focus: None,
            history_preview: None,
            history_preview_cancel: None,
            history_preview_status: String::new(),
            history_thumbs: HashMap::new(),
            history_thumb_failed: HashSet::new(),
            history_lengths: HashMap::new(),
            history_thumb_cancel: None,
            history_thumb_loading: None,
            history_export_cancel: None,
            upload_destination: None,
            upload_form_open: false,
            storage_form: None,
            cloud: Default::default(),
            upload_other: false,
            card_uploads: Default::default(),
            upload_form_inputs: None,
            upload_form_method: app_core::UploadMethod::Post,
            upload_form_json: false,
            upload_form_allow_http: false,
            upload_credential_open: false,
            upload_credential_inputs: None,
            upload_credential_auth: app_core::UploadAuthentication::Bearer,
            upload_named_open: false,
            upload_named_input: None,
            upload_named: Vec::new(),
            upload_config_loading: false,
            upload_profile_checked: cfg!(test),
            upload_cancel: None,
            upload_generation: 0,
            upload_cancel_requested: false,
            upload_probe: false,
            upload_status: "Uploads disabled · Load a destination to enable manual uploads".into(),
            upload_url: None,
            upload_thumbnail: None,
            upload_deletion: None,
            upload_deleting: None,
            upload_history_visible: false,
            upload_history_loading: false,
            upload_history_revision: 0,
            upload_history_cancel: None,
            upload_history_entries: Vec::new(),
            upload_history_pictures: HashMap::new(),
            upload_history_more: false,
            upload_history_status: String::new(),
            history_status: String::new(),
            list_status: String::new(),
            capture_status: "Ready".into(),
            last_capture: None,
            last_capture_expiry: None,
            last_capture_used: false,
            failed_capture_saves: Vec::new(),
            outputs: Default::default(),
            last_saved: None,
            last_render: None,
            capturing: false,
            capture_generation: 0,
            topology_generation: 0,
            capture_display_generation: None,
            _display_subscription: display_subscription,
            capture_delay: None,
            capture_delay_seconds: 3,
            capture_delay_input: None,
            clipboard: Arc::new(Mutex::new(app_core::ImageClipboard::default())),
            copying: false,
            saving: false,
            quitting: false,
            save_status: String::new(),
            clipboard_status: "No capture yet".into(),
            #[cfg(target_os = "windows")]
            hotkey: None,
            hotkey_status: "No global shortcuts active".into(),
            #[cfg(target_os = "windows")]
            tray: None,
            tray_status: "Tray unavailable; Close quits".into(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_services: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_native_allowed: native_services,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_shortcuts_initialized: false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_shortcuts_busy: false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_services_stopping: false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_shortcut_preparing: false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_quit_paused: false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            unix_tray_observed: false,
        };
        if native_services {
            cx.observe_self(|this, _| this.update_tray()).detach();
            shell.refresh_xcap_lists(cx);
        }
        if shell.control.is_some() && !cfg!(screenshots_native_drop_acceptance) {
            shell.restore_upload_destination(cx);
        }
        #[cfg(not(any(test, screenshots_native_drop_acceptance)))]
        cx.spawn(async move |this, cx| {
            let settings = cx
                .background_spawn(async {
                    app_core::CaptureSettings::load()
                        .map(|settings| (settings, app_core::load_last_region()))
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_loading = false;
                let settings = settings.map(|(settings, region)| {
                    if this.last_region.is_none() {
                        this.set_last_region(region);
                    }
                    settings
                });
                match settings {
                    Ok(settings) => {
                        #[cfg(target_os = "windows")]
                        if let Some(hotkey) = this.hotkey.as_mut() {
                            let result = hotkey.register_all(&settings.hotkeys, &settings.preferences.shortcuts);
                            this.hotkey_status = hotkey.status().to_string();
                            tracing::info!(status = %this.hotkey_status, "configured global shortcuts ready");
                            if let Err(error) = result {
                                this.settings_status = format!("Saved shortcuts could not be applied: {error:#}. Active: {}", this.hotkey_status);
                            }
                        }
                        this.hotkey_bindings = settings.hotkeys;
                        this.output_profile = settings.output_profile;
                        this.jpeg_quality = settings.jpeg_quality;
                        this.capture_delay_seconds = settings.capture_delay_seconds;
                        this.capture_delay_input = None;
                        this.export_format = settings.export_format;
                        this.filename_template = settings.filename_template;
                        this.region_presets = settings.region_presets;
                        this.upload_task_defaults = settings.upload_task_defaults;
                        this.output_task_profiles = settings.output_task_profiles;
                        this.strip_metadata_on_upload = settings.strip_metadata_on_upload;
                        this.use_preferences(settings.preferences, cx);
                        theme::apply(settings.theme, &this.preferences.themes, cx);
                        this.backend = XcapBackend::new(&settings.output_directory)
                            .with_native_context(native_capture_context(cx));
                        this.output_directory = Some(settings.output_directory);
                        #[cfg(target_os = "windows")]
                        this.update_folder_watch(cx);
                        // Started into the tray, nothing else loads the destination before its use.
                        if this.preferences.uploads_by_itself() {
                            this.restore_upload_destination(cx);
                        }
                        this.try_open_pending_image(cx);
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        this.initialize_unix_shortcuts(cx);
                    }
                    Err(error) => {
                        this.settings_status = format!(
                            "Could not load settings: {error:#}. Please choose a folder."
                        );
                        this.show_control(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        #[cfg(target_os = "windows")]
        if native_services {
            match app_core::SpikeTray::new() {
                Ok(tray) => {
                    shell.tray = Some(tray);
                    shell.tray_status =
                        "Tray icon active"
                            .into();
                    tracing::info!("tray icon created");
                }
                Err(error) => {
                    tracing::warn!(%error, "tray creation failed");
                    shell.tray_status = format!("Tray unavailable: {error}");
                }
            }
            {
                let registration = if cfg!(test) {
                    app_core::CaptureHotkey::register()
                } else {
                    app_core::CaptureHotkey::unregistered()
                };
                match registration {
                    Ok(hotkey) => {
                        shell.hotkey_status = hotkey.status().to_string();
                        tracing::info!(status = %shell.hotkey_status, "global hotkey manager ready");
                        shell.hotkey = Some(hotkey);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "global capture hotkey registration failed");
                        shell.hotkey_status = format!("Global hotkeys unavailable: {error}");
                    }
                }
            }
            {
                let mut events = app_core::desktop_events();

                cx.spawn(async move |this, cx| {
                    while let Some(event) = events.recv().await {
                        if this.update(cx, |this, cx| this.desktop_event(event, cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
        }
        shell
    }

    fn choose_output_directory(&mut self, cx: &mut Context<Self>) {
        let capture_delay_seconds = self.capture_delay_seconds;
        if self.capture_delay.is_some() {
            return;
        }
        if self.capturing
            || self.copying
            || self.saving
            || self.quitting
            || self.settings_loading
            || self.settings_saving
        {
            return;
        }
        self.settings_saving = true;
        let theme = theme::selected(cx);
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Choose screenshot folder")),
        });
        cx.spawn(async move |this, cx| {
            let chosen = match dialog.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) => None,
                result => {
                    this.update(cx, |this, cx| {
                        this.settings_saving = false;
                        this.settings_status = format!("Folder selection failed: {result:?}");
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let result = if let Some(path) = chosen {
                cx.background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(path)
                        .map_err(|error| format!("{error:#}"))?
                        .with_theme(theme)
                        .with_hotkeys(hotkeys)
                        .map_err(|error| format!("{error:#}"))?
                        .with_output_profile(profile)
                        .with_region_presets(presets)
                        .and_then(|settings| settings.with_jpeg_quality(jpeg_quality))
                        .map(|settings| settings.with_export_format(export_format))
                        .and_then(|settings| settings.with_filename_template(filename_template))
                        .and_then(|settings| settings.with_capture_delay(capture_delay_seconds))
                        .and_then(|settings| {
                            settings.with_upload_task_defaults(upload_task_defaults)
                        })
                        .map(|settings| settings.with_output_task_profiles(output_task_profiles))
                        .map(|settings| {
                            settings.with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences)
                        })
                        .map_err(|error| format!("{error:#}"))?;
                    settings.save().map_err(|error| format!("{error:#}"))?;
                    Ok::<_, String>(settings.output_directory)
                })
                .await
                .map(Some)
            } else {
                Ok(None)
            };
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok(Some(path)) => {
                        this.backend =
                            XcapBackend::new(&path).with_native_context(native_capture_context(cx));
                        this.output_directory = Some(path);
                        #[cfg(target_os = "windows")]
                        this.update_folder_watch(cx);
                        this.settings_status = "Save folder updated".into();
                    }
                    Ok(None) => {}
                    Err(error) => {
                        this.settings_status = format!("Save folder unchanged: {error:#}")
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn export_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_loading
            || self.settings_saving
            || self.quitting
            || self.output_directory.is_none()
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        self.settings_saving = true;
        self.settings_status = "Choose a settings backup file…".into();
        let dialog = cx.prompt_for_new_path(&directory, Some("shotlet-settings.json"));
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let capture_delay_seconds = self.capture_delay_seconds;
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        let format_catalog = self.format_catalog.clone();
        cx.spawn(async move |this, cx| {
            let chosen = match dialog.await {
                Ok(Ok(path)) => path,
                error => {
                    this.update(cx, |this, cx| {
                        this.settings_saving = false;
                        if !this.quitting {
                            this.settings_status =
                                format!("Settings unchanged · Export dialog failed: {error:?}");
                        }
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let Some(mut path) = chosen else {
                this.update(cx, |this, cx| {
                    this.settings_saving = false;
                    if !this.quitting {
                        this.settings_status = "Settings unchanged · Export canceled".into();
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                })
                .ok();
                return;
            };
            if path
                .extension()
                .is_none_or(|extension| extension.is_empty())
            {
                path.set_extension("json");
            }
            let result = cx
                .background_spawn(async move {
                    app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?.with_output_task_profiles(output_task_profiles).with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences)
                        .export_with_formats(&path, format_catalog.load()?)?;
                    Ok::<_, anyhow::Error>(path)
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                if !this.quitting {
                    this.settings_status = match result {
                        Ok(path) => format!(
                            "Settings exported · upload destinations, history, images and secrets were not written · {}",
                            path.display()
                        ),
                        Err(error) => format!("Settings unchanged: {error:#}"),
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn import_settings(&mut self, cx: &mut Context<Self>) {
        if self.capturing
            || self.copying
            || self.saving
            || self.quitting
            || self.settings_loading
            || self.settings_saving
            || {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                {
                    self.unix_shortcuts_busy
                }
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                {
                    false
                }
            }
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
            || self.preview_active
            || self.output_directory.is_none()
        {
            return;
        }
        let Some(fallback) = self.output_directory.clone() else {
            return;
        };
        self.settings_saving = true;
        self.settings_status = "Choose a settings backup (JSON, no secrets)…".into();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import settings backup (JSON, no secrets)")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            let path = this
                .update(cx, |this, cx| {
                    if this.quitting {
                        this.settings_saving = false;
                        this.finish_quit_if_idle(cx);
                        return None;
                    }
                    match selected {
                        Ok(Ok(Some(mut paths))) if paths.len() == 1 => Some(paths.remove(0)),
                        other => {
                            this.settings_saving = false;
                            this.settings_status = match other {
                                Ok(Ok(None)) => "Settings unchanged · Import canceled".into(),
                                error => format!(
                                    "Settings unchanged · Import failed: {error:?}"
                                ),
                            };
                            this.finish_quit_if_idle(cx);
                            cx.notify();
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            let Some(path) = path else {
                return;
            };
            let parsed = cx
                .background_spawn(async move {
                    app_core::CaptureSettings::import_with_formats(&path, fallback)
                })
                .await;
            let applied = this.update(cx, |this, cx| {
                if this.quitting {
                    this.settings_saving = false;
                    this.finish_quit_if_idle(cx);
                    return None;
                }
                let (settings, folder_kept, formats) = match parsed {
                    Ok(value) => value,
                    Err(error) => {
                        this.settings_saving = false;
                        if !this.quitting {
                            this.settings_status = format!("Settings unchanged: {error:#}");
                        }
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                        return None;
                    }
                };
                #[cfg(target_os = "windows")]
                let prepared = if this.hotkey.is_some()
                    && (settings.hotkeys != this.hotkey_bindings
                        || settings.preferences.shortcuts != this.preferences.shortcuts)
                {
                    match this.hotkey.as_mut().unwrap().prepare_all(&settings.hotkeys, &settings.preferences.shortcuts) {
                        Ok(()) => true,
                        Err(error) => {
                            this.hotkey_status = this.hotkey.as_ref().unwrap().status().to_string();
                            this.settings_saving = false;
                            this.settings_status = format!("Settings unchanged: {error:#}");
                            this.finish_quit_if_idle(cx);
                            cx.notify();
                            return None;
                        }
                    }
                } else {
                    false
                };
                #[cfg(not(target_os = "windows"))]
                let prepared = false;
                Some((settings, folder_kept, prepared, formats, this.format_catalog.clone()))
            });
            let Ok(Some((settings, folder_kept, prepared, formats, format_catalog))) = applied else {
                return;
            };
            #[cfg(not(target_os = "windows"))]
            let _ = prepared;
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let unix_prepared = {
                let operation = this.update(cx, |this, _| {
                    if settings.hotkeys != this.hotkey_bindings {
                        let operation = this.unix_services.as_mut().map(|s| s.prepare(&settings.hotkeys));
                        this.unix_shortcut_preparing = operation.is_some();
                        operation
                    } else { None }
                }).ok().flatten();
                if let Some(operation) = operation {
                    let report = operation.await;
                    let prepared = report.outcome.is_ok();
                    let admitted = this.update(cx, |this, cx| this.admit_unix_shortcut_preparation(report, cx)).unwrap_or(false);
                    if !admitted {
                        if prepared {
                            let rollback = this.update(cx, |this, _| this.unix_services.as_mut().map(|s| s.finish(false))).ok().flatten();
                            rollback_unix_shortcuts(this.clone(), cx, rollback).await;
                        }
                        return;
                    }
                    true
                } else { false }
            };
            let persisted = settings.clone();
            let result = cx
                .background_spawn(async move {
                    app_core::CaptureSettings::ensure_output_directory(&persisted.output_directory)?;
                    let previous_formats = formats.as_ref().and_then(|_| format_catalog.observe().ok());
                    format_catalog.persist_main(&persisted)?;
                    let format_warning = formats.and_then(|desired| format_catalog.restore(&desired, previous_formats.as_ref()));
                    Ok::<_, anyhow::Error>(format_warning)
                })
                .await;
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let unix_cleanup = if unix_prepared {
                let operation = this.update(cx, |this, _| this.unix_services.as_mut().map(|s| s.finish(result.is_ok()))).ok().flatten();
                match operation { Some(operation) => Some(operation.await), None => None }
            } else { None };
            this.update(cx, |this, cx| {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if let Some(report) = &unix_cleanup { this.hotkey_status = report.status.clone(); }
                #[cfg(target_os = "windows")]
                let cleanup = if prepared {
                    this.hotkey.as_mut().map(|hotkey| hotkey.finish(result.is_ok()))
                } else {
                    None
                };
                this.settings_saving = false;
                if !this.quitting {
                    this.settings_status = match result {
                        Ok(format_warning) => {
                            this.backend = XcapBackend::new(&settings.output_directory)
                                .with_native_context(native_capture_context(cx));
                            this.output_directory = Some(settings.output_directory.clone());
                            this.hotkey_bindings = settings.hotkeys;
                            this.output_profile = settings.output_profile;
                            this.jpeg_quality = settings.jpeg_quality;
                            this.export_format = settings.export_format;
                            this.filename_template = settings.filename_template;
                            this.capture_delay_seconds = settings.capture_delay_seconds;
                            this.region_presets = settings.region_presets;
                            this.upload_task_defaults = settings.upload_task_defaults;
                            this.output_task_profiles = settings.output_task_profiles;
                            this.strip_metadata_on_upload = settings.strip_metadata_on_upload;
                            this.use_preferences(settings.preferences, cx);
                            #[cfg(target_os = "windows")]
                            this.update_folder_watch(cx);
                            this.jpeg_quality_input = None;
                            this.drop_name_inputs();
                            this.proxy_input = None;
                            this.link_format_input = None;
                            this.capture_delay_input = None;
                            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
                            {
                                #[cfg(target_os = "windows")]
                                if let Some(hotkey) = this.hotkey.as_ref() {
                                    this.hotkey_status = hotkey.status().to_string();
                                }
                            }
                            theme::apply(settings.theme, &this.preferences.themes, cx);
                            let folder = if folder_kept {
                                "save folder kept because the backup folder is missing"
                            } else {
                                "save folder applied"
                            };
                            #[cfg(target_os = "windows")]
                            let status = match cleanup {
                                Some(Err(error)) => format!(
                                    "Settings imported · {folder} · shortcut cleanup failed: {error:#}. Active bindings are listed below; restart to retry cleanup."
                                ),
                                _ => format!(
                                    "Settings imported · {folder} · upload destinations, history, images and secrets were not in this file"
                                ),
                            };
                            #[cfg(not(target_os = "windows"))]
                            let status = format!(
                                "Settings imported · {folder} · upload destinations, history, images and secrets were not in this file"
                            );
                            let mut status = status;
                            if let Some(error) = format_warning { status.push_str(&format!(" · Main settings applied · {error}")); }
                            status
                        }
                        Err(error) => {
                            #[cfg(target_os = "windows")]
                            if let Some(hotkey) = this.hotkey.as_ref() {
                                this.hotkey_status = hotkey.status().to_string();
                            }
                            format!("Settings unchanged: {error:#}")
                        }
                    };
                }
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if let Some(report) = unix_cleanup
                    && let Err(error) = report.outcome { this.settings_status.push_str(&format!(" · Shortcut cleanup failed: {error}; active status is listed below, restart to retry cleanup")); }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose_theme(&mut self, selected: app_core::UiTheme, cx: &mut Context<Self>) {
        if theme::selected(cx) != selected {
            self.save_appearance(selected, self.preferences.themes.clone(), cx);
        }
    }

    /// Shows and saves an appearance together with the themes of the user; both go back if saving
    /// fails. Returns whether it was possible to start.
    fn save_appearance(
        &mut self,
        selected: app_core::UiTheme,
        themes: Vec<app_core::CustomTheme>,
        cx: &mut Context<Self>,
    ) -> bool {
        let capture_delay_seconds = self.capture_delay_seconds;
        if self.settings_loading || self.settings_saving || self.quitting {
            return false;
        }
        let Some(directory) = self.output_directory.clone() else {
            return false;
        };
        let previous = theme::selected(cx);
        let previous_themes = std::mem::replace(&mut self.preferences.themes, themes);
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        theme::apply(selected, &self.preferences.themes, cx);
        self.settings_saving = true;
        self.settings_status = "Saving appearance…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    // The default capture folder may not exist before the first screenshot.
                    app_core::CaptureSettings::ensure_output_directory(&directory)?;
                    app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(selected)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences)
                        .save()
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok(()) => this.settings_status = "Appearance saved".into(),
                    Err(error) => {
                        this.preferences.themes = previous_themes;
                        theme::apply(previous, &this.preferences.themes, cx);
                        this.settings_status = format!("Appearance unchanged: {error:#}");
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
        true
    }

    fn choose_output_profile(&mut self, selected: CaptureOutputProfile, cx: &mut Context<Self>) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        if self.settings_loading
            || self.settings_saving
            || self.quitting
            || self.capturing
            || self.copying
            || self.saving
            || self.preview_active
            || self.editor.is_some()
            || self.editor_closing
            || self.switching_graphics
            || self.capture_delay.is_some()
            || self.output_profile == selected
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        self.settings_saving = true;
        self.settings_status = "Saving capture output…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    app_core::CaptureSettings::ensure_output_directory(&directory)?;
                    app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(selected)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences)
                        .save()
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok(()) => {
                        this.output_profile = selected;
                        this.settings_status = "Capture output saved".into();
                    }
                    Err(error) => {
                        this.settings_status = format!("Capture output unchanged: {error:#}")
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn save_jpeg_quality(&mut self, cx: &mut Context<Self>) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        if self.page != ControlPage::Settings || self.image_input_busy() {
            return;
        }
        let Some(input) = &self.jpeg_quality_input else {
            return;
        };
        let quality = input
            .read(cx)
            .value()
            .parse::<u8>()
            .ok()
            .filter(|quality| (1..=100).contains(quality));
        let Some(quality) = quality else {
            self.settings_status =
                "JPEG quality unchanged: enter a whole number from 1 to 100.".into();
            cx.notify();
            return;
        };
        if quality == self.jpeg_quality {
            self.settings_status = format!("JPEG quality already active: {quality}");
            cx.notify();
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        self.settings_saving = true;
        self.settings_status = "Saving JPEG quality…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok(()) => {
                        this.jpeg_quality = quality;
                        this.settings_status = format!("JPEG quality saved: {quality}");
                        // Automatic JPEG saves keep their quality in the format catalog.
                        if this.capture_format == Some(app_core::ImageExportFormat::Jpeg) {
                            this.choose_capture_format(app_core::ImageExportFormat::Jpeg, cx);
                        }
                    }
                    Err(error) => {
                        this.settings_status = format!("JPEG quality unchanged: {error:#}")
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose_export_format(
        &mut self,
        format: app_core::ImageExportFormat,
        cx: &mut Context<Self>,
    ) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let filename_template = self.filename_template.clone();
        if self.page != ControlPage::Settings
            || self.image_input_busy()
            || self.export_format == format
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let quality = self.jpeg_quality;
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        self.settings_saving = true;
        self.settings_status = "Saving default export format…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(quality)?
                        .with_export_format(format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok(()) => {
                        this.export_format = format;
                        this.settings_status =
                            format!("Default export format saved: {}", format.label());
                    }
                    Err(error) => {
                        this.settings_status = format!("Default export format unchanged: {error:#}")
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn save_filename_template(&mut self, cx: &mut Context<Self>) {
        let capture_delay_seconds = self.capture_delay_seconds;
        if self.page != ControlPage::Settings || self.image_input_busy() {
            return;
        }
        let Some(typed) = self.typed_naming(cx) else {
            return;
        };
        let checked = app_core::validate_capture_name_template(&typed.name).and_then(|()| {
            let mut preferences = self.preferences.clone();
            preferences.window_name_template = typed.window_name.clone();
            preferences.folder_template = typed.folder.clone();
            preferences.validated()
        });
        let preferences = match checked {
            Ok(preferences) => preferences,
            Err(error) => {
                self.settings_status = format!("File names unchanged: {error:#}");
                cx.notify();
                return;
            }
        };
        let template = typed.name;
        if template == self.filename_template && preferences == self.preferences {
            self.settings_status = "These file names are already in use.".into();
            cx.notify();
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let quality = self.jpeg_quality;
        let format = self.export_format;
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        self.settings_saving = true;
        self.settings_status = "Saving the file names…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(quality)?
                        .with_export_format(format)
                        .with_filename_template(template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()?;
                    Ok::<_, anyhow::Error>((settings.filename_template, settings.preferences))
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok((template, preferences)) => {
                        this.filename_template = template;
                        this.preferences = preferences;
                        this.settings_status = "File names saved.".into();
                    }
                    Err(error) => {
                        this.settings_status = format!("File names unchanged: {error:#}")
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn drop_name_inputs(&mut self) {
        self.filename_template_input = None;
        self.window_name_input = None;
        self.folder_template_input = None;
        self.program_fields = Default::default();
    }

    /// The patterns as they stand in the fields, saved or not.
    fn typed_naming(&self, cx: &App) -> Option<app_core::CaptureNaming> {
        let text = |input: &Option<gpui::Entity<crate::ui::InputState>>| {
            Some(input.as_ref()?.read(cx).value().trim().to_owned())
        };
        Some(app_core::CaptureNaming {
            name: text(&self.filename_template_input)?,
            window_name: text(&self.window_name_input)?,
            folder: text(&self.folder_template_input)?,
        })
    }

    fn load_capture_number(&mut self, cx: &mut Context<Self>) {
        let Some(database) = self.history_database.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let number =
                cx.background_spawn(async move { app_core::capture_number(&database) }).await;
            this.update(cx, |this, cx| {
                let number = number.ok();
                if this.capture_number != number {
                    this.capture_number = number;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn restart_capture_number(&mut self, cx: &mut Context<Self>) {
        let Some(database) = self.history_database.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { app_core::restart_capture_number(&database) })
                .await;
            this.update(cx, |this, cx| {
                this.settings_status = match result {
                    Ok(()) => {
                        this.capture_number = Some(1);
                        "The counter starts at 1 again.".into()
                    }
                    Err(error) => format!("Counter unchanged: {error:#}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A new window loads the images it is about to show; a hidden app loads nothing.
    fn show_library_if_active(&mut self, cx: &mut Context<Self>) {
        if self.page == ControlPage::History {
            self.show_page(ControlPage::History, cx);
        }
    }

    /// Reads what only this settings page needs.
    fn settings_page_shown(
        &mut self,
        section: workspace::SettingsSection,
        cx: &mut Context<Self>,
    ) {
        self.settings_section = section;
        match section {
            workspace::SettingsSection::Capture => self.load_text_languages(cx),
            workspace::SettingsSection::Files => {
                self.load_capture_format(cx);
                self.load_capture_number(cx);
            }
            workspace::SettingsSection::Uploads => self.load_cloud_account(cx),
            _ => {}
        }
    }

    fn show_settings(&mut self, section: workspace::SettingsSection, cx: &mut Context<Self>) {
        self.settings_page_shown(section, cx);
        self.settings_visit = self.settings_visit.wrapping_add(1);
        self.show_page(ControlPage::Settings, cx);
        cx.notify();
    }

    fn show_page(&mut self, page: ControlPage, cx: &mut Context<Self>) {
        if self.page == page
            && (page != ControlPage::History || self.history_visible || self.control.is_none())
        {
            return;
        }
        self.save_typed_numbers(cx);
        self.hide_history(cx);
        self.hide_upload_history(cx);
        self.flyouts = Default::default();
        self.page = page;
        self.close_upload_forms();
        self.capture_delay_input = None;
        self.export_dimension_input = None;
        self.export_height_input = None;
        self.jpeg_quality_input = None;
        self.drop_name_inputs();
        self.exact_region_inputs = None;
        self.region_preset_name = None;
        self.exact_region_status.clear();
        self.shortcuts = Default::default();
        if page == ControlPage::Uploads && self.control.is_some() {
            self.upload_history_visible = true;
            self.refresh_upload_history(None, cx);
        }
        if page == ControlPage::Settings {
            self.query_autostart("status", cx);
            #[cfg(target_os = "windows")]
            self.query_explorer_menu("status", cx);
        }
        if page == ControlPage::History && self.control.is_some() {
            self.history_visible = true;
            self.refresh_history(None, cx);
            if let Some(control) = self.control {
                let owner = cx.entity().downgrade();
                cx.defer(move |cx| {
                    control
                        .update(cx, |_, window, cx| {
                            owner
                                .update(cx, |this, cx| this.init_history_input(window, cx))
                                .ok();
                        })
                        .ok();
                });
            }
        }
        cx.notify();
    }
    #[cfg(target_os = "windows")]
    fn save_hotkeys(&mut self, bindings: app_core::CaptureHotkeys, cx: &mut Context<Self>) {
        self.save_shortcuts(bindings, self.preferences.shortcuts.clone(), cx);
    }

    #[cfg(target_os = "windows")]
    fn save_shortcuts(
        &mut self,
        bindings: app_core::CaptureHotkeys,
        extra: Vec<app_core::CustomShortcut>,
        cx: &mut Context<Self>,
    ) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let mut preferences = self.preferences.clone();
        preferences.shortcuts = extra;
        if self.page != ControlPage::Settings
            || self.settings_loading
            || self.settings_saving
            || self.quitting
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let bindings = match bindings.validated() {
            Ok(bindings) => bindings,
            Err(error) => {
                self.settings_status = format!("Shortcuts unchanged: {error:#}");
                cx.notify();
                return;
            }
        };
        let Some(hotkey) = self.hotkey.as_mut() else {
            return;
        };
        if let Err(error) = hotkey.prepare_all(&bindings, &preferences.shortcuts) {
            self.hotkey_status = hotkey.status().to_string();
            self.settings_status = format!("Shortcuts unchanged: {error:#}");
            cx.notify();
            return;
        }
        let appearance = theme::selected(cx);
        let profile = self.output_profile;
        self.settings_saving = true;
        self.settings_status = "Saving shortcuts…".into();
        let saved_bindings = bindings.clone();
        let saved_preferences = preferences.clone();
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move {
                app_core::CaptureSettings::ensure_output_directory(&directory)?;
                app_core::CaptureSettings::for_directory(directory)?
                    .with_theme(appearance).with_hotkeys(saved_bindings)?.with_output_profile(profile).with_region_presets(presets)?.with_jpeg_quality(jpeg_quality)?.with_export_format(export_format).with_filename_template(filename_template)?.with_capture_delay(capture_delay_seconds)?.with_upload_task_defaults(upload_task_defaults)?.with_output_task_profiles(output_task_profiles).with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(saved_preferences).save()
            }).await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                if result.is_ok() {
                    this.hotkey_bindings = bindings;
                    this.preferences = preferences;
                }
                let cleanup = this.hotkey.as_mut().unwrap().finish(result.is_ok());
                this.hotkey_status = this.hotkey.as_ref().unwrap().status().to_string();
                this.settings_status = match (result, cleanup) {
                    (Ok(()), Ok(())) => "Shortcuts saved and active".into(),
                    (Err(error), Ok(())) => format!("Shortcuts unchanged; settings were not saved: {error:#}"),
                    (save, Err(error)) => format!("Shortcut cleanup failed: {error:#}. Settings saved: {}. Active bindings are listed below; restart to retry cleanup.", save.is_ok()),
                };
                this.finish_quit_if_idle(cx);
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn init_history_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::{InputEvent, InputState};
        if !self.history_visible || self.history_search_input.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Search by name, date, window, program or tag…"))
                .clean_on_escape()
                .validate(|value, _| workspace::valid_search(value))
        });
        self.history_search_subscription =
            Some(
                cx.subscribe_in(&input, window, |this, field, event, _, cx| {
                    if matches!(event, InputEvent::Change)
                        && this
                            .history_search_input
                            .as_ref()
                            .is_some_and(|current| current.entity_id() == field.entity_id())
                    {
                        this.set_history_query(field.read(cx).value().to_string(), cx);
                    }
                }),
            );
        self.history_search_input = Some(input);
        cx.notify();
    }
    /// The connection of the open library; a running job keeps it until it ends.
    fn history_library(&mut self) -> Option<Arc<app_core::HistoryLibrary>> {
        let database = self.history_database.as_ref()?;
        if let Some(library) = &self.history_library
            && library.database() == database
        {
            return Some(library.clone());
        }
        let library = Arc::new(app_core::HistoryLibrary::new(database.clone()));
        self.history_library = Some(library.clone());
        Some(library)
    }
    fn hide_history(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.history_library.take() {
            // Closing writes to the disk.
            cx.background_spawn(async move { drop(library) }).detach();
        }
        self.clear_history_preview(cx);
        self.clear_history_thumbs(cx);
        self.history_visible = false;
        self.history_query.clear();
        self.history_search_input = None;
        self.history_search_subscription = None;
        self.history_revision = self.history_revision.wrapping_add(1);
        if let Some(cancel) = &self.history_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.history_refresh_pending = false;
        self.cancel_history_append();
        self.library_grid = Default::default();
        self.history_entries.clear();
        self.history_selected.clear();
        self.history_focus = None;
        self.history_has_more = false;
        self.history_status.clear();
        self.history_action_status.clear();
    }
    fn set_history_filter(&mut self, filter: app_core::HistoryFilter, cx: &mut Context<Self>) {
        if self.history_filter == filter || self.history_mutating {
            return;
        }
        self.history_filter = filter;
        self.restart_history(cx);
    }
    fn run_history_command(
        &mut self,
        id: i64,
        revision: u64,
        command: HistoryCommand,
        cx: &mut Context<Self>,
    ) {
        if !self.history_visible || self.history_revision != revision || self.history_mutating {
            return;
        }
        let Some(entry) = self.history_entries.iter().find(|entry| entry.id == id) else {
            return;
        };
        let path = entry.path.clone();
        // Keys and double clicks keep a useful meaning for a video or GIF.
        let command = match command {
            HistoryCommand::Edit if entry.is_recording() => HistoryCommand::Open,
            #[cfg(target_os = "windows")]
            HistoryCommand::CopyImage if entry.is_recording() => HistoryCommand::CopyFile,
            HistoryCommand::CopyImage
            | HistoryCommand::Style
            | HistoryCommand::Change(_)
            | HistoryCommand::ReadText
            | HistoryCommand::ReadQr
            | HistoryCommand::Pin
            | HistoryCommand::Export
            | HistoryCommand::Relink
                if entry.is_recording() =>
            {
                return;
            }
            command => command,
        };
        match command {
            HistoryCommand::Edit => self.open_history_editor(path, cx),
            HistoryCommand::Style => {
                self.open_style_dialog(workspace::StyleSource::File(path), cx)
            }
            HistoryCommand::Change(kind) => self.change_history_image(id, kind, cx),
            HistoryCommand::CopyImage => self.copy_history_capture(path, cx),
            HistoryCommand::ReadText => {
                self.run_image_tool(tools::ScreenTool::Text, path, cx)
            }
            HistoryCommand::ReadQr => self.run_image_tool(tools::ScreenTool::Qr, path, cx),
            HistoryCommand::Pin => self.pin_file(path, cx),
            HistoryCommand::Hash => self.copy_file_hash(path, cx),
            HistoryCommand::Export => {
                if !self.history_loading {
                    self.history_selected = vec![id];
                    self.export_selected_history(revision, cx);
                }
            }
            HistoryCommand::Open => cx.open_with_system(&path),
            HistoryCommand::Reveal => cx.reveal_path(&path),
            HistoryCommand::CopyPath => {
                if !self.history_loading {
                    self.copy_file_reference(path, Some(revision), FileClipboardKind::Path, cx);
                }
            }
            #[cfg(target_os = "windows")]
            HistoryCommand::CopyFile => {
                if !self.history_loading {
                    self.copy_file_reference(path, Some(revision), FileClipboardKind::File, cx);
                }
            }
            HistoryCommand::Upload => self.upload_history_image(id, revision, cx),
            HistoryCommand::Relink => self.relink_history_image(id, revision, cx),
            HistoryCommand::Remove => self.remove_history_capture(id, cx),
            #[cfg(target_os = "windows")]
            HistoryCommand::Recycle => self.ask_to_recycle(vec![id], cx),
            #[cfg(target_os = "windows")]
            HistoryCommand::Trim => self.open_cut_dialog(id, cx),
        }
    }
    fn set_history_query(&mut self, query: String, cx: &mut Context<Self>) {
        if !self.history_visible || self.history_query == query || query.len() > 512 {
            return;
        }
        self.history_query = query;
        self.restart_history(cx);
    }
    fn restart_history(&mut self, cx: &mut Context<Self>) {
        self.clear_history_preview(cx);
        self.clear_history_thumbs(cx);
        self.history_revision = self.history_revision.wrapping_add(1);
        if let Some(cancel) = &self.history_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.cancel_history_append();
        self.history_entries.clear();
        self.history_selected.clear();
        self.history_has_more = false;
        self.refresh_history(None, cx);
        cx.notify();
    }
    fn refresh_history(&mut self, before: Option<i64>, cx: &mut Context<Self>) {
        if self.quitting || !self.history_visible {
            return;
        }
        self.history_status = "Loading history…".into();
        if self.history_loading || self.history_mutating {
            self.history_refresh_pending = true;
            return;
        }
        let Some(library) = self.history_library() else {
            self.history_status = "History storage is unavailable".into();
            cx.notify();
            return;
        };
        self.cancel_history_append();
        self.history_selected.clear();
        self.history_revision = self.history_revision.wrapping_add(1);
        self.clear_history_preview(cx);
        self.clear_history_thumbs(cx);
        self.history_loading = true;
        self.history_refresh_pending = false;
        let filter = self.history_filter;
        let query = self.history_query.clone();
        let revision = self.history_revision;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.history_cancel = Some(cancel.clone());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    library.search(before, filter, &query, cancel)
                })
                .await;
            this.update(cx, |this, cx| {
                this.history_loading = false;
                this.history_cancel = None;
                if this.quitting {
                    return;
                }
                if this.history_visible && this.history_revision == revision {
                    match result {
                        Ok(mut entries) => {
                            this.history_has_more = entries.len() > 20;
                            entries.truncate(20);
                            this.history_entries = entries;
                            this.history_status = if !this.history_query.trim().is_empty() {
                                if this.history_entries.is_empty() {
                                    "No matching history entries"
                                } else {
                                    ""
                                }
                                .into()
                            } else if this.history_entries.is_empty() {
                                match filter {
                                    app_core::HistoryFilter::All => "No saved captures yet",
                                    app_core::HistoryFilter::Captures => {
                                        "No app captures in history"
                                    }
                                    app_core::HistoryFilter::Imports => {
                                        "No imported images in history"
                                    }
                                    app_core::HistoryFilter::Recordings => {
                                        "No recordings in history"
                                    }
                                }
                                .into()
                            } else {
                                String::new()
                            };
                            this.request_history_thumbs(cx);
                        }
                        Err(error) => {
                            this.history_status = format!("History could not be loaded: {error:#}")
                        }
                    }
                }
                if std::mem::take(&mut this.history_refresh_pending) {
                    this.refresh_history(None, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn cancel_history_append(&mut self) {
        if let Some(cancel) = self.history_append.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Adds the next page below; what is on screen stays where it is.
    fn load_more_history(&mut self, cx: &mut Context<Self>) {
        if self.quitting
            || !self.history_visible
            || !self.history_has_more
            || self.history_loading
            || self.history_mutating
            || self.history_append.is_some()
            || self.history_entries.len() >= workspace::MAX_HISTORY_ENTRIES
        {
            return;
        }
        let (Some(before), Some(library)) =
            (self.history_entries.last().map(|entry| entry.id), self.history_library())
        else {
            return;
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.history_append = Some(cancel.clone());
        let (filter, query) = (self.history_filter, self.history_query.clone());
        cx.spawn(async move |this, cx| {
            let flag = cancel.clone();
            let result = cx
                .background_spawn(async move { library.search(Some(before), filter, &query, flag) })
                .await;
            this.update(cx, |this, cx| {
                // Another page, search or refresh took over.
                if !this.history_append.as_ref().is_some_and(|active| Arc::ptr_eq(active, &cancel)) {
                    return;
                }
                this.history_append = None;
                match result {
                    Ok(mut entries) => {
                        this.history_has_more = entries.len() > 20;
                        entries.truncate(20);
                        this.history_entries.extend(entries);
                    }
                    Err(error) => {
                        // Not again on its own: that would repeat with every frame.
                        this.history_has_more = false;
                        this.history_status = format!("History could not be loaded: {error:#}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_xcap_lists(&mut self, cx: &mut Context<Self>) {
        if self.refreshing || self.quitting {
            return;
        }
        // Injected test sources stay; pictures must never list the windows of this computer.
        #[cfg(test)]
        if self.test_capture_capabilities.is_some() {
            return;
        }
        self.refreshing = true;
        let cancellation = app_core::NativeCaptureCancellation::default();
        self.native_sources_cancel = Some(cancellation.clone());
        self.list_status = "Loading displays and windows…".into();
        cx.notify();
        let backend = self.backend.clone().with_cancellation(cancellation.clone());
        cx.spawn(async move |this, cx| {
            let inventory = cx
                .background_spawn(async move { backend.list_sources_with_cancel(&|| Ok(())) })
                .await;
            let (displays, windows) = match inventory {
                Ok(inventory) => (inventory.displays, inventory.windows),
                Err(error) => {
                    let message = error.to_string();
                    (
                        Err(app_core::CaptureError::Backend(message.clone())),
                        Err(app_core::CaptureError::Backend(message)),
                    )
                }
            };
            this.update(cx, |this, cx| {
                this.refreshing = false;
                this.native_sources_cancel = None;
                if this.quitting {
                    this.finish_quit_if_idle(cx);
                    return;
                }
                if cancellation.check().is_err() {
                    this.list_status = "Source refresh canceled".into();
                    cx.notify();
                    return;
                }
                let mut errors = Vec::new();
                match displays {
                    Ok(displays) => this.xcap_displays = displays,
                    Err(error) => {
                        tracing::warn!(%error, "display enumeration failed");
                        errors.push(format!("Displays: {error}"));
                        this.xcap_displays.clear();
                    }
                }
                match windows {
                    Ok(windows) => this.xcap_windows = windows,
                    Err(error) => {
                        tracing::warn!(%error, "window enumeration failed");
                        errors.push(format!("Windows: {error}"));
                        this.xcap_windows.clear();
                    }
                }
                this.list_status = if errors.is_empty() {
                    format!(
                        "{} display(s), {} window(s) loaded",
                        this.xcap_displays.len(),
                        this.xcap_windows.len()
                    )
                } else {
                    errors.join("; ")
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn live_overlay_count(&self, cx: &App) -> usize {
        self.overlays
            .iter()
            .filter(|handle| handle.read(cx).is_ok_and(|overlay| overlay.active))
            .count()
    }

    fn close_overlays(&mut self, cx: &mut Context<Self>) {
        cx.cancel_image_clipboard_read();
        cx.cancel_pending_native_drop();
        if let Some(cancellation) = &self.native_capture_cancel {
            cancellation.cancel();
        }
        self.edit_selection = false;
        self.cancel_pick_targets();
        self.cancel_capture_delay(cx);
        let retire = self.resident
            && self.preview_active
            && self.control.is_none()
            && !self.screen_job;
        tracing::info!(count = self.overlays.len(), "closing overlays");
        for handle in &self.overlays {
            match handle.update(cx, |_overlay, window, _cx| {
                #[cfg(target_os = "windows")]
                if let Some(native) = &_overlay.native {
                    if let Err(error) = native.request_visible(false) {
                        tracing::error!(%error, "could not hide overlay");
                        return;
                    }
                    _overlay.active = false;
                    _overlay.drag_start = None;
                    _overlay.pointer = None;
                    _overlay.targets = Vec::new();
                    _overlay.release(window, _cx);
                    _cx.notify();
                    return;
                }
                window.remove_window();
            }) {
                Ok(()) => {}
                Err(error) => tracing::warn!(?error, "overlay handle already gone"),
            }
        }
        self.overlays.retain(|handle| handle.read(cx).is_ok());
        if self.preview_active && self.live_overlay_count(cx) == 0 {
            self.preview_active = false;
            self.restore_control(cx);
        }
        if retire {
            self.retire_ui(cx);
        }
        cx.notify();
    }

    fn cancel_pick_targets(&mut self) {
        self.selection_windows = Vec::new();
        if let Some(cancellation) = self.pick_targets_cancel.take() {
            cancellation.cancel();
        }
    }

    /// The topmost window in the middle of the area; call while the selection is still open.
    fn note_selection(&mut self, source: &CapturedImage, region: app_core::PixelRegion) {
        let middle = [
            region.x as f32 + region.width as f32 / 2.,
            region.y as f32 + region.height as f32 / 2.,
        ];
        let own = std::process::id();
        let found = self.selection_windows.iter().find(|window| {
            selection::window_targets(std::slice::from_ref(window), source, Some(own))
                .iter()
                .any(|area| selection::contains(*area, middle))
        });
        if let Some(window) = found {
            self.capture_origin = if window.app_name.is_empty() {
                // The program's name is read on the save worker.
                CaptureOrigin::Window(window.id.clone())
            } else {
                CaptureOrigin::Named {
                    title: window.title.clone(),
                    app: window.app_name.clone(),
                }
            };
        }
    }

    /// How the next files are called.
    fn naming(&self) -> app_core::CaptureNaming {
        app_core::CaptureNaming {
            name: self.filename_template.clone(),
            window_name: self.preferences.window_name_template.clone(),
            folder: self.preferences.folder_template.clone(),
        }
    }

    /// Where listing windows is slow it runs after the frozen frame, so it never delays the
    /// selection.
    fn load_pick_targets(&mut self, cx: &mut Context<Self>) {
        self.cancel_pick_targets();
        if !self.capture_capabilities().list_windows {
            return;
        }
        let cancellation = app_core::NativeCaptureCancellation::default();
        self.pick_targets_cancel = Some(cancellation.clone());
        let backend = self.backend.clone().with_cancellation(cancellation.clone());
        let waiting = cancellation.clone();
        cx.spawn(async move |this, cx| {
            let windows = cx
                .background_spawn(async move { list_windows_when_free(&backend, &waiting) })
                .await;
            this.update(cx, |this, cx| {
                if cancellation.check().is_err() {
                    return;
                }
                this.pick_targets_cancel = None;
                let windows = match windows {
                    Ok(windows) => windows,
                    Err(error) => {
                        tracing::warn!(%error, "window outlines unavailable for this selection");
                        return;
                    }
                };
                this.set_pick_targets(windows, Some(std::process::id()), cx);
            })
            .ok();
        })
        .detach();
    }

    fn set_pick_targets(
        &mut self,
        windows: Vec<WindowInfo>,
        own_process: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        for handle in &self.overlays {
            handle
                .update(cx, |overlay, _, cx| {
                    if let Some(editor) = &overlay.editor {
                        editor.update(cx, |editor, cx| {
                            editor.set_pick_targets(&windows, own_process, cx)
                        });
                    } else if let Some(source) = &overlay.snapshot {
                        overlay.targets = selection::window_targets(&windows, source, own_process);
                        cx.notify();
                    }
                })
                .ok();
        }
        self.selection_windows = windows;
    }

    fn cancel_overlays(&mut self, cx: &mut Context<Self>) {
        self.close_overlays(cx);
        // Setup also closes old overlays; only explicit cancellation ends the preview workflow.
        self.show_unseen_failure(cx);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.finish_quit_if_idle(cx);
    }

    fn open_overlays(&mut self, mode: OverlayMode, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.editor_closing {
            return;
        }
        if self.capture_delay.is_some() {
            return;
        }
        if self.settings_loading || self.settings_saving || self.output_directory.is_none() {
            return;
        }
        if self.capturing
            || self.quitting
            || self.switching_graphics
            || self.capture_waits_for_output(cx)
        {
            return;
        }
        if !self.graphics {
            self.attach_ui(UiRequest::Overlay(mode), cx);
            return;
        }
        if matches!(mode, OverlayMode::Fullscreen) {
            let task = if self.edit_selection { 2 } else { 1 };
            self.apply_upload_task_default(task, cx);
            let jobs = Self::display_jobs(cx);
            self.start_capture_with_preview(jobs, true, Some(task), cx);
            return;
        }
        self.show_overlays(mode, &[], &HashMap::new(), SelectionSetup::default(), cx);
    }

    fn display_jobs(cx: &App) -> Vec<CaptureJob> {
        cx.displays()
            .iter()
            .map(|display| CaptureJob::Display(u64::from(display.id()).to_string()))
            .collect()
    }

    /// Whether the frozen pixels still belong to the display they are shown on.
    fn selection_current(
        &mut self,
        generation: (u64, u64),
        display: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.preview_active
            || (self.capture_generation, self.topology_generation) != generation
        {
            return false;
        }
        self.overlays.clone().into_iter().any(|handle| {
            handle
                .update(cx, |overlay, window, cx| {
                    u64::from(overlay.display_id).to_string() == display
                        && overlay.active
                        && overlay.check_geometry(window, cx)
                })
                .unwrap_or(false)
        })
    }

    fn cancel_selection(&mut self, generation: (u64, u64), cx: &mut Context<Self>) {
        if (self.capture_generation, self.topology_generation) == generation {
            self.cancel_overlays(cx);
        }
    }

    /// The tools follow the pointer to `window` unless another display is being edited.
    fn lead_overlay(&mut self, window: gpui::WindowId, clicked: bool, cx: &mut Context<Self>) {
        if !self.preview_active {
            return;
        }
        let editors: Vec<_> = self
            .overlays
            .iter()
            .filter_map(|handle| {
                let overlay = handle.read(cx).ok().filter(|overlay| overlay.active)?;
                Some((*handle, overlay.editor.clone()?))
            })
            .collect();
        let Some((target, next)) = editors
            .iter()
            .find(|(handle, _)| AnyWindowHandle::from(*handle).window_id() == window)
        else {
            return;
        };
        let leading = editors.iter().find(|(_, editor)| editor.read(cx).leads());
        if leading.is_some_and(|(_, editor)| editor == next) {
            return;
        }
        if let Some((handle, editor)) = leading
            && editor.read(cx).engaged()
        {
            next.update(cx, |next, cx| next.set_elsewhere(true, cx));
            if clicked {
                // Keys keep reaching the display that is being edited.
                handle
                    .update(cx, |_, window, _| window.activate_window())
                    .ok();
            }
            return;
        }
        let tools = leading.and_then(|(handle, editor)| {
            handle
                .update(cx, |_, window, cx| {
                    editor.update(cx, |editor, cx| editor.hand_over(window, cx))
                })
                .ok()
        });
        target
            .update(cx, |_, window, cx| {
                next.update(cx, |next, cx| match tools {
                    Some(tools) => next.take_over(tools, window, cx),
                    None => next.set_lead(true, window, cx),
                });
                window.focus(&next.read(cx).focus_handle(), cx);
                window.activate_window();
            })
            .ok();
    }

    /// Shortcuts and the tray icon also work while windows are being opened or closed: the
    /// latest one runs right after that.
    #[cfg(target_os = "windows")]
    fn desktop_event(&mut self, event: app_core::DesktopEvent, cx: &mut Context<Self>) {
        // These need no window and must not replace another event that waits.
        match event {
            app_core::DesktopEvent::Uploads => return self.take_upload_requests(cx),
            app_core::DesktopEvent::Fullscreen(on) => return self.fullscreen_changed(on, cx),
            _ => {}
        }
        if self.switching_graphics && !matches!(event, app_core::DesktopEvent::Menu(_)) {
            self.waiting_event = Some(event);
            return;
        }
        // Whatever comes next replaces a click that is still waiting.
        self.tray_click = None;
        match event {
            app_core::DesktopEvent::Reopen | app_core::DesktopEvent::TrayDoubleClick => {
                self.show_control(cx)
            }
            app_core::DesktopEvent::TrayClick => self.tray_clicked(cx),
            app_core::DesktopEvent::Uploads | app_core::DesktopEvent::Fullscreen(_) => {}
            app_core::DesktopEvent::Hotkey(event) => {
                self.from_shortcut = true;
                match self
                    .hotkey
                    .as_ref()
                    .and_then(|hotkey| hotkey.command(event))
                    .filter(|command| !self.record_active_shortcut(*command, cx))
                {
                    Some(app_core::CaptureCommand::Primary) => self.capture_primary(cx),
                    Some(app_core::CaptureCommand::Region) => {
                        #[cfg(all(test, target_os = "windows"))]
                        if let Some(probe) = cx.try_global::<RegionLatencyProbe>() {
                            probe.mark("region_command_received");
                        }
                        self.open_overlays(OverlayMode::Fullscreen, cx)
                    }
                    Some(app_core::CaptureCommand::EditRegion) => self.select_region_to_edit(cx),
                    Some(app_core::CaptureCommand::ActiveWindow) => self.capture_active_window(cx),
                    Some(app_core::CaptureCommand::RepeatRegion) => self.repeat_last_region(cx),
                    Some(app_core::CaptureCommand::ActiveDisplay) => {
                        self.capture_active_display(cx)
                    }
                    Some(app_core::CaptureCommand::Custom(index)) => {
                        self.run_extra_shortcut(index.into(), cx)
                    }
                    None => {}
                }
                self.from_shortcut = false;
            }
            app_core::DesktopEvent::Menu(event) => {
                match self.tray.as_ref().and_then(|tray| tray.command(event)) {
                    Some(app_core::TrayCommand::Capture) => self.capture_primary(cx),
                    Some(app_core::TrayCommand::Region) => {
                        self.open_overlays(OverlayMode::Fullscreen, cx)
                    }
                    Some(app_core::TrayCommand::EditRegion) => self.select_region_to_edit(cx),
                    Some(app_core::TrayCommand::ActiveWindow) => {
                        self.start_delayed_capture(DelayedCapture::ActiveWindow, cx)
                    }
                    Some(app_core::TrayCommand::ActiveDisplay) => {
                        self.start_delayed_capture(DelayedCapture::ActiveDisplay, cx)
                    }
                    Some(app_core::TrayCommand::RepeatRegion) => self.repeat_last_region(cx),
                    Some(app_core::TrayCommand::ScreenText) => {
                        self.start_screen_tool(tools::ScreenTool::Text, cx)
                    }
                    Some(app_core::TrayCommand::ScreenColor) => {
                        self.start_screen_tool(tools::ScreenTool::Color, cx)
                    }
                    Some(app_core::TrayCommand::Scroll) => {
                        self.start_screen_tool(tools::ScreenTool::Scroll, cx)
                    }
                    Some(app_core::TrayCommand::RecordVideo) => {
                        self.start_screen_tool(tools::ScreenTool::Video, cx)
                    }
                    Some(app_core::TrayCommand::RecordGif) => {
                        self.start_screen_tool(tools::ScreenTool::Gif, cx)
                    }
                    Some(app_core::TrayCommand::RecordSound) => self.start_sound_recording(cx),
                    Some(app_core::TrayCommand::OpenFolder) => {
                        if let Some(folder) = &self.output_directory {
                            cx.open_with_system(folder);
                        }
                    }
                    Some(app_core::TrayCommand::Show) => self.show_control(cx),
                    Some(app_core::TrayCommand::Quit) => cx.defer(close_application),
                    Some(command) => self.run_tray_command(command, cx),
                    None => {}
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn run_waiting_event(&mut self, cx: &mut Context<Self>) {
        if !self.switching_graphics
            && let Some(event) = self.waiting_event.take()
            && !self.quitting
        {
            self.desktop_event(event, cx);
        }
    }

    /// One click takes a screenshot, a double-click opens the window. Windows reports the first
    /// click of both alike, so the screenshot waits until no second one can follow.
    #[cfg(target_os = "windows")]
    fn tray_clicked(&mut self, cx: &mut Context<Self>) {
        self.tray_click = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(app_core::double_click_time()).await;
            this.update(cx, |this, cx| {
                this.from_shortcut = true;
                this.select_region_to_edit(cx);
                this.from_shortcut = false;
            })
            .ok();
        }));
    }

    fn select_region_to_edit(&mut self, cx: &mut Context<Self>) {
        if self.capturing
            || self.quitting
            || self.switching_graphics
            || self.preview_active
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
            || self.settings_loading
            || self.settings_saving
            || self.output_directory.is_none()
            || self.capture_waits_for_output(cx)
        {
            return;
        }
        self.edit_selection = true;
        self.open_overlays(OverlayMode::Fullscreen, cx);
    }

    fn start_delayed_region(&mut self, cx: &mut Context<Self>) {
        self.start_delayed_capture(DelayedCapture::Region, cx);
    }

    /// Saves numbers in the settings that differ from the ones in use.
    fn save_typed_numbers(&mut self, cx: &mut Context<Self>) {
        let changed = |input: &Option<gpui::Entity<crate::ui::InputState>>, current: u8| {
            input
                .as_ref()
                .is_some_and(|input| input.read(cx).value() != current.to_string().as_str())
        };
        let delay = changed(&self.capture_delay_input, self.capture_delay_seconds);
        let quality = changed(&self.jpeg_quality_input, self.jpeg_quality);
        if delay {
            self.apply_capture_delay(cx);
        }
        if quality {
            self.save_jpeg_quality(cx);
        }
    }

    fn apply_capture_delay(&mut self, cx: &mut Context<Self>) {
        if self.page != ControlPage::Settings || self.image_input_busy() {
            return;
        }
        let seconds = self
            .capture_delay_input
            .as_ref()
            .and_then(|input| input.read(cx).value().parse::<u8>().ok());
        let Some(seconds) = seconds.filter(|seconds| (1..=60).contains(seconds)) else {
            self.settings_status = "Delay unchanged: enter whole seconds from 1 to 60.".into();
            cx.notify();
            return;
        };
        self.set_capture_delay(seconds, cx);
    }

    fn set_capture_delay(&mut self, seconds: u8, cx: &mut Context<Self>) {
        if self.image_input_busy() || seconds == self.capture_delay_seconds {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let quality = self.jpeg_quality;
        let format = self.export_format;
        let template = self.filename_template.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        self.settings_saving = true;
        self.settings_status = "Saving capture delay…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(quality)?
                        .with_export_format(format)
                        .with_filename_template(template)?
                        .with_capture_delay(seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                this.settings_status = match result {
                    Ok(()) => {
                        this.capture_delay_seconds = seconds;
                        format!("Capture delay saved: {seconds} s.")
                    }
                    Err(error) => format!("Capture delay unchanged: {error:#}"),
                };
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn start_delayed_capture(&mut self, target: DelayedCapture, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.editor_closing {
            return;
        }
        if self.capture_delay.is_some()
            || self.capturing
            || self.quitting
            || self.switching_graphics
            || self.preview_active
            || self.settings_loading
            || self.settings_saving
            || self.output_directory.is_none()
            || self.capture_waits_for_output(cx)
        {
            return;
        }
        cx.cancel_pending_native_drop();
        let label = match target {
            DelayedCapture::Region => "Region",
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
            DelayedCapture::ActiveWindow => "Active window",
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
            DelayedCapture::ActiveDisplay => "Active display",
        };
        let instruction = match target {
            DelayedCapture::Region => "Press Escape to cancel.",
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
            DelayedCapture::ActiveWindow | DelayedCapture::ActiveDisplay => {
                "Focus the target window. Escape in this app cancels."
            }
        };
        let seconds = self.capture_delay_seconds;
        self.capture_status = format!("{label} capture in {seconds} s… {instruction}");
        self.capture_delay = Some(cx.spawn(async move |this, cx| {
            for remaining in (0..seconds).rev() {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if this.quitting {
                            this.capture_delay.take();
                            return;
                        }
                        if remaining == 0 {
                            this.capture_delay.take();
                            match target {
                                DelayedCapture::Region => {
                                    this.open_overlays(OverlayMode::Fullscreen, cx)
                                }
                                #[cfg(any(
                                    target_os = "windows",
                                    target_os = "linux",
                                    target_os = "macos"
                                ))]
                                DelayedCapture::ActiveWindow => this.capture_active_window(cx),
                                #[cfg(any(
                                    target_os = "windows",
                                    target_os = "linux",
                                    target_os = "macos"
                                ))]
                                DelayedCapture::ActiveDisplay => this.capture_active_display(cx),
                            }
                        } else {
                            this.capture_status = format!(
                                "{label} capture in {remaining} {}… {instruction}",
                                if remaining == 1 { "second" } else { "seconds" }
                            );
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn cancel_capture_delay(&mut self, cx: &mut Context<Self>) {
        if self.capture_delay.take().is_some() {
            self.capture_status = "Delayed capture canceled".into();
            self.upload_next_capture(cx);
            cx.notify();
        }
    }

    fn restore_control(&self, cx: &mut Context<Self>) {
        if self.screen_job {
            return;
        }
        let Some(control) = self.control else {
            return;
        };
        let focus = self.focus_handle.clone();
        cx.defer(move |cx| {
            let result = control
                .update(cx, |_, window, cx| {
                    window.focus(&focus, cx);
                    show_control_window(window)
                })
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            if let Err(error) = result {
                tracing::warn!(%error, "could not restore control window");
            }
        });
    }

    fn show_overlays(
        &mut self,
        mode: OverlayMode,
        shots: &[CapturedImage],
        renders: &Renders,
        setup: SelectionSetup,
        cx: &mut Context<Self>,
    ) {
        self.close_overlays(cx);
        if self.live_overlay_count(cx) > 0 {
            self.capture_status = "Could not hide the previous overlay".into();
            cx.notify();
            return;
        }

        let screens: Vec<(DisplayId, Bounds<Pixels>)> = cx
            .displays()
            .iter()
            .map(|display| (display.id(), display.bounds()))
            .collect();

        // Cached Windows shells cannot be moved/resized by changing their snapshot metadata.
        #[cfg(target_os = "windows")]
        {
            for handle in self.overlays.clone() {
                let stale = handle.read(cx).is_ok_and(|overlay| {
                    !screens
                        .iter()
                        .any(|(id, bounds)| *id == overlay.display_id && *bounds == overlay.bounds)
                });
                if stale {
                    handle
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            }
            self.overlays.retain(|handle| handle.read(cx).is_ok());
        }
        let selection_generation = (self.capture_generation, self.topology_generation);
        let upload_available = self.upload_destination.is_some();
        for (display_id, display_bounds) in screens {
            let snapshot = shots
                .iter()
                .find(|shot| shot.display_id == u64::from(display_id).to_string())
                .cloned();
            if matches!(mode, OverlayMode::Fullscreen) && snapshot.is_none() {
                self.capture_status =
                    format!("No captured image for display {}", u64::from(display_id));
                tracing::error!(
                    display_id = u64::from(display_id),
                    "missing overlay snapshot"
                );
                continue;
            }
            let content = snapshot.and_then(|shot| {
                let render = renders.get(&shot.png_path).cloned()?;
                Some((shot, render))
            });
            #[cfg(target_os = "windows")]
            if let Some(handle) = self
                .overlays
                .iter()
                .find(|handle| {
                    handle.read(cx).is_ok_and(|overlay| {
                        overlay.display_id == display_id
                            && overlay.mode == mode
                            && overlay.native.is_some()
                    })
                })
                .copied()
            {
                let result = handle.update(cx, |overlay, window, cx| {
                    overlay.bounds = display_bounds;
                    overlay.selection_generation = selection_generation;
                    overlay.geometry = capture_lifecycle::SelectionFence::new(
                        display_id,
                        display_bounds,
                        window,
                    );
                    overlay.drag_start = None;
                    overlay.pointer = overlay_pointer(window);
                    overlay.targets = Vec::new();
                    overlay.active = true;
                    if let Some((shot, render)) = content {
                        overlay.present(shot, render, &setup, upload_available, window, cx);
                    }
                    if let Some(native) = &overlay.native
                        && let Err(error) = native.request_visible(true)
                    {
                        overlay.active = false;
                        tracing::error!(%error, "could not show overlay");
                    }
                    window.focus(&overlay.focus_handle(cx), cx);
                    if matches!(mode, OverlayMode::Fullscreen) {
                        window.activate_window();
                    }
                    log_overlay_geometry(window, display_bounds, cx);
                    cx.notify();
                });
                if let Err(error) = result {
                    tracing::error!(%error, "could not reuse overlay");
                }
                continue;
            }
            let owner = cx.entity().downgrade();
            tracing::info!(
                display_id = u64::from(display_id),
                mode = ?mode,
                origin_x = %display_bounds.origin.x,
                origin_y = %display_bounds.origin.y,
                width = %display_bounds.size.width,
                height = %display_bounds.size.height,
                "opening overlay"
            );

            match cx.open_kit_window(
                overlay_options(mode, display_id, display_bounds),
                |window, cx| {
                    tracing::info!(
                        display_id = u64::from(display_id),
                        mode = ?mode,
                        scale = window.scale_factor(),
                        actual_origin_x = %window.bounds().origin.x,
                        actual_origin_y = %window.bounds().origin.y,
                        actual_width = %window.bounds().size.width,
                        actual_height = %window.bounds().size.height,
                        "overlay window ready"
                    );
                    window.on_window_should_close(cx, move |_, _| {
                        tracing::warn!(
                            display_id = u64::from(display_id),
                            mode = ?mode,
                            "native WM_CLOSE on overlay; refusing so the spike stays open"
                        );
                        false
                    });
                    let overlay = cx.new(|cx| {
                        let mut overlay = Overlay::new(
                            display_id,
                            display_bounds,
                            mode,
                            selection_generation,
                            owner,
                            window,
                            cx,
                        );
                        if let Some((shot, render)) = content {
                            overlay.present(shot, render, &setup, upload_available, window, cx);
                        }
                        overlay
                    });
                    let focus = overlay.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    log_overlay_geometry(window, display_bounds, cx);
                    overlay
                },
            ) {
                Ok(handle) => self.overlays.push(handle),
                Err(error) => tracing::error!(?error, "failed to open overlay window"),
            }
        }

        self.preview_active =
            matches!(mode, OverlayMode::Fullscreen) && self.live_overlay_count(cx) > 0;
        self.choose_first_lead(setup.area.as_ref().map(|(display, _)| display.as_str()), cx);
        if matches!(mode, OverlayMode::Fullscreen) && !self.preview_active {
            self.restore_control(cx);
            if self.resident && self.control.is_none() {
                self.retire_ui(cx);
            }
        }

        cx.notify();
    }

    /// Start on the display with the preselected area, else the one under the pointer.
    fn choose_first_lead(&mut self, display: Option<&str>, cx: &mut Context<Self>) {
        let mut rated: Vec<_> = self
            .overlays
            .iter()
            .filter(|handle| handle.read(cx).is_ok_and(|overlay| overlay.editor.is_some()))
            .copied()
            .collect();
        rated.sort_by_cached_key(|handle| {
            handle
                .update(cx, |overlay, window, _| {
                    let chosen = u64::from(overlay.display_id).to_string();
                    std::cmp::Reverse((
                        display.is_some_and(|display| display == chosen),
                        overlay_pointer(window).is_some(),
                    ))
                })
                .unwrap_or(std::cmp::Reverse((false, false)))
        });
        let several = rated.len() > 1;
        if let Some(lead) = rated.first() {
            lead.update(cx, |overlay, window, cx| {
                if let Some(editor) = &overlay.editor {
                    editor.update(cx, |editor, cx| editor.set_lead(true, window, cx));
                }
                if several {
                    window.activate_window();
                }
            })
            .ok();
        }
    }

    fn capture_primary(&mut self, cx: &mut Context<Self>) {
        self.apply_upload_task_default(0, cx);
        let Some(display) = self
            .xcap_displays
            .iter()
            .find(|display| display.is_primary)
            .or_else(|| self.xcap_displays.first())
            .cloned()
        else {
            self.capture_status = "no XCap display".into();
            cx.notify();
            return;
        };
        self.start_capture_task(0, vec![CaptureJob::Display(display.id)], cx);
    }

    #[cfg(target_os = "windows")]
    fn capture_active_window(&mut self, cx: &mut Context<Self>) {
        if self.capturing
            || self.quitting
            || self.settings_loading
            || self.settings_saving
            || self.switching_graphics
            || self.preview_active
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
            || self.output_directory.is_none()
            || self.capture_waits_for_output(cx)
        {
            return;
        }
        self.apply_upload_task_default(3, cx);
        match app_core::foreground_window_capture() {
            Ok(request) => self.start_capture_task(3, vec![request], cx),
            Err(error) => {
                self.capture_status = format!("Active window not captured: {error}");
                self.show_control(cx);
                cx.notify();
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn capture_active_display(&mut self, cx: &mut Context<Self>) {
        if self.capture_input_busy() || self.capture_waits_for_output(cx) {
            return;
        }
        self.apply_upload_task_default(5, cx);
        match app_core::foreground_display_capture() {
            Ok(request) => self.start_capture_task(5, vec![request], cx),
            Err(error) => {
                self.capture_status = format!("Active display not captured: {error}");
                self.show_control(cx);
                cx.notify();
            }
        }
    }

    fn set_last_region(&mut self, region: Option<app_core::RememberedRegion>) {
        self.last_region = region;
        self.update_tray();
    }

    /// The same for a region the user just selected, which the next start knows as well.
    fn remember_region(
        &mut self,
        region: Option<app_core::RememberedRegion>,
        cx: &mut Context<Self>,
    ) {
        if let Some(region) = region.clone().filter(|_| region != self.last_region && !cfg!(test)) {
            let before = std::mem::replace(&mut self.region_write, gpui::Task::ready(()));
            self.region_write = cx.background_spawn(async move {
                before.await;
                if let Err(error) = app_core::save_last_region(&region) {
                    tracing::warn!(%error, "the last region is not kept for the next start");
                }
            });
        }
        self.set_last_region(region);
    }

    fn repeat_last_region(&mut self, cx: &mut Context<Self>) {
        if self.capturing
            || self.quitting
            || self.settings_loading
            || self.settings_saving
            || self.switching_graphics
            || self.preview_active
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
            || self.output_directory.is_none()
            || self.capture_waits_for_output(cx)
        {
            return;
        }
        let Some(region) = self.last_region.clone() else {
            self.capture_status =
                "Select a region before repeating it. It is forgotten when the displays change."
                    .into();
            self.show_page(ControlPage::History, cx);
            self.show_control(cx);
            cx.notify();
            return;
        };
        if !self.graphics {
            self.attach_ui(UiRequest::RepeatRegion, cx);
            return;
        }
        self.start_preset_region(region, true, cx);
    }

    /// A known area opens the same selection with that area already chosen.
    fn start_preset_region(
        &mut self,
        region: app_core::RememberedRegion,
        repeating: bool,
        cx: &mut Context<Self>,
    ) {
        let task = if repeating { 4 } else { 1 };
        self.apply_upload_task_default(task, cx);
        self.preset_region = Some((region, repeating));
        self.start_capture_with_preview(Self::display_jobs(cx), true, Some(task), cx);
        if !self.capturing {
            self.preset_region = None;
        }
    }

    fn capture_all(&mut self, cx: &mut Context<Self>) {
        let jobs: Vec<CaptureJob> = self
            .xcap_displays
            .iter()
            .map(|display| CaptureJob::Display(display.id.clone()))
            .collect();
        if jobs.is_empty() {
            self.capture_status = "no XCap display".into();
            cx.notify();
            return;
        }
        self.start_capture(jobs, cx);
    }

    fn capture_center_region(&mut self, cx: &mut Context<Self>) {
        let Some(display) = self
            .xcap_displays
            .iter()
            .find(|display| display.is_primary)
            .or_else(|| self.xcap_displays.first())
            .cloned()
        else {
            self.capture_status = "no XCap display".into();
            cx.notify();
            return;
        };
        let width = 400.min(display.width);
        let height = 300.min(display.height);
        let x = ((display.width.saturating_sub(width)) / 2) as i32;
        let y = ((display.height.saturating_sub(height)) / 2) as i32;
        self.start_capture(
            vec![CaptureJob::Region {
                display_id: display.id,
                x,
                y,
                width,
                height,
            }],
            cx,
        );
    }

    fn capture_capabilities(&self) -> app_core::CaptureCapabilities {
        #[cfg(test)]
        if let Some(capabilities) = self.test_capture_capabilities {
            return capabilities;
        }
        self.backend.capabilities()
    }

    fn capture_exact_region(&mut self, display: DisplayInfo, cx: &mut Context<Self>) {
        if self.page != ControlPage::Sources
            || self.capture_input_busy()
            || self.output_blocks_capture()
            || self.refreshing
            || !self.capture_capabilities().capture_region
        {
            return;
        }
        let Some(inputs) = &self.exact_region_inputs else {
            return;
        };
        let values = std::array::from_fn(|index| inputs[index].read(cx).value().to_string());
        match workspace::exact_region_request(&display, &values) {
            Ok(region) => {
                self.exact_region_status.clear();
                self.show_page(ControlPage::History, cx);
                self.start_preset_region(region, false, cx);
            }
            Err(error) => {
                self.exact_region_status = error;
                cx.notify();
            }
        }
    }

    fn save_region_preset(&mut self, display: DisplayInfo, cx: &mut Context<Self>) {
        if self.page != ControlPage::Sources || self.image_input_busy() || self.refreshing {
            return;
        }
        let (Some(inputs), Some(name)) = (&self.exact_region_inputs, &self.region_preset_name)
        else {
            return;
        };
        let values = std::array::from_fn(|index| inputs[index].read(cx).value().to_string());
        let result = workspace::exact_region_request(&display, &values).and_then(|region| {
            app_core::RegionPreset::new(&name.read(cx).value(), region.area())
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(preset) => {
                let mut presets = self.region_presets.clone();
                if let Some(previous) = presets.iter_mut().find(|old| old.name == preset.name) {
                    *previous = preset;
                } else {
                    presets.push(preset);
                }
                self.persist_region_presets(presets, cx);
            }
            Err(error) => {
                self.exact_region_status = error;
                cx.notify();
            }
        }
    }

    fn use_region_preset(
        &mut self,
        preset: &app_core::RegionPreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != ControlPage::Sources
            || self.image_input_busy()
            || !self.region_presets.contains(preset)
        {
            return;
        }
        let Some(inputs) = &self.exact_region_inputs else {
            return;
        };
        for (input, value) in inputs
            .iter()
            .zip([preset.x, preset.y, preset.width, preset.height])
        {
            input.update(cx, |input, cx| {
                input.set_value(value.to_string(), window, cx)
            });
        }
        if let Some(name) = &self.region_preset_name {
            name.update(cx, |input, cx| {
                input.set_value(preset.name.clone(), window, cx)
            });
        }
        self.exact_region_status = "Preset loaded. Choose a display and capture explicitly.".into();
        cx.notify();
    }

    fn remove_region_preset(&mut self, preset: &app_core::RegionPreset, cx: &mut Context<Self>) {
        if self.page != ControlPage::Sources || self.image_input_busy() {
            return;
        }
        let Some(index) = self
            .region_presets
            .iter()
            .position(|current| current == preset)
        else {
            return;
        };
        let mut presets = self.region_presets.clone();
        presets.remove(index);
        self.persist_region_presets(presets, cx);
    }

    fn persist_region_presets(
        &mut self,
        presets: Vec<app_core::RegionPreset>,
        cx: &mut Context<Self>,
    ) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let upload_task_defaults = self.upload_task_defaults.clone();
        let output_task_profiles = self.output_task_profiles;
        self.settings_saving = true;
        self.exact_region_status = "Saving region presets…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()?;
                    Ok::<_, anyhow::Error>(settings.region_presets)
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                match result {
                    Ok(presets) => {
                        this.region_presets = presets;
                        this.exact_region_status = "Region presets saved.".into();
                    }
                    Err(error) => {
                        this.exact_region_status = format!("Region presets unchanged: {error:#}")
                    }
                }
                this.settings_status = this.exact_region_status.clone();
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn replace_last_render(&mut self, render: Arc<gpui::RenderImage>, cx: &mut Context<Self>) {
        if self.resident && self.control.is_none() {
            self.keep_message_picture(render);
            return;
        }
        if let Some(previous) = self.last_render.replace(render) {
            let Some(control) = self.control else {
                return;
            };
            cx.defer(move |cx| {
                control
                    .update(cx, |_, window, _| {
                        if let Err(error) = window.drop_image(previous) {
                            tracing::warn!(%error, "could not release previous thumbnail");
                        }
                    })
                    .ok();
            });
        }
    }

    fn abort_quit(&mut self, _cx: &mut Context<Self>) {
        self.quitting = false;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.set_unix_quitting(false);
    }

    /// A part of a recording is being saved; quitting waits until its unfinished file is gone.
    fn saving_cut(&self) -> bool {
        #[cfg(target_os = "windows")]
        return self.cutting.is_some();
        #[cfg(not(target_os = "windows"))]
        false
    }

    fn finish_quit_if_idle(&mut self, cx: &mut Context<Self>) {
        self.start_next_output(cx);
        self.show_unseen_failure(cx);
        self.open_waiting_pins(cx);
        self.open_waiting_texts(cx);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.unix_show_pending
            && !self.switching_graphics
            && (self.quitting || (!self.capturing && !self.preview_active))
        {
            self.unix_show_pending = false;
            self.unix_reopen(cx);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if !self.quitting {
            self.set_unix_quitting(false);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self.quitting {
            self.set_unix_quitting(true);
            self.stop_unix_native_services(cx);
            if self.unix_services_stopping || self.unix_services.is_some() {
                return;
            }
        }
        if !self.quitting && self.pending_open_image.is_some() {
            self.try_open_pending_image(cx);
        }
        if self.quitting
            && !self.saving_cut()
            && !self.capturing
            && !self.refreshing
            && !self.copying
            && !self.saving
            && !self.switching_graphics
            && !self.settings_saving
            && !self.history_mutating
            && self.history_thumb_loading.is_none()
            && !self.upload_config_loading
            && self.upload_cancel.is_none()
            && !self.editor_closing
            && !self.has_unseen_failure()
        {
            cx.defer(close_application);
        } else if !self.quitting
            && self.resident
            && self.control.is_none()
            && self.graphics
            && self.messages.idle()
            && !self.pins.active()
            && !self.text_windows.active()
            && self.editor.is_none()
            && !self.editor_closing
            && !self.preview_active
            && !self.capturing
            && !self.refreshing
            && !self.copying
            && !self.saving
            && !self.switching_graphics
            && !self.settings_saving
            && !self.history_mutating
        {
            self.retire_ui(cx);
        }
        self.upload_next_capture(cx);
        #[cfg(target_os = "windows")]
        {
            self.upload_next_requested(cx);
            self.upload_next_watched(cx);
        }
    }

    fn copy_last_capture(&mut self, cx: &mut Context<Self>) {
        if self.copying || self.saving {
            return;
        }
        self.copy_and_save(Vec::new(), cx);
    }

    fn open_redaction_editor(&mut self, cx: &mut Context<Self>) {
        let source = self
            .last_capture
            .clone()
            .map(|image| EditorImage::Captured(Box::new(image)))
            .or_else(|| self.last_saved.clone().map(EditorImage::SavedPng));
        if let Some(source) = source {
            self.open_redaction_source(source, cx);
        }
    }

    fn open_history_editor(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_redaction_source(EditorImage::SavedPng(path), cx);
    }

    fn queue_open_image(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.quitting || !path.is_absolute() || path.as_os_str().as_encoded_bytes().len() > 4096
        {
            return;
        }
        if self.pending_open_image.is_some() {
            self.capture_status = "An image is already waiting to open.".into();
            cx.notify();
            return;
        }
        self.pending_open_image = Some(path);
        self.try_open_pending_image(cx);
    }

    fn try_open_pending_image(&mut self, cx: &mut Context<Self>) {
        if !self.image_input_busy()
            && let Some(path) = self.pending_open_image.take()
        {
            self.open_redaction_source(EditorImage::File(path), cx);
        }
    }

    fn image_input_busy(&self) -> bool {
        self.copying || self.saving || self.capture_input_busy()
    }

    /// Outputs of earlier captures are left out; see [`Self::output_blocks_capture`].
    fn capture_input_busy(&self) -> bool {
        self.editor.is_some()
            || self.editor_closing
            || self.capturing
            || self.quitting
            || self.capture_delay.is_some()
            || self.settings_loading
            || self.settings_saving
            || self.history_mutating
            || self.switching_graphics
            || self.preview_active
            || self.output_directory.is_none()
    }

    fn paste_image(&mut self, cx: &mut Context<Self>) {
        if self.image_input_busy() {
            return;
        }
        self.show_page(ControlPage::History, cx);
        let read = cx.read_image_from_clipboard_async();
        #[cfg(target_os = "linux")]
        let backend = focused_clipboard_backend(read.is_some(), cx.compositor_name());
        #[cfg(not(target_os = "linux"))]
        let backend = app_core::NativeClipboardBackend::Automatic;
        self.open_redaction_source_with_read(EditorImage::Clipboard(backend), read, cx);
    }

    fn open_image(&mut self, cx: &mut Context<Self>) {
        if self.image_input_busy() {
            return;
        }
        self.show_page(ControlPage::History, cx);
        self.begin_capturing(cx);
        self.capture_status = "Choosing an image…".into();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Open a PNG, JPEG or WebP image to edit a copy")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            this.update(cx, |this, cx| {
                this.finish_capturing(cx);
                if this.quitting {
                    this.finish_quit_if_idle(cx);
                    return;
                }
                match selected {
                    Ok(Ok(Some(paths))) if paths.len() == 1 => {
                        this.open_redaction_source(
                            EditorImage::File(paths.into_iter().next().unwrap()),
                            cx,
                        );
                    }
                    Ok(Ok(None)) => this.capture_status = "Image selection canceled.".into(),
                    Ok(Ok(Some(_))) => {
                        this.capture_status = "Choose exactly one PNG, JPEG or WebP image.".into()
                    }
                    Err(_) | Ok(Err(_)) => {
                        this.capture_status = "Could not select an image.".into()
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_dropped_image(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.image_input_busy() {
            return;
        }
        self.show_page(ControlPage::History, cx);
        let [path] = paths else {
            self.capture_status = "Drop exactly one PNG, JPEG or WebP image to edit a copy.".into();
            cx.notify();
            return;
        };
        self.open_redaction_source(EditorImage::File(path.clone()), cx);
    }

    fn open_dropped_encoded(&mut self, data: &gpui::ExternalImageDrop, cx: &mut Context<Self>) {
        if self.image_input_busy() {
            #[cfg(all(target_os = "windows", screenshots_native_drop_acceptance))]
            if data.bytes.as_ref().is_some_and(|bytes| !bytes.is_empty()) {
                gpui_platform_windows::native_drop_acceptance_busy_admission();
            }
            return;
        }
        let Some(bytes) = data
            .bytes
            .as_ref()
            .filter(|bytes| !bytes.is_empty() && bytes.len() <= 32 * 1024 * 1024)
        else {
            self.capture_status = "Dropped image is missing or exceeds 32 MiB.".into();
            cx.notify();
            return;
        };
        self.show_page(ControlPage::History, cx);
        self.open_redaction_source(EditorImage::Encoded(bytes.clone()), cx);
    }
    fn open_dropped_url(&mut self, data: &gpui::ExternalUrlDrop, cx: &mut Context<Self>) {
        #[cfg(all(feature = "native-drop-probe", target_os = "linux"))]
        if std::env::var("SHOTLET_NATIVE_DROP_PRIVATE").as_deref() == Ok("1") {
            println!("DROP_PROBE url-route");
        }

        if self.image_input_busy() {
            return;
        }
        if data.url.is_empty() || data.url.len() > 4096 {
            self.capture_status = "Drop one supported HTTP(S) image URL.".into();
            cx.notify();
            return;
        }
        match app_core::ImageUrlSource::new(data.url.to_string(), data.url.starts_with("http://")) {
            Ok(source) => {
                self.show_page(ControlPage::History, cx);
                self.open_redaction_source(EditorImage::Url(source), cx);
            }
            Err(_) => {
                self.capture_status = "Drop one supported HTTP(S) image URL.".into();
                cx.notify();
            }
        }
    }

    fn open_redaction_source(&mut self, source: EditorImage, cx: &mut Context<Self>) {
        self.open_redaction_source_with_read(source, None, cx)
    }
    fn open_redaction_source_with_read(
        &mut self,
        source: EditorImage,
        read: Option<gpui::Task<Result<gpui::Image, gpui::ClipboardReadError>>>,
        cx: &mut Context<Self>,
    ) {
        if self.image_input_busy() {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        self.begin_capturing(cx);
        let generation = self.capture_generation;
        let cancellation = self
            .native_capture_cancel
            .clone()
            .expect("Image admission owns cancellation");
        let delivery_cancel = cancellation.clone();
        #[cfg(test)]
        let test_library_load_cancel = self.test_library_load_cancel.clone();
        self.capture_status = "Opening image editor…".into();
        cx.spawn(async move |this, cx| {
            let source = if let Some(read) = read {
                read.await
                    .map(|image| EditorImage::Encoded(Arc::new(image.bytes)))
                    .map_err(|error| error.to_string())
            } else {
                Ok(source)
            };
            let result = match source {
                Err(error) => Err(error),
                Ok(source) => {
                    cx.background_spawn(async move {
                        cancellation.check().map_err(|e| e.to_string())?;
                        let mut source = match source {
                            EditorImage::Captured(source) => *source,
                            EditorImage::Url(source) => source
                                .capture_with_cancel(&|| cancellation.check())
                                .map_err(|e| format!("{e:#}"))?,
                            EditorImage::Clipboard(backend) => {
                                app_core::capture_clipboard_image_with_cancel(backend, &|| {
                                    cancellation.check()
                                })
                                .map_err(|e| format!("{e:#}"))?
                            }
                            file => {
                                let pixels = match file {
                                    EditorImage::SavedPng(path) => {
                                        app_core::load_saved_image(&path, || {
                                            #[cfg(test)]
                                            if let Some((checks, after)) = &test_library_load_cancel
                                                && checks.fetch_add(
                                                    1,
                                                    std::sync::atomic::Ordering::AcqRel,
                                                ) + 1
                                                    >= *after
                                            {
                                                cancellation.cancel();
                                            }
                                            cancellation.check().is_err()
                                        })
                                    }
                                    EditorImage::File(path) => {
                                        app_core::load_editor_image_with_cancel(&path, &|| {
                                            cancellation.check().is_err()
                                        })
                                    }
                                    EditorImage::Encoded(bytes) => {
                                        app_core::decode_editor_image_bytes_with_backing_and_cancel(
                                            &bytes,
                                            bytes.capacity(),
                                            &|| cancellation.check().is_err(),
                                        )
                                    }
                                    EditorImage::Clipboard(_) | EditorImage::Url(_) => {
                                        unreachable!()
                                    }
                                    EditorImage::Captured(_) => unreachable!(),
                                }
                                .map_err(|e| format!("{e:#}"))?;
                                CapturedImage {
                                    desktop_layout: None,
                                    width: pixels.width(),
                                    height: pixels.height(),
                                    pixels: Arc::new(pixels),
                                    display_id: "saved-image".into(),
                                    window_id: None,
                                    png_path: directory.join("source.png"),
                                    elapsed_ms: 0,
                                    source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                                    display_geometry: None,
                                }
                            }
                        };
                        cancellation.check().map_err(|e| e.to_string())?;
                        source.png_path = directory.join("source.png");
                        let render = render_frame(&source);
                        Ok::<_, String>((source, render))
                    })
                    .await
                }
            };
            this.update(cx, |this, cx| {
                this.deliver_image_input(generation, &delivery_cancel, result, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn deliver_image_input(
        &mut self,
        generation: u64,
        cancellation: &app_core::NativeCaptureCancellation,
        result: Result<(CapturedImage, Arc<gpui::RenderImage>), String>,
        cx: &mut Context<Self>,
    ) {
        if self.capture_generation != generation {
            return;
        }
        // Keep the operation token alive through foreground delivery; render preparation
        // can complete just before Escape/Quit cancels this same generation.
        let canceled = cancellation.check().is_err();
        self.finish_capturing(cx);
        if self.quitting {
            self.finish_quit_if_idle(cx);
            return;
        }
        if canceled {
            self.capture_status = "Image opening canceled.".into();
            self.history_action_status = self.capture_status.clone();
            self.finish_quit_if_idle(cx);
            cx.notify();
            return;
        }
        match result {
            Ok((source, render)) => {
                self.show_prepared_editor(source, render, EditorOrigin::Image, cx)
            }
            Err(error) => {
                self.capture_status = format!("Could not load image: {error}");
                self.history_action_status = self.capture_status.clone();
            }
        }
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    fn show_prepared_editor(
        &mut self,
        source: CapturedImage,
        render: Arc<gpui::RenderImage>,
        origin: EditorOrigin,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let close_owner = owner.clone();
        let upload_available = self.upload_destination.is_some();
        let bounds = Bounds::centered(None, size(px(1000.0), px(760.0)), cx);
        let title = if origin == EditorOrigin::Image {
            "Edit a copy — Shotlet"
        } else {
            "New screenshot — Shotlet"
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(760.0), px(400.0))),
            ..app_window_options(title)
        };
        match cx.open_kit_window(options, |window, cx| {
            window.on_window_should_close(cx, move |_, cx| {
                let owner = close_owner.clone();
                cx.defer(move |cx| {
                    owner.update(cx, |this, cx| this.close_editor(cx)).ok();
                });
                false
            });
            cx.new(|cx| {
                RedactionEditor::new(
                    source,
                    render,
                    owner,
                    origin,
                    upload_available,
                    window,
                    cx,
                )
            })
        }) {
            Ok(handle) => {
                self.editor = Some(handle);
                self.capture_status = if origin == EditorOrigin::Image {
                    "Image editor open. Original remains unchanged."
                } else {
                    "Editor open. The capture is not saved yet."
                }
                .into();
            }
            Err(error) => self.capture_status = format!("Could not open editor: {error}"),
        }
    }
    fn close_editor(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.editor.take() else {
            return;
        };
        self.editor_closing = true;
        self.cancel_pick_targets();
        self.capture_status = "Editor closed. Original remains unchanged.".into();
        self.history_action_status = self.capture_status.clone();
        let owner = cx.entity().downgrade();
        cx.defer(move |cx| {
            let hidden = handle
                .update(cx, |_, window, _| {
                    #[cfg(target_os = "windows")]
                    {
                        let native = native_window(window)?;
                        native
                            .request_visible(false)
                            .map_err(|error| error.to_string())?;
                        Ok(native)
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        window.minimize_window();
                        Ok::<_, String>(())
                    }
                })
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            cx.spawn(async move |cx| {
                #[cfg(target_os = "windows")]
                let settled = cx
                    .background_spawn(async move {
                        let native = hidden?;
                        native
                            .wait_until_hidden()
                            .map_err(|error| error.to_string())?;
                        app_core::wait_for_desktop_compositor()
                            .map_err(|error| error.to_string())?;
                        app_core::wait_for_desktop_compositor()
                            .map_err(|error| error.to_string())?;
                        Ok::<_, String>(native)
                    })
                    .await;
                #[cfg(not(target_os = "windows"))]
                let settled = hidden;
                #[cfg_attr(not(target_os = "windows"), allow(clippy::let_unit_value))]
                let native = match settled {
                    Ok(native) => native,
                    Err(error) => {
                        owner
                            .update(cx, |this, cx| {
                                this.editor_closing = false;
                                this.abort_quit(cx);
                                this.editor = Some(handle);
                                this.capture_status = format!("Could not close editor: {error}");
                                this.restore_control(cx);
                                cx.notify();
                            })
                            .ok();
                        return;
                    }
                };
                handle
                    .update(cx, |editor, window, _| {
                        editor.release_images(window);
                        window.remove_window();
                    })
                    .ok();
                #[cfg(target_os = "windows")]
                let destroyed = cx
                    .background_spawn(async move { native.wait_until_destroyed() })
                    .await;
                #[cfg(not(target_os = "windows"))]
                let destroyed = {
                    let () = native;
                    Ok::<_, String>(())
                };
                owner
                    .update(cx, |this, cx| {
                        this.editor_closing = false;
                        if let Err(error) = destroyed {
                            this.capture_status = format!("Editor cleanup failed: {error}");
                        }
                        this.restore_control(cx);
                        this.request_history_thumbs(cx);
                        this.try_open_pending_image(cx);
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
        });
        cx.notify();
    }
    fn export_redaction(
        &mut self,
        source: CapturedImage,
        regions: Vec<app_core::PixelRegion>,
        crop: Option<app_core::PixelRegion>,
        remembered: Option<app_core::RememberedRegion>,
        annotations: Vec<app_core::DrawAnnotation>,
        pixelations: Vec<app_core::PixelRegion>,
        pixelation: Option<Arc<app_core::PixelationGrid>>,
        blurs: Vec<app_core::PixelRegion>,
        cuts: Vec<app_core::ImageCut>,
        mode: OutputMode,
        cx: &mut Context<Self>,
    ) {
        if self.capturing || self.output_blocks_capture() || self.quitting {
            return;
        }
        let topology = self.topology_generation;
        // An edited copy of an older image is not a new capture and never uploads on its own.
        let captured = self.preview_active
            || self
                .editor
                .is_some_and(|editor| editor.read(cx).is_ok_and(|editor| editor.new_capture()));
        if self.preview_active {
            if let Some(crop) = crop {
                self.note_selection(&source, crop);
            }
            self.close_overlays(cx);
        } else if !captured {
            self.capture_origin = CaptureOrigin::Unknown;
        }
        self.close_editor(cx);
        self.begin_capturing(cx);
        self.capture_status = "Applying image edits…".into();
        let style = self.capture_style();
        let style = app_core::ImageStyle { automatic: captured && style.automatic, ..style };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    app_core::render_ordered_snapshot(
                        &source,
                        &regions,
                        crop,
                        &annotations,
                        &pixelations,
                        pixelation.as_deref(),
                        &blurs,
                    )
                    .and_then(|shot| {
                        let shot = without_cuts(shot, crop, &cuts)?;
                        let shot = automatic_style(shot, style);
                        let thumbnail = render_thumbnail(&shot);
                        Ok((shot, thumbnail))
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                this.finish_capturing(cx);
                if this.quitting {
                    this.finish_quit_if_idle(cx);
                    return;
                }
                match result {
                    Ok((shot, thumbnail)) => {
                        if let Some(region) =
                            remembered.filter(|_| this.topology_generation == topology)
                        {
                            this.remember_region(Some(region), cx);
                        }
                        this.history_focus = None;
                        this.replace_last_render(thumbnail, cx);
                        this.last_saved = None;
                        this.last_capture = Some(shot.clone());
                        this.capture_status = "Edited copy prepared. Original file is kept.".into();
                        if !mode.saves() {
                            this.save_status = "Not saved · Edited image is kept in memory".into();
                            this.expire_last_capture(cx);
                        }
                        if !mode.copies() {
                            this.clipboard_status = if mode.uploads() {
                                "Clipboard unchanged (Upload)".into()
                            } else {
                                "Clipboard unchanged (Save only)".into()
                            };
                        }
                        if let Some(profile) = mode.profile().filter(|_| captured) {
                            this.expect_follow_up(profile, 1);
                        }
                        this.output_captures(
                            if mode.saves() {
                                vec![shot.clone()]
                            } else {
                                Vec::new()
                            },
                            mode.copies(),
                            cx,
                        );
                        if mode.uploads()
                            && let Some(destination) = this.upload_destination.clone()
                        {
                            this.queue_upload(
                                output_queue::FollowUpSource::Pixels(Box::new(shot)),
                                destination,
                                true,
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        this.capture_status = format!("Image editing failed: {error:#}");
                        if this.control.is_none() {
                            this.show_control(cx);
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn drop_history_images(
        &self,
        images: impl IntoIterator<Item = Arc<gpui::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let Some(control) = self.control else {
            return;
        };
        for render in images {
            cx.defer(move |cx| {
                control
                    .update(cx, |_, window, _| {
                        window.drop_image(render).ok();
                    })
                    .ok();
            });
        }
    }

    fn cancel_history_thumb_job(&mut self) {
        if let Some(cancel) = &self.history_thumb_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn invalidate_capture_topology(&mut self, cx: &mut Context<Self>) {
        self.topology_generation = self.topology_generation.wrapping_add(1);
        self.set_last_region(None);
        if self.capture_display_generation.is_some()
            && let Some(cancel) = &self.native_capture_cancel
        {
            cancel.cancel();
        }
        if self.preview_active {
            tracing::warn!("selection canceled: display topology changed");
            self.capture_status = "Selection canceled: display geometry changed. Try again.".into();
            let generation = (self.capture_generation, self.topology_generation);
            let owner = cx.entity().downgrade();
            // Display callbacks may still own a window borrow; retire after native dispatch.
            cx.defer(move |cx| {
                owner
                    .update(cx, |this, cx| {
                        if (this.capture_generation, this.topology_generation) == generation
                            && this.preview_active
                        {
                            this.cancel_overlays(cx);
                        }
                    })
                    .ok();
            });
        }
        cx.notify();
    }

    fn begin_capturing(&mut self, cx: &mut Context<Self>) {
        self.begin_capture_work(cx);
        self.discard_failed_capture_saves();
    }

    fn begin_capture_work(&mut self, cx: &mut Context<Self>) {
        cx.cancel_pending_native_drop();
        self.capture_generation = self.capture_generation.wrapping_add(1);
        self.capture_display_generation = None;
        self.cancel_history_thumb_job();
        if let Some(cancellation) = &self.native_capture_cancel {
            cancellation.cancel();
        }
        if let Some(cancellation) = &self.native_sources_cancel {
            cancellation.cancel();
        }
        self.native_capture_cancel = Some(app_core::NativeCaptureCancellation::default());
        self.capturing = true;
    }

    /// An image that was only copied stays ready for editing, pinning or saving for a while.
    /// Then the tray gives its memory back. An open window or a failed save keeps it, and the
    /// wait starts over after a window was open.
    fn expire_last_capture(&mut self, cx: &mut Context<Self>) {
        const KEEP: std::time::Duration = std::time::Duration::from_secs(2 * 60);
        let Some(pixels) = self
            .last_capture
            .as_ref()
            .map(|shot| Arc::downgrade(&shot.pixels))
        else {
            return;
        };
        self.last_capture_used = false;
        self.last_capture_expiry = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(KEEP).await;
                let done = this.update(cx, |this, cx| {
                    let current = this
                        .last_capture
                        .as_ref()
                        .is_some_and(|shot| std::ptr::eq(Arc::as_ptr(&shot.pixels), pixels.as_ptr()));
                    if !current || !this.failed_capture_saves.is_empty() {
                        return true;
                    }
                    let in_use = this.control.is_some()
                        || this.editor.is_some()
                        || this.copying
                        || this.saving;
                    if std::mem::replace(&mut this.last_capture_used, in_use) || in_use {
                        return false;
                    }
                    this.last_capture = None;
                    this.save_status = "Not saved · Image was released from memory".into();
                    cx.notify();
                    true
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn finish_capturing(&mut self, cx: &mut Context<Self>) {
        self.capture_display_generation = None;
        self.native_capture_cancel = None;
        self.capturing = false;
        self.remove_hidden_message(cx);
        self.request_history_thumbs(cx);
        self.check_for_updates_after_capture(cx);
    }

    fn clear_history_thumbs(&mut self, cx: &mut Context<Self>) {
        self.cancel_history_thumb_job();
        // The callback releases admission after the canceled worker actually stops.
        self.history_thumb_failed.clear();
        self.history_lengths.clear();
        let images: Vec<_> = self
            .history_thumbs
            .drain()
            .map(|(_, render)| render)
            .collect();
        self.drop_history_images(images, cx);
    }

    fn history_thumbs_blocked(&self) -> bool {
        self.quitting
            || !self.history_visible
            || self.history_loading
            || self.capturing
            || self.copying
            || self.saving
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
    }

    /// Entries whose picture may be in memory: those on screen and the chosen one.
    fn wanted_history_thumbs(&self) -> impl Iterator<Item = &app_core::HistoryEntry> {
        let shown = self.library_grid.pictures(self.history_entries.len());
        let chosen = self.history_focus;
        self.history_entries[shown]
            .iter()
            .chain(self.history_entries.iter().filter(move |entry| Some(entry.id) == chosen))
    }

    /// Releases the pictures that were scrolled away and reads the ones that came into view.
    fn follow_history_scroll(&mut self, cx: &mut Context<Self>) {
        let wanted: HashSet<_> = self.wanted_history_thumbs().map(|entry| entry.id).collect();
        let left: Vec<_> =
            self.history_thumbs.keys().copied().filter(|id| !wanted.contains(id)).collect();
        let images: Vec<_> =
            left.iter().filter_map(|id| self.history_thumbs.remove(id)).collect();
        self.drop_history_images(images, cx);
        self.request_history_thumbs(cx);
    }

    fn request_history_thumbs(&mut self, cx: &mut Context<Self>) {
        if self.history_thumbs_blocked()
            || self.history_thumb_loading.is_some()
            || self
                .history_thumb_cancel
                .as_ref()
                .is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Relaxed))
        {
            return;
        }
        let Some(entry) = self.wanted_history_thumbs().find(|entry| {
            !self.history_thumbs.contains_key(&entry.id)
                && !self.history_thumb_failed.contains(&entry.id)
        }) else {
            return;
        };
        let id = entry.id;
        let entry = entry.clone();
        let revision = self.history_revision;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.history_thumb_cancel = Some(cancel.clone());
        self.history_thumb_loading = Some(id);
        let library = self.history_library();
        cx.spawn(async move |this, cx| {
            let flag = cancel.clone();
            let result = cx
                .background_spawn(async move {
                    load_card_picture(library.as_deref(), &entry, &flag)
                })
                .await;
            this.update(cx, |this, cx| {
                let (result, length) = split_card_picture(result);
                let stale = this.history_thumb_loading != Some(id)
                    || !this
                        .history_thumb_cancel
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &cancel));
                if stale {
                    if let Ok(render) = result {
                        this.drop_history_images([render], cx);
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                    return;
                }
                this.history_thumb_cancel = None;
                this.history_thumb_loading = None;
                if this.history_visible
                    && this.history_revision == revision
                    && !cancel.load(std::sync::atomic::Ordering::Relaxed)
                    && this.wanted_history_thumbs().any(|entry| entry.id == id)
                {
                    match result {
                        Ok(render) => {
                            this.history_thumbs.insert(id, render);
                            this.history_lengths.extend(length.map(|length| (id, length)));
                        }
                        Err(_) => {
                            this.history_thumb_failed.insert(id);
                        }
                    }
                } else if let Ok(render) = result {
                    this.drop_history_images([render], cx);
                }
                this.request_history_thumbs(cx);
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn clear_history_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.history_preview_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.history_preview_status.clear();
        if let Some((id, render)) = self.history_preview.take()
            && !self.history_thumbs.contains_key(&id)
        {
            self.drop_history_images([render], cx);
        }
    }

    fn preview_history_image(&mut self, id: i64, revision: u64, cx: &mut Context<Self>) {
        if self.quitting || !self.history_visible || self.history_revision != revision {
            return;
        }
        if self
            .history_preview
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
        {
            self.clear_history_preview(cx);
            cx.notify();
            return;
        }
        if let Some(render) = self.history_thumbs.get(&id).cloned() {
            self.clear_history_preview(cx);
            self.history_preview = Some((id, render));
            self.history_preview_status = "Preview only · Image and clipboard unchanged".into();
            cx.notify();
            return;
        }
        if self.capturing
            || self.copying
            || self.saving
            || self.history_loading
            || self.history_mutating
            || self.history_preview_cancel.is_some()
            || self.capture_delay.is_some()
            || self.editor.is_some()
            || self.editor_closing
        {
            return;
        }
        let Some(entry) = self
            .history_entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
        else {
            return;
        };
        self.clear_history_preview(cx);
        self.history_thumb_failed.remove(&id);
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.history_preview_cancel = Some(cancel.clone());
        self.history_preview_status = "Loading preview…".into();
        self.begin_capture_work(cx);
        let library = self.history_library();
        cx.spawn(async move |this, cx| {
            let flag = cancel.clone();
            let result = cx
                .background_spawn(async move {
                    load_card_picture(library.as_deref(), &entry, &flag)
                })
                .await;
            this.update(cx, |this, cx| {
                let (result, length) = split_card_picture(result);
                this.history_preview_cancel = None;
                if !this.quitting
                    && this.history_visible
                    && this.history_revision == revision
                    && !cancel.load(std::sync::atomic::Ordering::Relaxed)
                {
                    match result {
                        Ok(render) => {
                            this.history_thumbs.insert(id, render.clone());
                            this.history_lengths.extend(length.map(|length| (id, length)));
                            this.history_preview = Some((id, render));
                            this.history_preview_status =
                                "Preview only · Image and clipboard unchanged".into();
                        }
                        Err(error) => {
                            this.history_thumb_failed.insert(id);
                            this.history_preview_status = format!("Preview unavailable: {error}")
                        }
                    }
                } else if let Ok(render) = result {
                    this.drop_history_images([render], cx);
                }
                this.finish_capturing(cx);
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn copy_last_file_path(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.last_saved.clone() {
            self.copy_file_reference(path, None, FileClipboardKind::Path, cx);
        }
    }

    #[cfg(target_os = "windows")]
    fn copy_last_file(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.last_saved.clone() {
            self.copy_file_reference(path, None, FileClipboardKind::File, cx);
        }
    }

    fn copy_file_reference(
        &mut self,
        path: PathBuf,
        history_revision: Option<u64>,
        kind: FileClipboardKind,
        cx: &mut Context<Self>,
    ) {
        if self.capturing
            || self.capture_delay.is_some()
            || self.copying
            || self.saving
            || self.quitting
            || self.settings_loading
            || self.settings_saving
            || self.history_mutating
            || self.switching_graphics
            || self.preview_active
            || self.editor.is_some()
            || self.editor_closing
        {
            return;
        }
        self.start_file_copy(path, history_revision, kind, cx);
    }

    fn start_file_copy(
        &mut self,
        path: PathBuf,
        history_revision: Option<u64>,
        kind: FileClipboardKind,
        cx: &mut Context<Self>,
    ) {
        if self.copying || self.quitting {
            return;
        }
        let (label, success) = match kind {
            FileClipboardKind::Path => ("file path", "File path copied to clipboard"),
            #[cfg(target_os = "windows")]
            FileClipboardKind::File => ("file", "File copied to clipboard"),
        };
        let clipboard = self.clipboard.clone();
        self.copying = true;
        self.clipboard_status = format!("Copying {label}…");
        if history_revision.is_some() {
            self.history_action_status = self.clipboard_status.clone();
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut clipboard = clipboard
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Clipboard state is unavailable"))?;
                    match kind {
                        FileClipboardKind::Path => {
                            let text = path.to_str().ok_or_else(|| {
                                anyhow::anyhow!("The path cannot be represented as Unicode text")
                            })?;
                            clipboard.copy_text(text.to_owned())
                        }
                        #[cfg(target_os = "windows")]
                        FileClipboardKind::File => clipboard.copy_file(&path),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.copying = false;
                this.clipboard_status = match result {
                    Ok(()) => success.into(),
                    Err(error) => format!("Could not copy {label}: {error:#}"),
                };
                if history_revision.is_some_and(|revision| {
                    this.history_visible && this.history_revision == revision
                }) {
                    this.history_action_status = this.clipboard_status.clone();
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn copy_history_capture(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.capturing
            || self.capture_delay.is_some()
            || self.copying
            || self.saving
            || self.quitting
            || self.history_mutating
        {
            return;
        }
        self.copying = true;
        self.history_action_status = "Copying image…".into();
        let clipboard = self.clipboard.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    clipboard
                        .lock()
                        .map_err(|error| error.to_string())?
                        .copy_saved_image(&path)
                        .map_err(|error| format!("{error:#}"))
                })
                .await;
            this.update(cx, |this, cx| {
                this.copying = false;
                let status = match result {
                    Ok((width, height)) => format!("Copied {width} × {height} to clipboard"),
                    Err(error) => format!("Could not copy image: {error}"),
                };
                this.clipboard_status = status.clone();
                this.history_action_status = status;
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn toggle_history_selection(&mut self, id: i64, revision: u64, cx: &mut Context<Self>) {
        if !self.history_visible
            || self.history_loading
            || self.history_mutating
            || self.history_revision != revision
            || !self.history_entries.iter().any(|entry| entry.id == id)
        {
            return;
        }
        if let Some(index) = self
            .history_selected
            .iter()
            .position(|selected| *selected == id)
        {
            self.history_selected.remove(index);
        } else if self.history_selected.len() < 20 {
            self.history_selected.push(id);
        }
        cx.notify();
    }

    fn select_history_page(&mut self, revision: u64, cx: &mut Context<Self>) {
        if self.history_visible
            && !self.history_loading
            && !self.history_mutating
            && self.history_revision == revision
        {
            self.history_selected = self
                .history_entries
                .iter()
                .take(20)
                .map(|entry| entry.id)
                .collect();
            cx.notify();
        }
    }

    fn finish_history_mutation(&mut self, refresh: bool, cx: &mut Context<Self>) {
        self.history_mutating = false;
        let pending = std::mem::take(&mut self.history_refresh_pending);
        if refresh || pending {
            self.refresh_history(None, cx);
        }
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    fn remove_history_capture(&mut self, id: i64, cx: &mut Context<Self>) {
        self.remove_history_captures(vec![id], cx);
    }

    fn can_remove_history_captures(&self, ids: &[i64]) -> bool {
        !(self.quitting
            || !self.history_visible
            || self.history_loading
            || self.history_mutating
            || self.capturing
            || self.copying
            || self.saving
            || self.capture_delay.is_some()
            || ids.is_empty()
            || ids.len() > 20
            || ids
                .iter()
                .any(|id| !self.history_entries.iter().any(|entry| entry.id == *id)))
    }

    #[cfg(target_os = "windows")]
    fn ask_to_recycle(&mut self, ids: Vec<i64>, cx: &mut Context<Self>) {
        if !self.can_remove_history_captures(&ids) {
            return;
        }
        let question = if ids.len() == 1 {
            "The file goes to the Recycle Bin of Windows and leaves the library.".to_owned()
        } else {
            format!("{} files go to the Recycle Bin of Windows and leave the library.", ids.len())
        };
        self.ask_first(
            "Move to the Recycle Bin",
            question,
            "Move",
            move |this, cx| this.recycle_history_captures(ids.clone(), cx),
            cx,
        );
    }

    /// Only files that really went to the Recycle Bin leave the library.
    #[cfg(target_os = "windows")]
    fn recycle_history_captures(&mut self, ids: Vec<i64>, cx: &mut Context<Self>) {
        if !self.can_remove_history_captures(&ids) {
            return;
        }
        let Some(database) = self.history_database.clone() else {
            return;
        };
        let files: Vec<_> = self
            .history_entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .map(|entry| (entry.id, entry.path.clone()))
            .collect();
        self.history_mutating = true;
        self.history_action_status = "Moving to the Recycle Bin…".into();
        cx.spawn(async move |this, cx| {
            let (removed, failed) = cx
                .background_spawn(async move {
                    let mut failed = None;
                    let mut gone = Vec::new();
                    for (id, path) in files {
                        match app_core::move_to_recycle_bin(&path) {
                            Ok(()) => gone.push(id),
                            Err(error) => failed = Some(format!("{error:#}")),
                        }
                    }
                    let removed = if gone.is_empty() {
                        Ok(Vec::new())
                    } else {
                        app_core::remove_history_captures(&database, &gone)
                    };
                    match removed {
                        Ok(removed) => (removed, failed),
                        Err(error) => (Vec::new(), Some(format!("{error:#}"))),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.history_action_status = match failed {
                    Some(error) => format!("Not everything was moved: {error}"),
                    None => "Moved to the Recycle Bin".into(),
                };
                if this.last_saved.as_deref().is_some_and(|saved| {
                    removed.iter().any(|removed| *removed.entry.path == *saved)
                }) {
                    this.last_saved = None;
                }
                this.forget_history_entries(&removed, cx);
                let refresh = this.history_entries.is_empty();
                this.finish_history_mutation(refresh, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn remove_history_captures(&mut self, ids: Vec<i64>, cx: &mut Context<Self>) {
        if !self.can_remove_history_captures(&ids) {
            return;
        }
        let Some(database) = self.history_database.clone() else {
            return;
        };
        self.history_mutating = true;
        self.history_action_status = "Removing history entries…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { app_core::remove_history_captures(&database, &ids) })
                .await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(removed) => {
                        this.history_action_status = format!(
                            "Removed {} history entries. Image files kept.",
                            removed.len()
                        );
                        this.forget_history_entries(&removed, cx);
                        if !removed.is_empty() {
                            this.offer_history_undo(removed, cx);
                        }
                    }
                    Err(error) => {
                        this.history_action_status = format!("Could not remove entries: {error:#}");
                    }
                }
                // The rest of the list stays; only an empty page has to read on.
                let refresh = this.history_entries.is_empty();
                this.finish_history_mutation(refresh, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes removed entries off the list and chooses the neighbor of a removed image.
    fn forget_history_entries(
        &mut self,
        removed: &[app_core::RemovedCapture],
        cx: &mut Context<Self>,
    ) {
        let gone: HashSet<_> = removed.iter().map(|removed| removed.entry.id).collect();
        let next = self
            .history_focus
            .filter(|id| gone.contains(id))
            .and_then(|id| self.history_entries.iter().position(|entry| entry.id == id));
        self.history_entries.retain(|entry| !gone.contains(&entry.id));
        self.history_selected.retain(|id| !gone.contains(id));
        if self.history_preview.as_ref().is_some_and(|(id, _)| gone.contains(id)) {
            self.clear_history_preview(cx);
        }
        if let Some(index) = next {
            self.history_focus = self
                .history_entries
                .get(index)
                .or(self.history_entries.last())
                .map(|entry| entry.id);
        }
        self.follow_history_scroll(cx);
    }

    fn offer_history_undo(
        &mut self,
        removed: Vec<app_core::RemovedCapture>,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let revision = self.history_revision;
        let count = removed.len();
        self.show_notification(
            crate::ui::Notification::success(tr(if count == 1 {
                "Removed from the library. The file stays.".to_owned()
            } else {
                format!("Removed {count} images from the library. The files stay.")
            }))
            .action(tr("Undo"), move |_, cx| {
                owner.update(cx, |this, cx| this.restore_history_captures(&removed, revision, cx)).ok();
            }),
            cx,
        );
    }

    fn restore_history_captures(
        &mut self,
        removed: &[app_core::RemovedCapture],
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(database) = self.history_database.clone().filter(|_| !self.quitting) else {
            return;
        };
        let removed = removed.to_vec();
        cx.spawn(async move |this, cx| {
            let count = removed.len();
            let result = cx
                .background_spawn(async move {
                    app_core::restore_history_captures(&database, &removed)
                })
                .await;
            this.update(cx, |this, cx| {
                let restored = match result {
                    Ok(restored) => restored,
                    Err(error) => {
                        this.history_action_status = format!("Could not restore entries: {error:#}");
                        cx.notify();
                        return;
                    }
                };
                this.history_action_status = if restored.len() == count {
                    format!("Restored {count} history entries")
                } else {
                    format!("Restored {} of {count} history entries", restored.len())
                };
                if this.history_visible
                    && !this.history_loading
                    && this.history_revision == revision
                {
                    // Newest first, like the pages; the list stays where it is.
                    for entry in restored {
                        let at = this.history_entries.partition_point(|other| other.id > entry.id);
                        this.history_entries.insert(at, entry);
                    }
                    this.follow_history_scroll(cx);
                } else {
                    this.refresh_history(None, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn import_history_images(&mut self, cx: &mut Context<Self>) {
        if self.quitting
            || self.history_loading
            || self.history_mutating
            || self.capturing
            || self.copying
            || self.saving
            || self.capture_delay.is_some()
            || self.settings_saving
        {
            return;
        }
        let Some(database) = self.history_database.clone() else {
            return;
        };
        self.history_mutating = true;
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("Add PNG, JPEG or WebP images to history (up to 100)")),
        });
        cx.spawn(async move |this, cx| {
            let selected = match dialog.await {
                Ok(Ok(paths)) => paths,
                error => {
                    this.update(cx, |this, cx| {
                        this.history_action_status = format!("Image selection failed: {error:?}");
                        this.finish_history_mutation(false, cx);
                    })
                    .ok();
                    return;
                }
            };
            let Some(paths) = selected else {
                this.update(cx, |this, cx| {
                    this.finish_history_mutation(false, cx);
                })
                .ok();
                return;
            };
            this.update(cx, |this, cx| {
                this.history_action_status = "Adding images…".into();
                cx.notify();
            })
            .ok();
            let result = cx
                .background_spawn(async move { app_core::import_capture_files(&database, &paths) })
                .await;
            this.update(cx, |this, cx| {
                let refresh = result.is_ok();
                match result {
                    Ok(report) => {
                        this.history_action_status = format!(
                            "Added {} · Already listed {} · Skipped {}",
                            report.added,
                            report.existing,
                            report.failures.len()
                        );
                        for (path, error) in report.failures.iter().take(3) {
                            this.history_action_status.push_str(&format!(
                                "\n{}: {error}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ));
                        }
                        if report.failures.len() > 3 {
                            this.history_action_status
                                .push_str("\nOnly the first three errors are shown.");
                        }
                    }
                    Err(error) => this.history_action_status = format!("Import failed: {error:#}"),
                }
                this.finish_history_mutation(refresh, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn relink_history_image(&mut self, id: i64, revision: u64, cx: &mut Context<Self>) {
        if self.quitting
            || !self.history_visible
            || self.history_revision != revision
            || self.history_loading
            || self.history_mutating
            || self.capturing
            || self.copying
            || self.saving
            || self.settings_saving
            || self.capture_delay.is_some()
        {
            return;
        }
        let Some(entry) = self
            .history_entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
        else {
            return;
        };
        let Some(database) = self.history_database.clone() else {
            return;
        };
        self.history_mutating = true;
        self.history_action_status =
            "Choose a PNG, JPEG or WebP for this history entry. Image files stay unchanged.".into();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Relink history entry to a PNG, JPEG or WebP image")),
        });
        cx.spawn(async move |this, cx| {
            let selection = dialog.await;
            let path = this
                .update(cx, |this, cx| {
                    if this.quitting || !this.history_visible || this.history_revision != revision {
                        this.finish_history_mutation(false, cx);
                        return None;
                    }
                    match selection {
                        Ok(Ok(Some(paths))) if paths.len() == 1 => {
                            this.history_action_status = "Relinking image…".into();
                            cx.notify();
                            paths.into_iter().next()
                        }
                        other => {
                            this.history_action_status = match other {
                                Ok(Ok(None)) => "Relink canceled. History unchanged.".into(),
                                Ok(Ok(Some(_))) => {
                                    "Select exactly one PNG, JPEG or WebP image. History unchanged."
                                        .into()
                                }
                                error => format!("Image selection failed: {error:?}"),
                            };
                            this.finish_history_mutation(false, cx);
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_spawn(async move {
                    app_core::relink_history_entry(&database, &entry, &path)
                })
                .await;
            this.update(cx, |this, cx| {
                let refresh = result.is_ok();
                if this.history_visible && this.history_revision == revision {
                    this.history_action_status = match result {
                        Ok(()) => "Image relinked. Image files unchanged.".into(),
                        Err(error) => format!("Could not relink image: {error:#}"),
                    };
                }
                this.finish_history_mutation(refresh, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_history_export(&mut self, status: String, revision: u64, cx: &mut Context<Self>) {
        self.saving = false;
        self.history_export_cancel = None;
        self.save_status = status.clone();
        if self.history_visible && self.history_revision == revision {
            self.history_action_status = status;
        }
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    fn cancel_history_export(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.history_export_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.save_status = "Stopping export… Completed copies are kept.".into();
            cx.notify();
        }
    }

    fn begin_history_export(
        &mut self,
        sources: Vec<PathBuf>,
        directory: PathBuf,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        debug_assert!(self.saving && self.history_export_cancel.is_none());
        let format_catalog = self.format_catalog.clone();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.history_export_cancel = Some(cancel.clone());
        self.save_status = format!("Exporting {} selected images…", sources.len());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let policy = format_catalog.load()?.library_export;
                    app_core::export_saved_images(&sources, &directory, policy, false, || {
                        cancel.load(std::sync::atomic::Ordering::Relaxed)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                let status = match result {
                    Ok(report) => {
                        let mut status = format!(
                            "Exported {} · Failed {} · Not exported {}. Originals kept.",
                            report.outputs.len(),
                            report.failures.len(),
                            report.not_exported
                        );
                        if report.outputs.iter().any(|output| output.lossy) {
                            status.push_str(" Explicit lossy conversion applied.");
                        } else if report.outputs.iter().any(|output| output.reencoded) {
                            status.push_str(" Explicit lossless conversion applied.");
                        }
                        for (path, error) in report.failures.iter().take(3) {
                            status.push_str(&format!(
                                "\n{}: {error}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ));
                        }
                        if report.failures.len() > 3 {
                            status.push_str("\nOnly the first three errors are shown.");
                        }
                        status
                    }
                    Err(error) => format!("Could not export selected images: {error:#}"),
                };
                this.finish_history_export(status, revision, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn export_selected_history(&mut self, revision: u64, cx: &mut Context<Self>) {
        if self.quitting
            || !self.history_visible
            || self.history_revision != revision
            || self.history_loading
            || self.history_mutating
            || self.capturing
            || self.copying
            || self.saving
            || self.settings_saving
            || self.capture_delay.is_some()
            || self.history_selected.is_empty()
            || self.history_selected.len() > 20
        {
            return;
        }
        let sources: Vec<_> = self
            .history_entries
            .iter()
            .filter(|entry| self.history_selected.contains(&entry.id))
            .map(|entry| entry.path.clone())
            .collect();
        if sources.len() != self.history_selected.len() {
            return;
        }
        self.saving = true;
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Export selected images to a folder (existing files are kept)")),
        });
        cx.spawn(async move |this, cx| {
            let selection = dialog.await;
            this.update(cx, |this, cx| {
                if this.quitting || !this.history_visible || this.history_revision != revision {
                    this.finish_history_export(
                        "Export canceled before copying. No files exported.".into(),
                        revision,
                        cx,
                    );
                    return;
                }
                match selection {
                    Ok(Ok(Some(mut paths))) if paths.len() == 1 => {
                        this.begin_history_export(sources, paths.remove(0), revision, cx)
                    }
                    other => {
                        let status = match other {
                            Ok(Ok(None)) => "Export canceled. No files exported.".into(),
                            Ok(Ok(Some(_))) => {
                                "Choose one export folder. No files exported.".into()
                            }
                            error => format!("Export folder selection failed: {error:?}"),
                        };
                        this.finish_history_export(status, revision, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn restore_upload_destination(&mut self, cx: &mut Context<Self>) {
        if self.upload_profile_checked || self.upload_config_loading || self.quitting {
            return;
        }
        self.upload_profile_checked = true;
        self.upload_config_loading = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async {
                    let remembered = app_core::UploadDestination::load_remembered()
                        .map_err(|error| format!("{error:#}"));
                    let named = app_core::UploadDestinationCatalog::load()
                        .map(|catalog| catalog.into_entries())
                        .map_err(|error| format!("{error:#}"));
                    (remembered, named)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting {
                    let (remembered, named) = result;
                    let named_error = match named {
                        Ok(entries) => {
                            this.upload_named = entries;
                            None
                        }
                        Err(error) => Some(error),
                    };
                    match remembered {
                        Ok(Some(destination)) => {
                            this.upload_status = format!(
                                "Destination: {} · Remembered · Manual upload",
                                destination.origin()
                            );
                            this.upload_destination = Some(destination);
                            if this.page == ControlPage::Settings
                                && this.settings_section == workspace::SettingsSection::Uploads
                            {
                                this.load_cloud_account(cx);
                            }
                            if let Some(error) = named_error {
                                this.upload_status.push_str(&format!(
                                    " · Named destinations unavailable: {error}"
                                ));
                            }
                        }
                        Ok(None) => {
                            if let Some(error) = named_error {
                                this.upload_status =
                                    format!("Named destinations unavailable: {error}");
                            }
                        }
                        Err(error) => {
                            this.upload_status = format!(
                                "Uploads disabled · Could not restore destination: {error}"
                            );
                            if let Some(named) = named_error {
                                this.upload_status.push_str(&format!(
                                    " · Named destinations unavailable: {named}"
                                ));
                            }
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn clear_upload_links(&mut self) {
        self.upload_url = None;
        self.upload_thumbnail = None;
        self.upload_deletion = None;
    }

    fn persist_upload_destination(&mut self, forget: bool, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading || self.upload_cancel.is_some() {
            return;
        }
        let destination = self.upload_destination.clone();
        if !forget && destination.is_none() {
            return;
        }
        self.upload_profile_checked = true;
        self.upload_config_loading = true;
        if forget {
            self.upload_destination = None;
            self.clear_upload_links();
            self.close_upload_forms();
        }
        cx.spawn(async move |this,cx| {
            let result = cx.background_spawn(async move {
                if forget { app_core::UploadDestination::forget_remembered() } else { destination.unwrap().remember() }.map_err(|error| format!("{error:#}"))
            }).await;
            this.update(cx, |this,cx| {
                this.upload_config_loading = false;
                this.upload_status = match (forget,result) {
                    (true,Ok(())) => "Uploads disabled · Remembered destination removed".into(),
                    (true,Err(error)) => format!("Uploads disabled for this session · Could not remove remembered destination: {error}"),
                    (false,Ok(())) => format!("Destination: {} · Remembered · Manual upload", this.upload_destination.as_ref().map(|value|value.origin()).unwrap_or_default()),
                    (false,Err(error)) => format!("Destination remains session only · Could not remember it: {error}"),
                };
                this.finish_quit_if_idle(cx); cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn save_named_upload_destination(&mut self, cx: &mut Context<Self>) {
        if self.page != ControlPage::Settings
            || !self.upload_named_open
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        let Some(destination) = self.upload_destination.clone() else {
            return;
        };
        let Some(input) = &self.upload_named_input else {
            return;
        };
        let name = input.read(cx).value().to_string();
        let entries = self.upload_named.clone();
        self.upload_config_loading = true;
        self.upload_status = "Saving named destination…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut catalog = app_core::UploadDestinationCatalog::from_entries(entries)?;
                    catalog.upsert(name, destination)?;
                    catalog.save()?;
                    Ok::<_, anyhow::Error>(catalog.into_entries())
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting && this.page == ControlPage::Settings && this.upload_named_open {
                    match result {
                        Ok(entries) => {
                            this.upload_named = entries;
                            this.close_upload_forms();
                            this.upload_status = format!(
                                "Named destination saved · {} saved names · current destination unchanged",
                                this.upload_named.len()
                            );
                        }
                        Err(error) => {
                            this.upload_status =
                                format!("Named destinations unchanged: {error:#}");
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn use_named_upload_destination(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading || self.upload_cancel.is_some() {
            return;
        }
        let Some(destination) = self
            .upload_named
            .iter()
            .find(|entry| entry.name() == name)
            .map(|entry| entry.profile().clone())
        else {
            return;
        };
        self.close_upload_forms();
        self.clear_upload_links();
        self.upload_status = format!(
            "Destination: {} · Named {name} · Session only · Remember to persist as current",
            destination.origin()
        );
        self.upload_destination = Some(destination);
        cx.notify();
    }

    fn apply_upload_task_default(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading {
            return;
        }
        let Some(name) = self
            .upload_task_defaults
            .get(index)
            .filter(|name| !name.is_empty())
            .cloned()
        else {
            return;
        };
        let Some(destination) = self
            .upload_named
            .iter()
            .find(|entry| entry.name() == name)
            .map(|entry| entry.profile().clone())
        else {
            return;
        };
        // A running upload keeps its own destination and its status.
        if self.upload_cancel.is_some() {
            self.upload_destination = Some(destination);
            cx.notify();
            return;
        }
        let label = app_core::CaptureHotkeys::LABELS[index];
        self.clear_upload_links();
        self.upload_status = format!(
            "Destination: {} · Named {name} · Applied for {label} · Session only · Remember to persist as current",
            destination.origin()
        );
        self.upload_destination = Some(destination);
        cx.notify();
    }

    fn choose_upload_task_default(&mut self, task: usize, selected: usize, cx: &mut Context<Self>) {
        if self.settings_loading
            || self.settings_saving
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        let Some(name) = (if selected == 0 {
            Some(String::new())
        } else {
            self.upload_named
                .get(selected.saturating_sub(1))
                .map(|entry| entry.name().to_string())
        }) else {
            return;
        };
        if task >= self.upload_task_defaults.len() || self.upload_task_defaults[task] == name {
            return;
        }
        let mut defaults = self.upload_task_defaults.clone();
        defaults[task] = name;
        self.persist_upload_task_defaults(defaults, cx);
    }

    fn persist_upload_task_defaults(&mut self, defaults: [String; 6], cx: &mut Context<Self>) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        if self.settings_loading
            || self.settings_saving
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let output_task_profiles = self.output_task_profiles;
        self.settings_saving = true;
        self.upload_status = "Saving per-task destination…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()?;
                    Ok::<_, anyhow::Error>(settings.upload_task_defaults)
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                if !this.quitting {
                    this.upload_status = match result {
                        Ok(defaults) => {
                            this.upload_task_defaults = defaults;
                            "Per-task destination saved · Capture applies it to this session and never starts an upload".into()
                        }
                        Err(error) => format!("Per-task destination unchanged: {error:#}"),
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn output_profile_for_task(&self, task: Option<usize>) -> CaptureOutputProfile {
        if let Some(profile) = self.starting_shortcut_output() {
            return profile;
        }
        task.and_then(|index| self.output_task_profiles.get(index).copied().flatten())
            .unwrap_or(self.output_profile)
    }

    fn choose_output_task_profile(&mut self, task: usize, selected: usize, cx: &mut Context<Self>) {
        if self.settings_loading
            || self.settings_saving
            || self.quitting
            || self.capturing
            || self.copying
            || self.saving
            || self.preview_active
            || self.editor.is_some()
            || self.editor_closing
            || self.switching_graphics
            || self.capture_delay.is_some()
        {
            return;
        }
        let profile = if selected == 0 {
            None
        } else if let Some(profile) = CaptureOutputProfile::ALL.get(selected.saturating_sub(1)) {
            Some(*profile)
        } else {
            return;
        };
        if task >= self.output_task_profiles.len() || self.output_task_profiles[task] == profile {
            return;
        }
        let mut profiles = self.output_task_profiles;
        profiles[task] = profile;
        self.persist_output_task_profiles(profiles, cx);
    }

    fn persist_output_task_profiles(
        &mut self,
        profiles: [Option<CaptureOutputProfile>; 6],
        cx: &mut Context<Self>,
    ) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        let strip_metadata_on_upload = self.strip_metadata_on_upload;
        let preferences = self.preferences.clone();
        if self.settings_loading
            || self.settings_saving
            || self.quitting
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        self.settings_saving = true;
        self.settings_status = "Saving per-task output…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(profiles)
                        .with_strip_metadata_on_upload(strip_metadata_on_upload).with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()?;
                    Ok::<_, anyhow::Error>(settings.output_task_profiles)
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                if !this.quitting {
                    this.settings_status = match result {
                        Ok(profiles) => {
                            this.output_task_profiles = profiles;
                            "Per-task output saved · Capture uses it without changing Capture output".into()
                        }
                        Err(error) => format!("Per-task output unchanged: {error:#}"),
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn use_preferences(&mut self, preferences: app_core::CapturePreferences, cx: &mut Context<Self>) {
        if language::choose(preferences.language) {
            self.translate_tray();
            #[cfg(target_os = "windows")]
            if self.explorer_menu == Some("enabled") {
                self.query_explorer_menu("enable", cx);
            }
            // Every open window shows texts, and Chinese has a font of its own.
            theme::show(cx);
        }
        if let Ok(proxy) = app_core::NetworkProxy::parse(&preferences.proxy) {
            app_core::set_network_proxy(proxy);
        }
        self.preferences = preferences;
        #[cfg(target_os = "windows")]
        self.update_fullscreen_watch(cx);
    }

    /// Changes one choice of the shared block and keeps the old one if saving fails.
    fn change_preferences(
        &mut self,
        change: impl FnOnce(&mut app_core::CapturePreferences),
        cx: &mut Context<Self>,
    ) {
        if self.settings_loading || self.settings_saving || self.quitting {
            return;
        }
        let mut next = self.preferences.clone();
        change(&mut next);
        let next = match next.validated() {
            Ok(next) => next,
            Err(error) => {
                self.settings_status = format!("Setting not saved: {error:#}");
                cx.notify();
                return;
            }
        };
        let Some(directory) = self.output_directory.clone().filter(|_| next != self.preferences)
        else {
            return;
        };
        let settings = app_core::CaptureSettings::for_directory(directory)
            .map(|settings| settings.with_theme(theme::selected(cx)))
            .and_then(|settings| settings.with_hotkeys(self.hotkey_bindings.clone()))
            .map(|settings| settings.with_output_profile(self.output_profile))
            .and_then(|settings| settings.with_region_presets(self.region_presets.clone()))
            .and_then(|settings| settings.with_jpeg_quality(self.jpeg_quality))
            .map(|settings| settings.with_export_format(self.export_format))
            .and_then(|settings| settings.with_filename_template(self.filename_template.clone()))
            .and_then(|settings| settings.with_capture_delay(self.capture_delay_seconds))
            .and_then(|settings| {
                settings.with_upload_task_defaults(self.upload_task_defaults.clone())
            })
            .map(|settings| {
                settings
                    .with_output_task_profiles(self.output_task_profiles)
                    .with_strip_metadata_on_upload(self.strip_metadata_on_upload)
                    .with_preferences(next.clone())
            });
        self.settings_saving = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = settings?;
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                this.settings_status = match result {
                    Ok(()) => {
                        this.use_preferences(next, cx);
                        #[cfg(target_os = "windows")]
                        this.update_folder_watch(cx);
                        "Setting saved".into()
                    }
                    Err(error) => format!("Setting not saved: {error:#}"),
                };
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn persist_strip_metadata_on_upload(&mut self, strip: bool, cx: &mut Context<Self>) {
        let capture_delay_seconds = self.capture_delay_seconds;
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        let filename_template = self.filename_template.clone();
        if self.page != ControlPage::Settings
            || self.settings_loading
            || self.settings_saving
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
            || strip == self.strip_metadata_on_upload
        {
            return;
        }
        let Some(directory) = self.output_directory.clone() else {
            return;
        };
        let appearance = theme::selected(cx);
        let hotkeys = self.hotkey_bindings.clone();
        let profile = self.output_profile;
        let presets = self.region_presets.clone();
        let upload_task_defaults = self.upload_task_defaults.clone();
        let preferences = self.preferences.clone();
        let output_task_profiles = self.output_task_profiles;
        self.settings_saving = true;
        self.upload_status = "Saving metadata policy…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let settings = app_core::CaptureSettings::for_directory(directory)?
                        .with_theme(appearance)
                        .with_hotkeys(hotkeys)?
                        .with_output_profile(profile)
                        .with_region_presets(presets)?
                        .with_jpeg_quality(jpeg_quality)?
                        .with_export_format(export_format)
                        .with_filename_template(filename_template)?
                        .with_capture_delay(capture_delay_seconds)?
                        .with_upload_task_defaults(upload_task_defaults)?
                        .with_output_task_profiles(output_task_profiles)
                        .with_strip_metadata_on_upload(strip)
                        .with_preferences(preferences);
                    app_core::CaptureSettings::ensure_output_directory(&settings.output_directory)?;
                    settings.save()?;
                    Ok::<_, anyhow::Error>(())
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                if !this.quitting {
                    this.upload_status = match result {
                        Ok(()) => {
                            this.strip_metadata_on_upload = strip;
                            if strip {
                                "Uploads decode saved images to metadata-free PNG. Original files stay unchanged.".into()
                            } else {
                                "Uploads send stored image bytes with their actual format, including existing metadata.".into()
                            }
                        }
                        Err(error) => format!("Metadata policy unchanged: {error:#}"),
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn remove_named_upload_destination(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.page != ControlPage::Settings
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        if !self.upload_named.iter().any(|entry| entry.name() == name) {
            return;
        }
        let name = name.to_string();
        let mut entries = self.upload_named.clone();
        entries.retain(|entry| entry.name() != name);
        self.upload_config_loading = true;
        self.upload_status = format!("Removing named destination {name}…");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let catalog = app_core::UploadDestinationCatalog::from_entries(entries)?;
                    catalog.save()?;
                    Ok::<_, anyhow::Error>(catalog.into_entries())
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting && this.page == ControlPage::Settings {
                    match result {
                        Ok(entries) => {
                            this.upload_named = entries;
                            this.upload_status = format!(
                                "Named destination {name} removed · session destination unchanged"
                            );
                        }
                        Err(error) => {
                            this.upload_status = format!("Named destinations unchanged: {error:#}");
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn export_upload_configuration(&mut self, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading || self.upload_cancel.is_some() {
            return;
        }
        self.close_upload_forms();
        self.upload_config_loading = true;
        self.upload_status = "Choose a destination backup file…".into();
        let directory = self
            .output_directory
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let dialog = cx.prompt_for_new_path(&directory, Some("upload-configuration.json"));
        let current = self.upload_destination.clone();
        let destinations = self.upload_named.clone();
        cx.spawn(async move |this, cx| {
            let chosen = match dialog.await {
                Ok(Ok(path)) => path,
                error => {
                    this.update(cx, |this, cx| {
                        this.upload_config_loading = false;
                        if !this.quitting {
                            this.upload_status = format!(
                                "Destinations unchanged · Export dialog failed: {error:?}"
                            );
                        }
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let Some(mut path) = chosen else {
                this.update(cx, |this, cx| {
                    this.upload_config_loading = false;
                    if !this.quitting {
                        this.upload_status =
                            "Destinations unchanged · Configuration export canceled".into();
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                })
                .ok();
                return;
            };
            if path
                .extension()
                .is_none_or(|extension| extension.is_empty())
            {
                path.set_extension("json");
            }
            let named = destinations.len();
            let has_current = current.is_some();
            let result = cx
                .background_spawn(async move {
                    app_core::UploadConfiguration::new(current, destinations)?.save(&path)?;
                    Ok::<_, anyhow::Error>((path, named, has_current))
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting {
                    this.upload_status = match result {
                        Ok((path, named, has_current)) => format!(
                            "Configuration exported · {named} saved names · current destination {} · secrets were not written · {}",
                            if has_current { "included" } else { "omitted" },
                            path.display()
                        ),
                        Err(error) => format!("Destinations unchanged: {error:#}"),
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn import_upload_configuration(&mut self, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading || self.upload_cancel.is_some() {
            return;
        }
        self.close_upload_forms();
        self.upload_config_loading = true;
        self.upload_status = "Choose a destination backup (JSON, no secrets)".into();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import destination backup (JSON, no secrets)")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            let path = this
                .update(cx, |this, cx| {
                    if this.quitting {
                        this.upload_config_loading = false;
                        this.finish_quit_if_idle(cx);
                        return None;
                    }
                    match selected {
                        Ok(Ok(Some(mut paths))) if paths.len() == 1 => Some(paths.remove(0)),
                        other => {
                            this.upload_config_loading = false;
                            this.upload_status = match other {
                                Ok(Ok(None)) => {
                                    "Destinations unchanged · Configuration import canceled"
                                        .into()
                                }
                                error => format!(
                                    "Destinations unchanged · Configuration import failed: {error:?}"
                                ),
                            };
                            this.finish_quit_if_idle(cx);
                            cx.notify();
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_spawn(async move {
                    let configuration = app_core::UploadConfiguration::load(&path)?;
                    configuration.persist()?;
                    Ok::<_, anyhow::Error>(configuration)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting {
                    match result {
                        Ok(configuration) => {
                            let (current, destinations) = configuration.into_parts();
                            this.clear_upload_links();
                            this.upload_named = destinations;
                            this.upload_destination = current;
                            this.close_upload_forms();
                            this.upload_status = match this.upload_destination.as_ref() {
                                Some(destination) => format!(
                                    "Configuration imported · {} saved names · Destination: {} · Remembered · secrets were not imported",
                                    this.upload_named.len(),
                                    destination.origin()
                                ),
                                None => format!(
                                    "Configuration imported · {} saved names · current destination cleared · secrets were not imported",
                                    this.upload_named.len()
                                ),
                            };
                        }
                        Err(error) => {
                            this.upload_status =
                                format!("Could not import destinations: {error:#}");
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn close_upload_forms(&mut self) {
        self.upload_form_open = false;
        self.upload_form_inputs = None;
        self.storage_form = None;
        self.cloud.cancel_sign_in();
        self.upload_credential_open = false;
        self.upload_credential_inputs = None;
        self.upload_named_open = false;
        self.upload_named_input = None;
    }

    fn use_upload_form(&mut self, cx: &mut Context<Self>) {
        if self.page != ControlPage::Settings
            || !self.upload_form_open
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        let Some(inputs) = &self.upload_form_inputs else {
            return;
        };
        let [url, field, pointer] =
            std::array::from_fn(|index| inputs[index].read(cx).value().to_string());
        let method = self.upload_form_method;
        let pointer = self.upload_form_json.then_some(pointer);
        let allow_http = self.upload_form_allow_http;
        self.upload_config_loading = true;
        self.upload_profile_checked = true;
        self.upload_status = "Checking destination settings…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    app_core::UploadDestination::manual(url, method, field, pointer, allow_http)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting && this.page == ControlPage::Settings && this.upload_form_open {
                    match result {
                        Ok(destination) => {
                            this.upload_status = format!(
                                "Destination: {} · Session only · Manual upload",
                                destination.origin()
                            );
                            this.upload_destination = Some(destination);
                            this.clear_upload_links();
                            this.close_upload_forms();
                        }
                        Err(error) => {
                            this.upload_status = format!("Destination unchanged: {error:#}")
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn save_upload_credential(&mut self, cx: &mut Context<Self>) {
        if !cfg!(target_os = "windows")
            || self.page != ControlPage::Settings
            || !self.upload_credential_open
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        let Some(destination) = self.upload_destination.clone() else {
            return;
        };
        let Some(inputs) = &self.upload_credential_inputs else {
            return;
        };
        let [reference, username, secret] =
            std::array::from_fn(|index| inputs[index].read(cx).value().to_string());
        let authentication = self.upload_credential_auth;
        self.upload_config_loading = true;
        self.upload_status = "Saving Windows credential…".into();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move {
                destination.attach_credential(reference, authentication, username, secret)
            }).await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting && this.page == ControlPage::Settings && this.upload_credential_open {
                    match result {
                        Ok(destination) => {
                            this.upload_status = format!(
                                "Credential saved for {} · Session destination updated · secret stays in Credential Manager",
                                destination.origin()
                            );
                            this.upload_destination = Some(destination);
                            this.clear_upload_links();
                            this.close_upload_forms();
                        }
                        Err(error) => this.upload_status = format!("Credential unchanged: {error:#}"),
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn remove_upload_credential(&mut self, cx: &mut Context<Self>) {
        if !cfg!(target_os = "windows")
            || self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
        {
            return;
        }
        let Some(destination) = self.upload_destination.clone() else {
            return;
        };
        if destination.credential_target().is_none() {
            return;
        }
        self.close_upload_forms();
        self.upload_config_loading = true;
        self.upload_status = "Removing Windows credential…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { destination.detach_credential() })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting && this.page == ControlPage::Settings {
                    match result {
                        Ok(destination) => {
                            this.upload_status = format!(
                                "Credential removed for {} · Session destination is anonymous · Remember to persist",
                                destination.origin()
                            );
                            this.upload_destination = Some(destination);
                            this.clear_upload_links();
                        }
                        Err(error) => {
                            this.upload_status = format!("Credential unchanged: {error:#}");
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn load_upload_destination(&mut self, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading || self.upload_cancel.is_some() {
            return;
        }
        self.upload_config_loading = true;
        self.upload_profile_checked = true;
        self.close_upload_forms();
        self.upload_destination = None;
        self.clear_upload_links();
        self.upload_status = "Choose an upload destination configuration (JSON)".into();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Load HTTP upload destination (JSON, no credentials)")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            let path = this
                .update(cx, |this, cx| {
                    if this.quitting {
                        this.upload_config_loading = false;
                        this.finish_quit_if_idle(cx);
                        return None;
                    }
                    match selected {
                        Ok(Ok(Some(mut paths))) if paths.len() == 1 => Some(paths.remove(0)),
                        other => {
                            this.upload_config_loading = false;
                            this.upload_status = match other {
                                Ok(Ok(None)) => {
                                    "Uploads disabled · Destination selection canceled".into()
                                }
                                error => format!(
                                    "Uploads disabled · Destination selection failed: {error:?}"
                                ),
                            };
                            this.finish_quit_if_idle(cx);
                            cx.notify();
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_spawn(async move {
                    app_core::UploadDestination::load(&path).map_err(|error| format!("{error:#}"))
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting {
                    match result {
                        Ok(destination) => {
                            this.upload_status = format!(
                                "Destination: {} · Session only · Manual upload",
                                destination.origin()
                            );
                            this.upload_destination = Some(destination);
                        }
                        Err(error) => this.upload_status = format!("Uploads disabled: {error}"),
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn import_sharex_destination(&mut self, cx: &mut Context<Self>) {
        if self.quitting || self.upload_config_loading || self.upload_cancel.is_some() {
            return;
        }
        self.close_upload_forms();
        self.upload_config_loading = true;
        self.upload_status = "Choose a ShareX custom uploader (.sxcu, no secrets)".into();
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import ShareX custom uploader (.sxcu, no secrets)")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            let path = this
                .update(cx, |this, cx| {
                    if this.quitting {
                        this.upload_config_loading = false;
                        this.finish_quit_if_idle(cx);
                        return None;
                    }
                    match selected {
                        Ok(Ok(Some(mut paths))) if paths.len() == 1 => Some(paths.remove(0)),
                        other => {
                            this.upload_config_loading = false;
                            this.upload_status = match other {
                                Ok(Ok(None)) => {
                                    "Destination unchanged · ShareX import canceled".into()
                                }
                                error => format!(
                                    "Destination unchanged · ShareX import failed: {error:?}"
                                ),
                            };
                            this.finish_quit_if_idle(cx);
                            cx.notify();
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_spawn(async move {
                    app_core::UploadDestination::from_sharex(&path)
                        .map_err(|error| format!("{error:#}"))
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting {
                    match result {
                        Ok((destination, name)) => {
                            this.clear_upload_links();
                            this.upload_status = match name {
                                Some(name) => format!(
                                    "Destination: {} · ShareX {name} · Session only · Remember to persist",
                                    destination.origin()
                                ),
                                None => format!(
                                    "Destination: {} · ShareX profile · Session only · Remember to persist",
                                    destination.origin()
                                ),
                            };
                            this.upload_destination = Some(destination);
                        }
                        Err(error) => {
                            this.upload_status = format!("Destination unchanged: {error}");
                        }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn export_sharex_destination(&mut self, cx: &mut Context<Self>) {
        if self.quitting
            || self.upload_config_loading
            || self.upload_cancel.is_some()
            || self.upload_destination.is_none()
        {
            return;
        }
        self.close_upload_forms();
        self.upload_config_loading = true;
        self.upload_status = "Choose a ShareX custom uploader file…".into();
        let directory = self
            .output_directory
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let dialog = cx.prompt_for_new_path(&directory, Some("upload-destination.sxcu"));
        let destination = self.upload_destination.clone();
        cx.spawn(async move |this, cx| {
            let chosen = match dialog.await {
                Ok(Ok(path)) => path,
                error => {
                    this.update(cx, |this, cx| {
                        this.upload_config_loading = false;
                        if !this.quitting {
                            this.upload_status = format!(
                                "Destination unchanged · ShareX export dialog failed: {error:?}"
                            );
                        }
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let Some(mut path) = chosen else {
                this.update(cx, |this, cx| {
                    this.upload_config_loading = false;
                    if !this.quitting {
                        this.upload_status =
                            "Destination unchanged · ShareX export canceled".into();
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                })
                .ok();
                return;
            };
            if path
                .extension()
                .is_none_or(|extension| extension.is_empty())
            {
                path.set_extension("sxcu");
            }
            let Some(destination) = destination else {
                this.update(cx, |this, cx| {
                    this.upload_config_loading = false;
                    if !this.quitting {
                        this.upload_status =
                            "Destination unchanged · ShareX export needs a destination".into();
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                })
                .ok();
                return;
            };
            let origin = destination.origin();
            let omitted_credential = destination.credential_reference().is_some();
            let result = cx
                .background_spawn(async move {
                    destination.to_sharex(&path)?;
                    Ok::<_, anyhow::Error>(path)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if !this.quitting {
                    this.upload_status = match result {
                        Ok(path) => format!(
                            "ShareX profile exported · {origin} · {}secrets were not written · {}",
                            if omitted_credential {
                                "credential reference omitted · "
                            } else {
                                ""
                            },
                            path.display()
                        ),
                        Err(error) => format!("Destination unchanged: {error:#}"),
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn hide_upload_history(&mut self, cx: &mut Context<Self>) {
        self.drop_upload_pictures(cx);
        self.upload_history_visible = false;
        self.upload_history_revision = self.upload_history_revision.wrapping_add(1);
        if let Some(cancel) = &self.upload_history_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.upload_history_entries.clear();
        self.upload_history_more = false;
        self.upload_history_status.clear();
    }

    fn drop_upload_pictures(&mut self, cx: &mut Context<Self>) {
        let pictures: Vec<_> =
            self.upload_history_pictures.drain().map(|(_, picture)| picture).collect();
        self.drop_history_images(pictures, cx);
    }

    /// The library may still know the uploaded files; others keep a symbol.
    fn load_upload_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(database) =
            self.history_database.clone().filter(|_| !self.upload_history_entries.is_empty())
        else {
            return;
        };
        let revision = self.upload_history_revision;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.upload_history_cancel = Some(cancel.clone());
        let (ids, names): (Vec<_>, Vec<_>) = self
            .upload_history_entries
            .iter()
            .map(|entry| (entry.id, entry.filename.to_string()))
            .unzip();
        cx.spawn(async move |this, cx| {
            let pictures = cx
                .background_spawn(async move {
                    app_core::load_pictures_by_name(&database, &names, || {
                        cancel.load(std::sync::atomic::Ordering::Relaxed)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.quitting
                    || !this.upload_history_visible
                    || this.upload_history_revision != revision
                {
                    return;
                }
                this.upload_history_cancel = None;
                match pictures {
                    Ok(pictures) => {
                        this.upload_history_pictures = ids
                            .into_iter()
                            .zip(pictures)
                            .filter_map(|(id, picture)| {
                                Some((id, thumbnail_render_image(picture?)))
                            })
                            .collect();
                        cx.notify();
                    }
                    Err(error) => tracing::debug!(%error, "no pictures for the upload history"),
                }
            })
            .ok();
        })
        .detach();
    }

    fn refresh_upload_history(&mut self, before: Option<i64>, cx: &mut Context<Self>) {
        if self.quitting || !self.upload_history_visible || self.upload_history_loading {
            return;
        }
        let Some(database) = self.history_database.clone() else {
            self.upload_history_status = "Upload history storage unavailable".into();
            return;
        };
        self.upload_history_loading = true;
        self.drop_upload_pictures(cx);
        if let Some(cancel) = &self.upload_history_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.upload_history_revision = self.upload_history_revision.wrapping_add(1);
        let revision = self.upload_history_revision;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.upload_history_cancel = Some(cancel.clone());
        self.upload_history_status = "Loading upload history…".into();
        cx.spawn(async move |this,cx| {
            let result = cx.background_spawn(async move { app_core::upload_history_page(&database,before,|| cancel.load(std::sync::atomic::Ordering::Relaxed)).map_err(|error|format!("{error:#}")) }).await;
            this.update(cx, |this,cx| {
                this.upload_history_loading = false; this.upload_history_cancel = None;
                if this.quitting { return; }
                if this.upload_history_visible && revision == this.upload_history_revision {
                    match result {
                        Ok(mut entries) => {
                            this.upload_history_more = entries.len()>20; entries.truncate(20);
                            this.upload_history_status = if entries.is_empty() { "No successful uploads yet" } else { "Successful uploads · Newest first · Remove keeps the file on the server" }.into();
                            this.upload_history_entries = entries;
                            this.load_upload_pictures(cx);
                        }
                        Err(error) => this.upload_history_status = format!("Could not load upload history: {error}"),
                    }
                } else if this.upload_history_visible { this.refresh_upload_history(None,cx); }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn remove_upload_entry(&mut self, id: i64, revision: u64, cx: &mut Context<Self>) {
        if self.quitting
            || self.history_mutating
            || !self.upload_history_visible
            || self.upload_history_loading
            || revision != self.upload_history_revision
            || !self
                .upload_history_entries
                .iter()
                .any(|entry| entry.id == id)
        {
            return;
        }
        let Some(database) = self.history_database.clone() else {
            return;
        };
        self.upload_history_loading = true;
        self.history_mutating = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    app_core::remove_upload_history_entry(&database, id)
                        .map_err(|error| format!("{error:#}"))
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_history_loading = false;
                if this.upload_history_visible {
                    if revision != this.upload_history_revision {
                        this.refresh_upload_history(None, cx);
                    } else {
                        match result {
                            Ok(()) => this.refresh_upload_history(None, cx),
                            Err(error) => {
                                this.upload_history_status =
                                    format!("Could not remove entry: {error}")
                            }
                        }
                    }
                }
                this.finish_history_mutation(false, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn ask_to_delete_upload(&mut self, id: i64, cx: &mut Context<Self>) {
        self.ask_first(
            "Delete from the server",
            "The link stops working for everyone. This cannot be undone.",
            "Delete for good",
            move |this, cx| this.delete_upload(id, cx),
            cx,
        );
    }

    /// Deletes the file at its destination and then its entry.
    fn delete_upload(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.quitting || self.upload_deleting.is_some() || !self.upload_history_visible {
            return;
        }
        let Some(entry) = self.upload_history_entries.iter().find(|entry| entry.id == id) else {
            return;
        };
        let (Some(remote), Some(database)) = (entry.remote.clone(), self.history_database.clone())
        else {
            return;
        };
        let destination = self
            .upload_destination
            .iter()
            .chain(self.upload_named.iter().map(|named| named.profile()))
            .find(|destination| destination.can_delete(&entry.origin, &entry.url, &remote))
            .cloned();
        let Some(destination) = destination else {
            self.upload_history_status =
                "Not deleted · Choose the destination of this file first".into();
            cx.notify();
            return;
        };
        self.upload_deleting = Some(id);
        self.upload_history_status = "Deleting from the server…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let found = destination.delete_remote(&remote)?;
                    // Another account does not see the file either, so the entry stays then.
                    if found {
                        app_core::remove_upload_history_entry(&database, id)?;
                    }
                    anyhow::Ok(found)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_deleting = None;
                match result {
                    Ok(true) => {
                        this.upload_history_entries.retain(|entry| entry.id != id);
                        this.upload_history_status = "Deleted from the server".into();
                    }
                    Ok(false) => {
                        this.upload_history_status =
                            "This account has no such file · It may be deleted already".into();
                    }
                    Err(error) => {
                        this.upload_history_status = format!("Not deleted: {error:#}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Where a finished upload puts its link, if the user wants that.
    fn link_clipboard(&self) -> Option<LinkClipboard> {
        self.preferences.copy_upload_link.then(|| LinkClipboard {
            clipboard: self.clipboard.clone(),
            format: self.preferences.link_format,
            own: self.preferences.own_link_format.clone(),
        })
    }

    /// The tray has no status line, so a refusal opens the window that explains it.
    fn upload_latest_from_tray(&mut self, cx: &mut Context<Self>) {
        if self.upload_destination.is_none() {
            self.upload_status = "Not uploaded · Set up a destination first".into();
            self.show_control(cx);
        } else if self.last_saved.is_none() && self.last_capture.is_none() {
            self.upload_status = "Not uploaded · No screenshot since the app started".into();
            self.show_control(cx);
        } else {
            self.start_upload(cx);
        }
        cx.notify();
    }

    fn start_upload(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.last_saved.clone() {
            self.begin_upload(UploadSource::Image(path), cx);
        } else if let Some(shot) = self.last_capture.clone() {
            self.begin_pixel_upload(self.upload_destination.clone(), shot, false, cx);
        }
    }

    fn begin_pixel_upload(
        &mut self,
        destination: Option<app_core::UploadDestination>,
        shot: CapturedImage,
        from_editor: bool,
        cx: &mut Context<Self>,
    ) {
        if self.quitting
            || self.upload_cancel.is_some()
            || self.upload_config_loading
            || self.saving
            || self.copying
            || self.history_mutating
            || self.capture_delay.is_some()
        {
            return;
        }
        if !from_editor && (self.capturing || self.editor.is_some() || self.editor_closing) {
            return;
        }
        let Some(destination) = destination else {
            return;
        };
        // The window is not part of it: these pixels may come from somewhere else by now.
        let details = app_core::NameDetails {
            width: shot.width,
            height: shot.height,
            ..Default::default()
        };
        let stem = self.naming().stem(details).unwrap_or_else(|_| "screenshot".into());
        let sent_name = self.preferences.upload_name.stem(|| stem.clone());
        let filename = format!("{stem}.png");
        let cancel = app_core::UploadCancellation::default();
        self.upload_cancel = Some(cancel.clone());
        self.upload_generation = self.upload_generation.wrapping_add(1);
        self.upload_cancel_requested = false;
        self.upload_probe = false;
        self.upload_other = from_editor;
        self.card_uploads.start(
            (!from_editor)
                .then(|| upload_source::UploadTarget::Pixels(Arc::downgrade(&shot.pixels))),
        );
        let generation = self.upload_generation;
        let (reporter, mut progress) = app_core::upload_progress_channel();
        self.clear_upload_links();
        self.upload_status = format!(
            "Uploading {filename} via {} to {}…",
            destination.request_method(),
            destination.origin()
        );
        let database = self.history_database.clone();
        let link_clipboard = self.link_clipboard();
        let progress_filename = filename.clone();
        let history_name = filename.clone();
        cx.spawn(async move |this, cx| {
            while let Some(progress) = progress.next().await {
                if this
                    .update(cx, |this, cx| {
                        if this.quitting
                            || this.upload_generation != generation
                            || this.upload_cancel.is_none()
                            || this.upload_cancel_requested
                        {
                            return false;
                        }
                        this.card_uploads.progress(progress);
                        this.upload_status = if progress.prepared == progress.total {
                            format!(
                                "{progress_filename} · PNG data prepared · Awaiting server response"
                            )
                        } else {
                            format!(
                                "{progress_filename} · Sent: {} of {}",
                                workspace::file_size(progress.prepared),
                                workspace::file_size(progress.total)
                            )
                        };
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let png = shot.png_bytes().map_err(|error| format!("{error:#}"))?;
                    app_core::upload_png_bytes_with_progress(
                        &destination,
                        png,
                        sent_name,
                        cancel,
                        Some(reporter),
                    )
                    .map(|outcome| {
                        let copied = copy_link(
                            link_clipboard,
                            &outcome.url,
                            std::path::Path::new(&history_name),
                        );
                        let history_error = database
                            .as_ref()
                            .map(|database| {
                                app_core::record_uploaded_png(
                                    database,
                                    std::path::Path::new(&history_name),
                                    &destination.origin(),
                                    &outcome.url,
                                    outcome.remote.as_deref(),
                                )
                            })
                            .transpose()
                            .err()
                            .map(|error| format!("{error:#}"));
                        (outcome, history_error, copied)
                    })
                    .map_err(|error| format!("{error:#}"))
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_cancel = None;
                this.upload_probe = false;
                // Canceling is a decision, not a failure.
                let failure = result.as_ref().err().filter(|_| !this.upload_cancel_requested);
                this.card_uploads.end(failure.map(String::as_str));
                this.tray_upload_ended(result.is_ok(), cx);
                if !this.quitting {
                    match result {
                        Ok((outcome, history_error, copied)) => {
                            this.upload_status = format!("Uploaded {filename} · {copied}");
                            this.upload_url = Some(outcome.url);
                            this.upload_thumbnail = outcome.thumbnail;
                            this.upload_deletion = outcome.deletion;
                            if let Some(error) = history_error {
                                this.upload_status
                                    .push_str(&format!(" · History not saved: {error}"));
                            }
                            if this.upload_history_loading {
                                this.upload_history_revision =
                                    this.upload_history_revision.wrapping_add(1);
                                if let Some(cancel) = &this.upload_history_cancel {
                                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                            } else {
                                this.refresh_upload_history(None, cx);
                            }
                        }
                        Err(error) => {
                            this.upload_status = format!("No upload link: {error}");
                        }
                    }
                }
                this.follow_up_upload(false, cx);
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Uploads one chosen file; choosing it is the explicit request.
    fn upload_file(&mut self, cx: &mut Context<Self>) {
        if self.image_input_busy()
            || self.upload_cancel.is_some()
            || self.upload_config_loading
            || self.upload_destination.is_none()
        {
            return;
        }
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Upload one file to the current destination")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            this.update(cx, |this, cx| {
                if let Ok(Ok(Some(mut paths))) = selected
                    && paths.len() == 1
                    && let Some(path) = paths.pop()
                {
                    this.begin_upload(UploadSource::File(path), cx);
                } else {
                    this.upload_status = "No file chosen. Nothing uploaded.".into();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Packs one chosen folder into a ZIP file and uploads that.
    fn upload_folder(&mut self, cx: &mut Context<Self>) {
        if self.image_input_busy()
            || self.upload_cancel.is_some()
            || self.upload_config_loading
            || self.upload_destination.is_none()
        {
            return;
        }
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Upload a folder as one ZIP file")),
        });
        cx.spawn(async move |this, cx| {
            let selected = dialog.await;
            this.update(cx, |this, cx| {
                if let Ok(Ok(Some(mut paths))) = selected
                    && let Some(path) = paths.pop()
                {
                    this.begin_upload(UploadSource::Folder(path), cx);
                } else {
                    this.upload_status = "No folder chosen. Nothing uploaded.".into();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_destination_probe(&mut self, cx: &mut Context<Self>) {
        self.begin_upload(UploadSource::Test, cx);
    }

    fn upload_history_image(&mut self, id: i64, revision: u64, cx: &mut Context<Self>) {
        if !self.history_visible || self.history_loading || revision != self.history_revision {
            return;
        }
        let Some(path) = self
            .history_entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.path.clone())
        else {
            return;
        };
        self.begin_upload(UploadSource::Image(path), cx);
        self.upload_other = true;
    }

    /// Sends what is copied right now: one file, a picture or text.
    fn upload_clipboard(&mut self, cx: &mut Context<Self>) {
        if self.upload_destination.is_none() {
            self.upload_status = "Not uploaded · Set up a destination first".into();
            self.show_control(cx);
            cx.notify();
            return;
        }
        self.begin_upload(UploadSource::Clipboard, cx);
        #[cfg(target_os = "windows")]
        if self.upload_cancel.is_some() {
            self.show_upload_start(None, cx);
        }
    }

    fn begin_upload(&mut self, source: UploadSource, cx: &mut Context<Self>) {
        self.begin_upload_to(self.upload_destination.clone(), source, cx);
    }

    fn begin_upload_to(
        &mut self,
        destination: Option<app_core::UploadDestination>,
        source: UploadSource,
        cx: &mut Context<Self>,
    ) {
        if self.quitting
            || self.upload_cancel.is_some()
            || self.upload_config_loading
            || self.saving
            || self.capturing
            || self.copying
            || self.history_mutating
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
        {
            return;
        }
        let Some(destination) = destination else {
            return;
        };
        let probe = matches!(source, UploadSource::Test);
        let strip = !probe && self.strip_metadata_on_upload;
        let name = self.preferences.upload_name;
        let cancel = app_core::UploadCancellation::default();
        self.upload_cancel = Some(cancel.clone());
        self.upload_generation = self.upload_generation.wrapping_add(1);
        self.upload_cancel_requested = false;
        self.upload_probe = probe;
        let generation = self.upload_generation;
        let (reporter, mut progress) = app_core::upload_progress_channel();
        let filename = source.name();
        self.upload_other = !matches!(source, UploadSource::Test | UploadSource::Image(_));
        self.card_uploads.start(match &source {
            UploadSource::Image(path) | UploadSource::File(path) => {
                Some(upload_source::UploadTarget::File(path.clone()))
            }
            #[cfg(target_os = "windows")]
            UploadSource::Any(path) => Some(upload_source::UploadTarget::File(path.clone())),
            UploadSource::Test | UploadSource::Clipboard | UploadSource::Folder(_) => None,
        });
        if probe {
            self.upload_status = format!(
                "Testing destination via {} to {}…",
                destination.request_method(),
                destination.origin()
            );
        } else {
            self.clear_upload_links();
            self.upload_status = if matches!(source, UploadSource::Folder(_)) {
                format!("Packing {filename} for {}…", destination.origin())
            } else if strip {
                format!(
                    "Uploading {filename} without metadata via {} to {}…",
                    destination.request_method(),
                    destination.origin()
                )
            } else {
                format!(
                    "Uploading {filename} via {} to {}…",
                    destination.request_method(),
                    destination.origin()
                )
            };
        }
        let database = if probe {
            None
        } else {
            self.history_database.clone()
        };
        let link_clipboard = self.link_clipboard();
        let progress_filename = filename.clone();
        cx.spawn(async move |this, cx| {
            while let Some(progress) = progress.next().await {
                if this
                    .update(cx, |this, cx| {
                        if this.quitting
                            || this.upload_generation != generation
                            || this.upload_cancel.is_none()
                            || this.upload_cancel_requested
                        {
                            return false;
                        }
                        this.card_uploads.progress(progress);
                        this.upload_status = if progress.prepared == progress.total {
                            format!(
                                "{progress_filename} · Data prepared · Awaiting server response"
                            )
                        } else {
                            format!(
                                "{progress_filename} · Sent: {} of {}",
                                workspace::file_size(progress.prepared),
                                workspace::file_size(progress.total)
                            )
                        };
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let (outcome, name) =
                        upload_source::send(source, &destination, strip, name, cancel, reporter)
                            .map_err(|error| format!("{error:#}"))?;
                    if probe {
                        return Ok::<_, String>((outcome, None, String::new()));
                    }
                    let copied = copy_link(link_clipboard, &outcome.url, &name);
                    let history_error = database
                        .as_ref()
                        .map(|database| {
                            app_core::record_uploaded_png(
                                database,
                                &name,
                                &destination.origin(),
                                &outcome.url,
                                outcome.remote.as_deref(),
                            )
                        })
                        .transpose()
                        .err()
                        .map(|error| format!("{error:#}"));
                    Ok((outcome, history_error, copied))
                })
                .await;
            this.update(cx, |this, cx| {
                let probe = this.upload_probe;
                this.upload_cancel = None;
                this.upload_probe = false;
                // Canceling is a decision, not a failure.
                let failure = result.as_ref().err().filter(|_| !this.upload_cancel_requested);
                this.card_uploads.end(failure.map(String::as_str));
                this.tray_upload_ended(result.is_ok(), cx);
                if !this.quitting {
                    match result {
                        Ok((outcome, history_error, copied)) => {
                            if probe {
                                this.upload_status = format!(
                                    "Destination responded · {} · the server may keep this 1×1 test image · Clipboard unchanged",
                                    outcome.url
                                );
                            } else {
                                this.upload_status = format!("Uploaded {filename} · {copied}");
                            }
                            this.upload_url = Some(outcome.url);
                            this.upload_thumbnail = outcome.thumbnail;
                            this.upload_deletion = outcome.deletion;
                            if !probe {
                                if let Some(error) = history_error {
                                    this.upload_status
                                        .push_str(&format!(" · History not saved: {error}"));
                                }
                                if this.upload_history_loading {
                                    this.upload_history_revision =
                                        this.upload_history_revision.wrapping_add(1);
                                    if let Some(cancel) = &this.upload_history_cancel {
                                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                                    }
                                } else {
                                    this.refresh_upload_history(None, cx);
                                }
                            }
                        }
                        Err(error) => {
                            this.upload_status = if probe {
                                format!("Destination unchanged: {error}")
                            } else {
                                format!("No upload link: {error}")
                            }
                        }
                    }
                }
                this.follow_up_upload(probe, cx);
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn cancel_upload(&mut self, cx: &mut Context<Self>) {
        self.cancel_sign_in();
        if let Some(cancel) = &self.upload_cancel {
            self.upload_cancel_requested = true;
            cancel.cancel();
            // Whoever cancels one of several files wants to stop them all.
            #[cfg(target_os = "windows")]
            self.requested_uploads.clear();
            self.upload_status = if self.upload_probe {
                "Canceling test… The server may already have received the file.".into()
            } else {
                "Canceling upload… The server may already have received the file.".into()
            };
            cx.notify();
        }
    }

    fn save_capture_as(&mut self, cx: &mut Context<Self>) {
        let jpeg_quality = self.jpeg_quality;
        let export_format = self.export_format;
        if self.capture_delay.is_some() {
            return;
        }
        if self.capturing
            || self.copying
            || self.saving
            || self.settings_saving
            || self.quitting
            || self.editor.is_some()
            || self.editor_closing
            || self.preview_active
            || self.switching_graphics
        {
            return;
        }
        let size = match self.export_size {
            app_core::ExportSize::Exact(_, _) => {
                let width = self
                    .export_dimension_input
                    .as_ref()
                    .and_then(|input| input.read(cx).value().parse::<u32>().ok());
                let height = self
                    .export_height_input
                    .as_ref()
                    .and_then(|input| input.read(cx).value().parse::<u32>().ok());
                let (Some(width), Some(height)) = (
                    width.filter(|value| *value > 0),
                    height.filter(|value| *value > 0),
                ) else {
                    self.save_status =
                        "Image not saved: enter positive whole-pixel export width and height."
                            .into();
                    cx.notify();
                    return;
                };
                app_core::ExportSize::Exact(width, height)
            }
            app_core::ExportSize::Width(_) | app_core::ExportSize::Height(_) => {
                let height = matches!(self.export_size, app_core::ExportSize::Height(_));
                let value = self
                    .export_dimension_input
                    .as_ref()
                    .and_then(|input| input.read(cx).value().parse::<u32>().ok());
                let Some(value) = value.filter(|value| *value > 0) else {
                    self.save_status = format!(
                        "Image not saved: enter a positive whole-pixel export {}.",
                        if height { "height" } else { "width" }
                    );
                    cx.notify();
                    return;
                };
                if height {
                    app_core::ExportSize::Height(value)
                } else {
                    app_core::ExportSize::Width(value)
                }
            }
            size => size,
        };
        if let Err(error) = size.validate() {
            self.save_status = format!("Image not saved: {error}");
            cx.notify();
            return;
        }
        self.export_size = size;
        let shot = self.last_capture.clone();
        if let Some(shot) = &shot
            && let Err(error) = size.dimensions(shot.pixels.width(), shot.pixels.height())
        {
            self.save_status = format!("Image not saved: {error}");
            cx.notify();
            return;
        }
        let Some(source) = shot
            .as_ref()
            .map(|shot| shot.png_path.clone())
            .or_else(|| self.last_saved.clone())
        else {
            return;
        };
        let directory = self.output_directory.clone().unwrap_or_else(|| {
            source
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .to_path_buf()
        });
        let failed_saves = self.failed_capture_saves.clone();
        let generation = self.capture_generation;
        let suggested_name = if failed_saves.is_empty() {
            format!("Screenshot.{}", export_format.extension())
        } else {
            self.save_status = format!(
                "{} unsaved screenshot(s): PNG at Original size retries all in the chosen folder; other formats export the latest only.",
                failed_saves.len()
            );
            format!(
                "Unsaved-{}-shotlet.{}",
                failed_saves.len(),
                export_format.extension()
            )
        };
        let dialog = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        let history_database = self.history_database.clone();
        self.saving = true;
        cx.spawn(async move |this, cx| {
            let chosen = match dialog.await {
                Ok(Ok(path)) => path,
                error => {
                    this.update(cx, |this, cx| {
                        this.saving = false;
                        this.save_status = format!("Save dialog failed: {error:?}");
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    }).ok();
                    return;
                }
            };
            let Some(mut path) = chosen else {
                this.update(cx, |this, cx| { this.saving = false; this.finish_quit_if_idle(cx); cx.notify(); }).ok();
                return;
            };
            if path.extension().is_none_or(|extension| extension.is_empty()) { path.set_extension(export_format.extension()); }
            if !failed_saves.is_empty() && size == app_core::ExportSize::Original
                && app_core::ImageExportFormat::from_path(&path).ok() == Some(app_core::ImageExportFormat::Png) {
                this.update(cx, |this, cx| {
                    this.saving = false;
                    if this.capture_generation != generation || this.quitting {
                        this.finish_quit_if_idle(cx);
                        return;
                    }
                    let mut failed_saves = failed_saves;
                    let last = failed_saves.len() - 1;
                    let directory = path.parent().unwrap_or(std::path::Path::new("."));
                    for (index, capture) in failed_saves.iter_mut().enumerate() {
                        capture.png_path = if index == last { path.clone() } else {
                            capture.png_path.file_name().map(|name| directory.join(name))
                                .unwrap_or_else(|| directory.join(format!("Unsaved-{}.png", index + 1)))
                        };
                    }
                    this.output_captures_with_names(failed_saves, false, true, cx);
                }).ok();
                return;
            }
            let result = cx.background_spawn(async move {
                let result = (|| -> anyhow::Result<_> {
                    let format = app_core::ImageExportFormat::from_path(&path)?;
                    if format == app_core::ImageExportFormat::Png && size == app_core::ExportSize::Original {
                        let database = history_database.as_ref().context("History storage is unavailable; PNG was not saved")?;
                        let report = if let Some(shot) = shot.as_ref() {
                            app_core::save_capture_with_history(database, shot, &path, || false)?
                        } else {
                            if app_core::inspect_saved_image(&source)?.format == app_core::ImageExportFormat::Png {
                                app_core::copy_saved_png_with_history(database, &source, &path, || false)?
                            } else {
                                app_core::save_saved_image_with_history_policy(database, &source, &path, app_core::CaptureFormatPolicy::Png, || false)?
                            }
                        };
                        Ok((report.path, format, report.warning))
                    } else {
                        let format = if let Some(shot) = shot { shot.save_image_as(&path, jpeg_quality, size)? } else { if app_core::inspect_saved_image(&source)?.format == app_core::ImageExportFormat::Png { app_core::export_saved_png_as(&source, &path, jpeg_quality, size)? } else { app_core::export_saved_image_as(&source, &path, jpeg_quality, size)? } };
                        Ok((path, format, None))
                    }
                })();
                result.map_err(|error| match error.downcast_ref::<app_core::CaptureError>() {
                    Some(app_core::CaptureError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists =>
                        "The file already exists. Choose a new name; existing files are never overwritten.".to_owned(),
                    _ if error.downcast_ref::<std::io::Error>().is_some_and(|error|error.kind()==std::io::ErrorKind::AlreadyExists) =>
                        "The file already exists. Choose a new name; existing files are never overwritten.".to_owned(),
                    _ => format!("{error:#}"),
                })
            }).await;
            this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok((path, format, history_error)) => {
                        this.save_status = format!("{} saved: {}", format.label(), path.display());
                        if format == app_core::ImageExportFormat::Png && size == app_core::ExportSize::Original {
                            this.last_saved = Some(path);
                            this.last_capture = None;
                        } else {
                            this.save_status.push_str(" · Exported a copy; current image and library unchanged");
                            if size != app_core::ExportSize::Original { this.save_status.push_str(&format!(" · Size {}", size.label())); }
                        }
                        if let Some(error) = history_error {
                            this.history_status = format!("PNG saved, but history was not updated: {error}");
                            this.save_status.push_str(" · History update failed");
                        } else if this.history_visible && format == app_core::ImageExportFormat::Png && size == app_core::ExportSize::Original { this.refresh_history(None, cx); }
                    }
                    Err(error) => {
                        this.abort_quit(cx);
                        this.save_status = format!("Image not saved: {error}");
                        this.restore_control(cx);
                        if this.resident && this.control.is_none() { this.show_control(cx); }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn copy_and_save(&mut self, saves: Vec<CapturedImage>, cx: &mut Context<Self>) {
        self.output_captures(saves, true, cx);
    }

    fn finish_quick_capture(
        &mut self,
        shots: Vec<CapturedImage>,
        render: Arc<gpui::RenderImage>,
        profile: CaptureOutputProfile,
        cx: &mut Context<Self>,
    ) {
        let Some(shot) = shots.last().cloned() else {
            return;
        };
        if profile.requires_single_image() && shots.len() != 1 {
            self.capture_status =
                "Choose one display or window for Copy only or Annotate first.".into();
            cx.notify();
            return;
        }
        if profile == CaptureOutputProfile::AnnotateFirst {
            self.show_prepared_editor(shot, render, EditorOrigin::Capture(profile), cx);
            if self.editor.is_none() {
                self.show_control(cx);
            }
            self.finish_quit_if_idle(cx);
            cx.notify();
            return;
        }
        self.discard_failed_capture_saves();
        self.replace_last_render(render, cx);
        self.history_focus = None;
        self.library_grid.scroll_to_top();
        self.last_saved = None;
        self.last_capture = Some(shot);
        if !profile.saves() {
            self.save_status = "Not saved · Image is kept in memory".into();
            self.expire_last_capture(cx);
        }
        if !profile.copies() {
            self.clipboard_status = "Clipboard unchanged (Save only)".into();
        }
        self.expect_follow_up(profile, shots.len());
        self.output_captures(
            if profile.saves() { shots } else { Vec::new() },
            profile.copies(),
            cx,
        );
    }

    /// Annotate first continues in the editor, which applies the style with its own result.
    fn style_for(&self, profile: CaptureOutputProfile) -> app_core::ImageStyle {
        let style = self.capture_style();
        app_core::ImageStyle {
            automatic: style.automatic && profile != CaptureOutputProfile::AnnotateFirst,
            ..style
        }
    }

    fn save_selection(
        &mut self,
        source: CapturedImage,
        region: app_core::PixelRegion,
        profile: CaptureOutputProfile,
        cx: &mut Context<Self>,
    ) {
        if self.capturing || self.output_blocks_capture() || self.quitting {
            return;
        }
        let remembered = app_core::RememberedRegion::from_snapshot(&source, region).ok();
        self.note_selection(&source, region);
        self.close_overlays(cx);
        self.begin_capturing(cx);
        self.capture_display_generation = Some(self.topology_generation);
        let cancel = self.native_capture_cancel.as_ref().unwrap().clone();
        let generation = self.capture_generation;
        #[cfg(test)]
        let topology_after_prepare =
            std::mem::take(&mut self.test_selection_topology_after_prepare);
        self.capture_status = "Preparing selection…".into();
        let style = self.style_for(profile);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move {
                cancel.check()?;
                let shot = automatic_style(app_core::crop_snapshot(&source, region)?, style);
                cancel.check()?;
                let render = if profile == CaptureOutputProfile::AnnotateFirst {
                    render_frame(&shot)
                } else {
                    render_thumbnail(&shot)
                };
                anyhow::Ok((shot, render))
            }).await;
            this.update(cx, |this, cx| {
                if this.capture_generation != generation { return; }
                #[cfg(test)]
                if topology_after_prepare {
                    assert!(result.is_ok(), "topology fixture must reach completed crop/render");
                    this.invalidate_capture_topology(cx);
                }
                let result = result.and_then(|value| {
                    this.native_capture_cancel.as_ref().unwrap().check()?;
                    Ok(value)
                });
                this.finish_capturing(cx);
                if this.quitting { this.finish_quit_if_idle(cx); return; }
                match result {
                    Ok((shot, render)) => {
                        this.remember_region(remembered, cx);
                        tracing::info!(width = shot.width, height = shot.height, path = %shot.png_path.display(), "selection prepared");
                        this.capture_status = format!("Selection {}×{}  {}", shot.width, shot.height, shot.png_path.display());
                        this.finish_quick_capture(vec![shot], render, profile, cx);
                    }
                    Err(error) => {
                        tracing::error!(%error, "selection failed");
                        this.capture_status = format!("Selection failed: {error:#}");
                        this.restore_control(cx);
                        if this.control.is_none() { this.show_control(cx); }
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            }).ok();
        }).detach();
    }

    fn start_capture(&mut self, jobs: Vec<CaptureJob>, cx: &mut Context<Self>) {
        self.start_capture_with_preview(jobs, false, None, cx);
    }

    fn start_capture_task(&mut self, task: usize, jobs: Vec<CaptureJob>, cx: &mut Context<Self>) {
        self.start_capture_with_preview(jobs, false, Some(task), cx);
    }

    fn start_capture_with_preview(
        &mut self,
        jobs: Vec<CaptureJob>,
        preview: bool,
        task: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.start_capture_with_profile(jobs, preview, self.output_profile_for_task(task), cx);
    }

    fn start_capture_with_profile(
        &mut self,
        jobs: Vec<CaptureJob>,
        preview: bool,
        profile: CaptureOutputProfile,
        cx: &mut Context<Self>,
    ) {
        self.start_capture_work(jobs, preview, profile, None, cx);
    }

    fn finish_capture_work(&mut self, completion: CaptureCompletion, cx: &mut Context<Self>) {
        let CaptureCompletion {
            result,
            outlines,
            preview,
            profile,
            preset_region,
            repeating_region,
        } = completion;
        let screen_tool = self.screen_tool.take();
        let result = result.and_then(|value| {
            if let Some(cancellation) = &self.native_capture_cancel {
                cancellation.check()?;
            }
            let area = match &preset_region {
                Some(region) => Some(region.area_on(&value.0)?),
                None => None,
            };
            Ok((value, area))
        });
        self.finish_capturing(cx);
        if self.quitting {
            self.finish_quit_if_idle(cx);
            return;
        }
        if !preview || result.is_err() {
            self.restore_control(cx);
        }
        match result {
            Ok(((shots, renders), area)) => {
                if let Some(shot) = shots.last().cloned() {
                    self.capture_status = format!(
                        "{}×{}  {} ms  {}",
                        shot.width,
                        shot.height,
                        shot.elapsed_ms,
                        shot.png_path.display()
                    );
                    if preview {
                        let setup = SelectionSetup {
                            tool: screen_tool,
                            color_format: self.preferences.color_format,
                            profile,
                            area,
                        };
                        self.show_overlays(OverlayMode::Fullscreen, &shots, &renders, setup, cx);
                        #[cfg(target_os = "windows")]
                        if screen_tool == Some(tools::ScreenTool::Areas) {
                            self.share_area_pick(cx);
                        }
                        match outlines {
                            Some(windows) => self.set_pick_targets(windows, None, cx),
                            None => self.load_pick_targets(cx),
                        }
                    } else if let Some(render) = renders.get(&shot.png_path).cloned() {
                        self.finish_quick_capture(shots, render, profile, cx);
                    }
                } else {
                    self.capture_status = "no capture produced".into();
                    self.restore_control(cx);
                }
            }
            Err(error) => {
                if repeating_region {
                    self.show_page(ControlPage::History, cx);
                }
                if repeating_region
                    && matches!(
                        &error,
                        app_core::CaptureError::StaleRegion
                            | app_core::CaptureError::DisplayNotFound(_)
                    )
                {
                    self.set_last_region(None);
                }
                tracing::error!(%error, "capture failed");
                self.capture_status = format!("capture failed: {error}");
                if self.resident && self.control.is_none() {
                    self.show_control(cx);
                }
            }
        }
        // Preview/editor/output state is now final; restoring an existing control also fulfills Show.
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    fn start_capture_work(
        &mut self,
        jobs: Vec<CaptureJob>,
        preview: bool,
        profile: CaptureOutputProfile,
        focused_display: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_some() || self.editor_closing {
            return;
        }
        if self.capture_delay.is_some() {
            return;
        }
        if self.settings_loading || self.settings_saving || self.output_directory.is_none() {
            return;
        }
        if self.capturing
            || self.quitting
            || self.switching_graphics
            || self.capture_waits_for_output(cx)
        {
            return;
        }
        if jobs.is_empty() && focused_display.is_none() {
            return;
        }
        self.capture_origin = match jobs.as_slice() {
            [CaptureJob::Window(id)] => CaptureOrigin::Window(id.clone()),
            [CaptureJob::ForegroundWindow { window_id, .. }] => {
                CaptureOrigin::Window(window_id.clone())
            }
            // The window in front stands for the display behind it.
            #[cfg(target_os = "windows")]
            _ => match app_core::foreground_window_capture() {
                Ok(CaptureJob::ForegroundWindow { window_id, .. }) => {
                    CaptureOrigin::Window(window_id)
                }
                _ => CaptureOrigin::Unknown,
            },
            #[cfg(not(target_os = "windows"))]
            _ => CaptureOrigin::Unknown,
        };
        // The editor needs the full image and a graphical UI.
        let edits_result = !preview
            && profile == CaptureOutputProfile::AnnotateFirst;
        if !preview
            && profile.requires_single_image()
            && focused_display.is_none()
            && jobs.len() != 1
        {
            self.capture_status =
                "Choose one display or window for Copy only or Annotate first.".into();
            cx.notify();
            return;
        }
        if edits_result && !self.graphics {
            self.attach_ui(UiRequest::Capture(jobs, profile, focused_display), cx);
            return;
        }
        // A new capture replaces the preview; keep the control window hidden.
        self.edit_selection = false;
        let (preset_region, repeating_region) = self
            .preset_region
            .take()
            .filter(|_| preview)
            .map_or((None, false), |(region, repeating)| (Some(region), repeating));
        self.preview_active = false;
        self.close_overlays(cx);
        if self.live_overlay_count(cx) > 0 {
            self.preview_active = true;
            self.capture_status = "Capture stopped: could not hide the previous overlay".into();
            cx.notify();
            return;
        }
        self.admit_shortcut_task();
        self.begin_capturing(cx);
        self.capture_display_generation = Some(self.topology_generation);
        self.capture_status = format!("capturing {} job(s)…", jobs.len());
        cx.notify();

        let cancellation = self
            .native_capture_cancel
            .as_ref()
            .expect("capture admission owns a fresh token")
            .clone();
        let backend = self
            .with_pointer_choice(self.backend.clone())
            .with_cancellation(cancellation.clone());
        let style = self.capture_style();
        let style = app_core::ImageStyle {
            // The editor and the selection need the plain pixels.
            automatic: !preview && !edits_result && style.automatic,
            ..style
        };
        let shadow = cfg!(target_os = "windows")
            && !preview
            && !edits_result
            && !style.automatic
            && self.preferences.window_shadow;
        let control = self.control;
        #[cfg(target_os = "linux")]
        let native_context = native_capture_context(cx);
        #[cfg(all(test, target_os = "windows"))]
        let probe = cx.try_global::<RegionLatencyProbe>().cloned();
        #[cfg(target_os = "windows")]
        let mut hidden_windows: Vec<_> = self
            .overlays
            .iter()
            .filter_map(|handle| handle.read(cx).ok().and_then(|overlay| overlay.native))
            .collect();
        #[cfg(target_os = "windows")]
        hidden_windows.extend(self.hide_message(cx));
        // Pixels from before are only good if nothing had to be hidden and no display changed.
        #[cfg(target_os = "windows")]
        let early = self.early_frames.take().filter(|early| {
            preview
                && control.is_none()
                && hidden_windows.is_empty()
                && early.topology == self.topology_generation
        });
        cx.spawn(async move |this, cx| {
            // Defer until the button/action has released its borrow of the control window.
            let hidden = if let Some(control) = control {
                control
                    .update(cx, |_, window, _| {
                        #[cfg(target_os = "windows")]
                        {
                            let native = native_window(window)?;
                            native
                                .request_visible(false)
                                .map_err(|error| error.to_string())?;
                            Ok(native)
                        }
                        #[cfg(target_os = "linux")]
                        {
                            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                            if native_context.wayland_session {
                                window.minimize_window();
                                Ok::<_, String>(None)
                            } else {
                                match HasWindowHandle::window_handle(window)
                                    .map(|handle| handle.as_raw())
                                {
                                    Ok(RawWindowHandle::Xlib(handle)) => {
                                        u32::try_from(handle.window)
                                            .map(Some)
                                            .map_err(|_| "Invalid X11 control window".into())
                                    }
                                    Ok(RawWindowHandle::Xcb(handle)) => {
                                        Ok(Some(handle.window.get()))
                                    }
                                    _ => Err("Native X11 control identity is unavailable".into()),
                                }
                            }
                        }
                        #[cfg(target_os = "macos")]
                        {
                            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                            match HasWindowHandle::window_handle(window)
                                .map(|handle| handle.as_raw())
                            {
                                Ok(RawWindowHandle::AppKit(handle)) => {
                                    unsafe { app_core::hide_macos_capture_view(handle.ns_view) }
                                        .map_err(|error| error.to_string())
                                }
                                _ => Err("Native AppKit control identity is unavailable".into()),
                            }
                        }
                        #[cfg(not(any(
                            target_os = "windows",
                            target_os = "linux",
                            target_os = "macos"
                        )))]
                        {
                            window.minimize_window();
                            Ok::<(), String>(())
                        }
                    })
                    .map_err(|error| error.to_string())
                    .and_then(|result| result)
                    .map(Some)
            } else {
                Ok(None)
            };
            let _hidden_control = match hidden {
                Ok(control) => control,
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.finish_capturing(cx);
                        if this.quitting {
                            this.finish_quit_if_idle(cx);
                            return;
                        }
                        this.capture_status = format!("could not hide control window: {error}");
                        this.restore_control(cx);
                        this.finish_quit_if_idle(cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            #[cfg(target_os = "windows")]
            hidden_windows.extend(_hidden_control);
            // shortcut: additional targets need a native visibility implementation before acceptance.
            #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            let result = cx
                .background_spawn(async move {
                    #[cfg(all(test, target_os = "windows"))]
                    if let Some(probe) = &probe {
                        probe.mark("worker_started");
                    }
                    #[cfg(target_os = "windows")]
                    let early = match early {
                        Some(mut early) => match early.frames.take() {
                            Some(frames) => frames.await.ok().filter(|(shots, _)| {
                                shots.len() == jobs.len()
                                    && shots.iter().zip(&jobs).all(|(shot, job)| {
                                        matches!(job, CaptureJob::Display(id) if *id == shot.display_id)
                                    })
                            }),
                            None => None,
                        },
                        None => None,
                    };
                    #[cfg(not(target_os = "windows"))]
                    let early: Option<(Vec<CapturedImage>, Vec<WindowInfo>)> = None;
                    #[cfg(target_os = "windows")]
                    if early.is_none() {
                        for window in hidden_windows {
                            window.wait_until_hidden().map_err(|error| {
                                app_core::CaptureError::Backend(error.to_string())
                            })?;
                        }
                        app_core::wait_for_desktop_compositor()
                            .map_err(|error| app_core::CaptureError::Backend(error.to_string()))?;
                    }
                    #[cfg(target_os = "linux")]
                    if let Some(Some(window)) = _hidden_control {
                        app_core::hide_capture_window(window, &|| cancellation.check())?;
                    }
                    let mut shots = Vec::new();
                    let mut renders = HashMap::new();
                    #[cfg(all(test, target_os = "windows"))]
                    if let Some(probe) = &probe {
                        probe.mark("hidden_and_compositor_ready");
                    }
                    let (captured, outlines) = match early {
                        Some((shots, outlines)) => (shots, Some(outlines)),
                        None => {
                            // Listed before the pixels are taken, so a click hits what the
                            // picture shows from the first moment on.
                            #[cfg(target_os = "windows")]
                            let outlines = preview.then(app_core::window_outlines);
                            #[cfg(not(target_os = "windows"))]
                            let outlines = None;
                            let captured = match focused_display {
                                Some(true) => vec![backend.capture_focused_display()?],
                                Some(false) => vec![backend.capture_focused_window()?],
                                None => backend.capture_batch(jobs)?,
                            };
                            (captured, outlines)
                        }
                    };
                    #[cfg(all(test, target_os = "windows"))]
                    if let Some(probe) = &probe {
                        probe.mark("capture_complete");
                    }
                    for shot in captured {
                        cancellation.check()?;
                        let style = if shadow && shot.window_id.is_some() {
                            WINDOW_SHADOW
                        } else {
                            style
                        };
                        let shot = automatic_style(shot, style);
                        tracing::info!(
                            display_id = %shot.display_id,
                            window_id = ?shot.window_id,
                            width = shot.width,
                            height = shot.height,
                            elapsed_ms = shot.elapsed_ms,
                            path = %shot.png_path.display(),
                            "captured frame"
                        );

                        renders.insert(
                            shot.png_path.clone(),
                            if preview || edits_result {
                                render_frame(&shot)
                            } else {
                                render_thumbnail(&shot)
                            },
                        );
                        shots.push(shot);
                    }
                    #[cfg(all(test, target_os = "windows"))]
                    if let Some(probe) = &probe {
                        probe.mark("render_conversion_complete");
                    }
                    cancellation.check()?;
                    Ok::<_, app_core::CaptureError>((shots, renders, outlines))
                })
                .await;
            let (result, outlines) = match result {
                Ok((shots, renders, outlines)) => (Ok((shots, renders)), outlines),
                Err(error) => (Err(error), None),
            };

            this.update(cx, |this, cx| {
                this.finish_capture_work(
                    CaptureCompletion {
                        result,
                        outlines,
                        preview,
                        profile,
                        preset_region,
                        repeating_region,
                    },
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }
}

impl Focusable for CaptureWorkspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Windows gives no picture of its own shadow, so it is drawn.
const WINDOW_SHADOW: app_core::ImageStyle = app_core::ImageStyle {
    automatic: true,
    background: app_core::StyleBackground::Transparent,
    space: app_core::StyleAmount::Small,
    corners: app_core::StyleAmount::None,
    shadow: app_core::StyleAmount::Medium,
    border: app_core::StyleAmount::None,
    border_color: app_core::StyleBorder::White,
    look: app_core::StyleLook::Original,
};

/// Applies the chosen background and effects to a new screenshot when the user wants that for
/// every one. A result that would be too large keeps the screenshot as it is.
fn automatic_style(shot: CapturedImage, style: app_core::ImageStyle) -> CapturedImage {
    if !style.automatic {
        return shot;
    }
    match style.apply(&shot.pixels) {
        Ok(pixels) => CapturedImage {
            width: pixels.width(),
            height: pixels.height(),
            pixels: Arc::new(pixels),
            display_geometry: None,
            desktop_layout: None,
            ..shot
        },
        Err(error) => {
            tracing::warn!(%error, "screenshot kept without background and effects");
            shot
        }
    }
}

fn without_cuts(
    shot: CapturedImage,
    area: Option<app_core::PixelRegion>,
    cuts: &[app_core::ImageCut],
) -> anyhow::Result<CapturedImage> {
    if cuts.is_empty() {
        return Ok(shot);
    }
    let area = area.unwrap_or(app_core::PixelRegion {
        x: 0,
        y: 0,
        width: shot.width,
        height: shot.height,
    });
    let pixels = app_core::remove_image_cuts(&shot.pixels, area, cuts)?;
    Ok(CapturedImage {
        width: pixels.width(),
        height: pixels.height(),
        pixels: Arc::new(pixels),
        ..shot
    })
}

fn render_frame(shot: &CapturedImage) -> Arc<gpui::RenderImage> {
    // The window shows the pixels of the capture itself, without a second full copy.
    Arc::new(gpui::RenderImage::from_shared_rgba(shot.pixels.clone()))
}

fn thumbnail_render_image(mut pixels: image::RgbaImage) -> Arc<gpui::RenderImage> {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)]))
}

type CardPicture = (Arc<gpui::RenderImage>, Option<std::time::Duration>);

/// Runs on a worker; the length exists only for recordings.
fn load_card_picture(
    library: Option<&app_core::HistoryLibrary>,
    entry: &app_core::HistoryEntry,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<CardPicture, String> {
    app_core::load_history_picture(library, entry, || {
        cancel.load(std::sync::atomic::Ordering::Relaxed)
    })
    .map(|(pixels, length)| (thumbnail_render_image(pixels), length))
    .map_err(|error| format!("{error:#}"))
}

fn split_card_picture(
    loaded: Result<CardPicture, String>,
) -> (Result<Arc<gpui::RenderImage>, String>, Option<std::time::Duration>) {
    match loaded {
        Ok((render, length)) => (Ok(render), length),
        Err(error) => (Err(error), None),
    }
}

struct LinkClipboard {
    clipboard: Arc<Mutex<app_core::ImageClipboard>>,
    format: app_core::LinkFormat,
    own: String,
}

/// Runs on the upload worker; the returned text states what really happened.
fn copy_link(clipboard: Option<LinkClipboard>, url: &str, name: &std::path::Path) -> String {
    let Some(LinkClipboard { clipboard, format, own }) = clipboard else {
        return "Link ready · Clipboard unchanged".into();
    };
    let name = name.file_name().unwrap_or_default().to_string_lossy();
    let text = format.text(&own, url, &name);
    let copied = clipboard
        .lock()
        .map_err(|_| "clipboard unavailable".to_string())
        .and_then(|mut clipboard| {
            clipboard
                .copy_text(text)
                .map_err(|error| format!("{error:#}"))
        });
    match copied {
        Ok(()) => "Link copied".into(),
        Err(error) => format!("Link ready but not copied: {error}"),
    }
}

fn render_thumbnail(shot: &CapturedImage) -> Arc<gpui::RenderImage> {
    let [width, height] = fit_inside([shot.width, shot.height], [960, 720]);
    thumbnail_render_image(image::imageops::thumbnail(shot.pixels.as_ref(), width, height))
}

/// Keeps the proportions and never enlarges.
fn fit_inside([width, height]: [u32; 2], limit: [u32; 2]) -> [u32; 2] {
    let scale = (f64::from(limit[0]) / f64::from(width.max(1)))
        .min(f64::from(limit[1]) / f64::from(height.max(1)))
        .min(1.);
    [width, height].map(|side| ((f64::from(side) * scale).round() as u32).max(1))
}

fn pair(at: gpui::Point<Pixels>) -> [f32; 2] {
    [at.x.into(), at.y.into()]
}

struct Overlay {
    selection_generation: (u64, u64),
    geometry: capture_lifecycle::SelectionFence,
    _geometry_subscriptions: [gpui::Subscription; 2],
    /// Tools that read the screen pick here; every other selection is drawn by the editor.
    tool: Option<tools::ScreenTool>,
    color_format: app_core::ColorFormat,
    /// What was measured; it stays open to be adjusted.
    ruler: Option<app_core::PixelRegion>,
    ruler_grip: Option<selection::Grip>,
    editor: Option<gpui::Entity<RedactionEditor>>,
    active: bool,
    #[cfg(target_os = "windows")]
    native: Option<app_core::DesktopWindow>,
    display_id: DisplayId,
    bounds: Bounds<Pixels>,
    mode: OverlayMode,
    focus_handle: FocusHandle,
    snapshot: Option<CapturedImage>,
    render_image: Option<Arc<gpui::RenderImage>>,
    drag_start: Option<gpui::Point<Pixels>>,
    press: selection::Press,
    drag_end: gpui::Point<Pixels>,
    /// Space is held while an area is drawn: the area moves instead of growing.
    carrying: bool,
    /// The right button was pressed to cancel. Its release must not reach the program below.
    close_on_release: bool,
    pointer: Option<gpui::Point<Pixels>>,
    targets: Vec<app_core::PixelRegion>,
    /// Set while several areas are chosen.
    #[cfg(target_os = "windows")]
    pick: Option<area_pick::SharedPick>,
    owner: gpui::WeakEntity<CaptureWorkspace>,
}

impl Overlay {
    fn new(
        display_id: DisplayId,
        bounds: Bounds<Pixels>,
        mode: OverlayMode,
        selection_generation: (u64, u64),
        owner: gpui::WeakEntity<CaptureWorkspace>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let geometry = capture_lifecycle::SelectionFence::new(display_id, bounds, _window);
        let bounds_subscription = cx.observe_window_bounds(_window, |this, window, cx| {
            this.check_geometry(window, cx);
        });
        let display = cx.observe_window_display(_window, |this, window, cx| {
            this.check_geometry(window, cx);
        });
        Self {
            selection_generation,
            geometry,
            _geometry_subscriptions: [bounds_subscription, display],
            active: true,
            tool: None,
            color_format: Default::default(),
            ruler: None,
            ruler_grip: None,
            editor: None,
            #[cfg(target_os = "windows")]
            native: native_window(_window)
                .map_err(|error| tracing::error!(%error, "could not obtain overlay HWND"))
                .ok(),
            display_id,
            bounds,
            mode,
            focus_handle: cx.focus_handle(),
            snapshot: None,
            render_image: None,
            drag_start: None,
            press: selection::Press::new(),
            drag_end: point(px(0.0), px(0.0)),
            carrying: false,
            close_on_release: false,
            pointer: overlay_pointer(_window),
            targets: Vec::new(),
            #[cfg(target_os = "windows")]
            pick: None,
            owner,
        }
    }

    /// Show one frozen display. The pixels move into whichever view uses them.
    fn present(
        &mut self,
        shot: CapturedImage,
        render: Arc<gpui::RenderImage>,
        setup: &SelectionSetup,
        upload_available: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tool = setup.tool;
        self.color_format = setup.color_format;
        if setup.tool.is_some() {
            self.snapshot = Some(shot);
            self.render_image = Some(render);
            return;
        }
        let area = setup
            .area
            .as_ref()
            .filter(|(display, _)| *display == shot.display_id)
            .map(|(_, area)| *area);
        let session = redaction_editor::OverlaySession {
            generation: self.selection_generation,
            profile: setup.profile,
            instant: setup.area.is_none()
                && setup.profile != CaptureOutputProfile::AnnotateFirst,
            lead: false,
        };
        let owner = self.owner.clone();
        self.editor = Some(cx.new(|cx| {
            RedactionEditor::new(
                shot,
                render,
                owner,
                EditorOrigin::Overlay(session),
                upload_available,
                window,
                cx,
            )
            .with_crop(area)
        }));
    }

    /// Give back the session's pixels and textures; the native window may be kept for reuse.
    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag_start = None;
        self.ruler = None;
        self.ruler_grip = None;
        self.close_on_release = false;
        self.pointer = None;
        self.targets = Vec::new();
        #[cfg(target_os = "windows")]
        {
            self.pick = None;
        }
        self.snapshot = None;
        if let Some(render) = self.render_image.take()
            && let Err(error) = window.drop_image(render)
        {
            tracing::warn!(%error, "could not release overlay image atlas entry");
        }
        if let Some(editor) = self.editor.take() {
            editor.read(cx).release_images(window);
        }
    }

    fn drag_area(
        &self,
        end: gpui::Point<Pixels>,
        viewport: gpui::Size<Pixels>,
        square: bool,
    ) -> Option<app_core::PixelRegion> {
        let start = self.drag_start?;
        let snapshot = self.snapshot.as_ref()?;
        if !self.press.drags(pair(start), pair(end)) {
            return None;
        }
        app_core::PixelRegion::from_drag_constrained(
            [start.x.into(), start.y.into()],
            [end.x.into(), end.y.into()],
            [viewport.width.into(), viewport.height.into()],
            [snapshot.width, snapshot.height],
            square,
        )
    }

    fn source_position(
        &self,
        at: gpui::Point<Pixels>,
        viewport: gpui::Size<Pixels>,
    ) -> Option<[f32; 2]> {
        let snapshot = self.snapshot.as_ref()?;
        Some([
            at.x / viewport.width * snapshot.width as f32,
            at.y / viewport.height * snapshot.height as f32,
        ])
    }

    /// The measured area as it is while one of its edges is dragged.
    fn measured(&self, viewport: gpui::Size<Pixels>) -> Option<app_core::PixelRegion> {
        let area = self.ruler?;
        let (Some(grip), Some(start), Some(snapshot)) =
            (self.ruler_grip, self.drag_start, &self.snapshot)
        else {
            return Some(area);
        };
        let [from, to] = [start, self.drag_end].map(|at| self.source_position(at, viewport));
        let delta = from.zip(to).map(|(from, to)| [to[0] - from[0], to[1] - from[1]])?;
        Some(selection::adjust(area, grip, delta, [snapshot.width, snapshot.height]))
    }

    /// A press takes hold of the measured area, or begins a new one beside it.
    fn grab_ruler(&mut self, at: gpui::Point<Pixels>, viewport: gpui::Size<Pixels>) {
        self.ruler_grip = self.ruler.zip(self.source_position(at, viewport)).and_then(
            |(area, source)| {
                let reach = 10. * self.snapshot.as_ref()?.width as f32 / f32::from(viewport.width);
                selection::grip_at(area, source, reach)
            },
        );
        if self.ruler_grip.is_none() {
            self.ruler = None;
        }
    }

    fn finish_tool_with(&self, region: app_core::PixelRegion, at: [f32; 2], cx: &mut Context<Self>) {
        let (Some(tool), Some(snapshot)) = (self.tool, self.snapshot.clone()) else {
            return;
        };
        let owner = self.owner.clone();
        let generation = self.selection_generation;
        let format = self.color_format;
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| {
                    if this.preview_active
                        && (this.capture_generation, this.topology_generation) == generation
                    {
                        this.run_screen_tool(tool, snapshot, region, at, format, cx)
                    }
                })
                .ok();
        });
    }

    /// Every display shows the color the same way.
    fn next_color_format(&self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        let format = self.color_format.next();
        cx.defer(move |cx| {
            let overlays = owner.read_with(cx, |this, _| this.overlays.clone()).unwrap_or_default();
            for overlay in overlays {
                overlay
                    .update(cx, |overlay, _, cx| {
                        overlay.color_format = format;
                        cx.notify();
                    })
                    .ok();
            }
        });
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        cx.defer(move |cx| {
            owner.update(cx, |this, cx| this.cancel_overlays(cx)).ok();
        });
    }

    fn right_released(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.close_on_release) {
            self.cancel(cx);
        }
    }

    fn check_geometry(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let now = capture_lifecycle::SelectionGeometry::current(window);
        match self.geometry.check(now) {
            capture_lifecycle::GeometryCheck::Unchanged => return self.active,
            capture_lifecycle::GeometryCheck::Settling => {
                self.drag_start = None;
                self.pointer = overlay_pointer(window);
                if let Some(editor) = &self.editor {
                    editor.update(cx, |editor, cx| editor.settle(window, cx));
                }
                cx.notify();
                return self.active;
            }
            capture_lifecycle::GeometryCheck::Changed => {}
        }
        tracing::warn!(
            before = ?self.geometry,
            ?now,
            "selection canceled: overlay geometry changed"
        );
        self.active = false;
        self.release(window, cx);
        let owner = self.owner.clone();
        let generation = self.selection_generation;
        cx.defer(move |cx| {
            owner
                .update(cx, |this, cx| {
                    if (this.capture_generation, this.topology_generation) == generation {
                        this.capture_status =
                            "Selection canceled: display geometry changed. Try again.".into();
                        this.cancel_overlays(cx);
                    }
                })
                .ok();
        });
        false
    }

    fn finish_drag(
        &mut self,
        end: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.check_geometry(window, cx) {
            return;
        }
        #[cfg(target_os = "windows")]
        if self.pick.is_some() {
            if self.drag_start.is_some() {
                self.add_pick(end, window, cx);
            }
            return;
        }
        let viewport = window.viewport_size();
        if self.ruler_grip.is_some() {
            self.drag_end = end;
            self.ruler = self.measured(viewport);
            self.ruler_grip = None;
            self.drag_start = None;
            cx.notify();
            return;
        }
        let dragged = self.drag_area(end, viewport, window.modifiers().shift);
        let clicked = self.source_position(end, viewport);
        let Some(pressed) = self.drag_start.take() else {
            return;
        };
        let pressed = self.source_position(pressed, viewport);
        cx.notify();
        let (Some(snapshot), Some(clicked), Some(pressed)) = (&self.snapshot, clicked, pressed)
        else {
            return;
        };
        // A click takes the outlined window, or the display over empty desktop.
        let region = dragged.unwrap_or_else(|| {
            selection::target_at(
                &self.targets,
                pressed,
                [snapshot.width, snapshot.height],
            )
        });
        if self.tool == Some(tools::ScreenTool::Measure) {
            // It stays, so that its edges can be moved to the exact pixel.
            self.ruler = Some(region);
        } else {
            self.finish_tool_with(region, clicked, cx);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        tracing::info!(
            display_id = u64::from(self.display_id),
            mode = ?self.mode,
            "overlay view dropped"
        );
    }
}

impl Focusable for Overlay {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.as_ref().map_or_else(
            || self.focus_handle.clone(),
            |editor| editor.read(cx).focus_handle(),
        )
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(editor) = &self.editor {
            return div()
                .size_full()
                .child(editor.clone())
                .into_any_element();
        }
        let theme = crate::theme::current(cx);
        let scale = window.scale_factor();
        let id = u64::from(self.display_id);
        let (label, fill) = match self.mode {
            OverlayMode::Probe => ("small PopUp", rgba(0xdc2626ff)),
            OverlayMode::Fullscreen => ("fullscreen PopUp", rgba(0x000000ff)),
        };

        let picking = self.mode == OverlayMode::Fullscreen && self.snapshot.is_some();
        #[cfg(target_os = "windows")]
        let several = self.render_pick(window, cx);
        #[cfg(not(target_os = "windows"))]
        let several: Option<gpui::AnyElement> = None;
        let single = picking && several.is_none();
        let viewport = window.viewport_size();
        let ruler = self.measured(viewport);
        let dragged = ruler.or_else(|| self.drag_area(self.drag_end, viewport, window.modifiers().shift));
        let at = self
            .pointer
            .filter(|_| picking)
            .and_then(|pointer| self.source_position(pointer, viewport));
        let area = self.snapshot.as_ref().zip(at).map(|(snapshot, at)| {
            dragged.unwrap_or_else(|| {
                let pressed = self.drag_start.and_then(|start| self.source_position(start, viewport));
                let at = pressed.unwrap_or(at);
                selection::target_at(&self.targets, at, [snapshot.width, snapshot.height])
            })
        });
        let image_scale = self
            .snapshot
            .as_ref()
            .map_or(1.0, |shot| viewport.width / px(shot.width as f32));

        div()
            .id("overlay")
            .relative()
            .track_focus(&self.focus_handle)
            .key_context("Overlay")
            .flex()
            .size_full()
            .items_start()
            .when(self.mode == OverlayMode::Probe, |view| view.justify_start())
            .when(self.mode == OverlayMode::Fullscreen, |view| view.justify_center())
            .when(picking, |view| {
                let grip = ruler.zip(at).and_then(|(area, at)| {
                    self.ruler_grip.or_else(|| selection::grip_at(area, at, 10. / image_scale))
                });
                view.cursor(grip.map_or(gpui::CursorStyle::Crosshair, selection::grip_cursor))
            })
            .bg(fill)
            .text_color(rgb(0xffffff))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.snapshot.is_some() {
                        let viewport = window.viewport_size();
                        if let Some(area) = this.ruler.filter(|_| event.click_count == 2) {
                            this.finish_tool_with(area, [0.; 2], cx);
                            return;
                        }
                        this.grab_ruler(event.position, viewport);
                        this.carrying = false;
                        this.drag_start = Some(event.position);
                        this.press = selection::Press::new();
                        this.drag_end = event.position;
                        this.pointer = Some(event.position);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.snapshot.is_none() {
                        return;
                    }
                    #[cfg(target_os = "windows")]
                    if this.pick.is_some() {
                        this.close_on_release = !this.undo_pick(cx);
                        return;
                    }
                    let measured = this.ruler_grip.take().is_none() && this.ruler.take().is_some();
                    if this.drag_start.take().is_some() || measured {
                        cx.notify();
                    } else {
                        this.close_on_release = true;
                    }
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, cx| this.right_released(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, cx| this.right_released(cx)),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && this.drag_start.is_none() && this.pointer.take().is_some() {
                    cx.notify();
                }
            }))
            .on_modifiers_changed(cx.listener(|this, _, _, cx| {
                if this.drag_start.is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                if this.snapshot.is_some() && this.pointer != Some(event.position) {
                    this.pointer = Some(event.position);
                    cx.notify();
                }
                if this.drag_start.is_some() {
                    if !event.dragging() {
                        this.drag_start = None;
                        this.ruler_grip = None;
                        cx.notify();
                        return;
                    }
                    if this.carrying {
                        let viewport = window.viewport_size();
                        this.drag_start = this.drag_start.map(|start| {
                            let limit = [viewport.width.into(), viewport.height.into()];
                            let [x, y] =
                                selection::carry(pair(start), pair(this.drag_end), pair(event.position), limit);
                            point(px(x), px(y))
                        });
                    }
                    this.drag_end = event.position;
                    this.press.moved();
                    #[cfg(target_os = "windows")]
                    this.drag_pick(window, cx);
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if this.snapshot.is_none() || modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                let key = event.keystroke.key.as_str();
                #[cfg(target_os = "windows")]
                if this.pick.is_some() && matches!(key, "enter" | "backspace") {
                    if key == "backspace" {
                        this.undo_pick(cx);
                    } else if !event.is_held {
                        this.finish_pick(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if let Some(delta) = redaction_editor::nudge_delta(key, modifiers.shift) {
                    selection::step_pointer(delta);
                } else if key == "f" && this.tool == Some(tools::ScreenTool::Color) {
                    this.next_color_format(cx);
                } else if key == "space" {
                    this.carrying = this.drag_start.is_some() && this.ruler_grip.is_none();
                } else if key == "enter" && !event.is_held {
                    if let Some(area) = this.ruler.filter(|_| this.drag_start.is_none()) {
                        this.finish_tool_with(area, [0.; 2], cx);
                        cx.stop_propagation();
                        return;
                    }
                    // Takes what is outlined, like releasing or clicking the mouse here.
                    let Some(pointer) = this.pointer else { return };
                    this.drag_start.get_or_insert(pointer);
                    this.finish_drag(pointer, window, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, _| {
                if event.keystroke.key == "space" {
                    this.carrying = false;
                }
            }))
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(24.)).y;
                if this.snapshot.is_some() && delta != px(0.) {
                    selection::zoom_magnifier(delta > px(0.));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                    this.finish_drag(event.position, window, cx);
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                    this.finish_drag(event.position, window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                tracing::info!(
                    display_id = u64::from(this.display_id),
                    mode = ?this.mode,
                    "CloseOverlay on overlay"
                );
                this.cancel(cx);
            }))
            .children(
                self.render_image
                    .clone()
                    .map(|render| img(render).absolute().top_0().left_0().size_full()),
            )
            .children(several)
            .when(single, |view| {
                view.child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, cx| match area {
                            Some(area) => {
                                selection::paint_area(window, cx, bounds, area, image_scale, ruler.is_some(), false);
                                if ruler.is_some() {
                                    selection::paint_ruler(window, cx, bounds, area, image_scale);
                                }
                            }
                            None => window.paint_quad(gpui::fill(bounds, rgba(selection::DIM))),
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            })
            .children(area.filter(|_| single).map(|area| {
                if self.tool == Some(tools::ScreenTool::Measure) {
                    selection::ruler_label(area, image_scale, viewport, cx).into_any_element()
                } else {
                    selection::size_label(area, point(px(0.), px(0.)), image_scale, viewport, cx)
                        .into_any_element()
                }
            }))
            .children(
                self.snapshot
                    .as_ref()
                    .zip(self.pointer.zip(at))
                    .map(|(snapshot, (pointer, at))| {
                        selection::magnifier(snapshot, pointer, at, viewport, cx)
                    }),
            )
            .when(
                single && at.is_some() && self.drag_start.is_none(),
                |view| {
                    view.child(
                        selection::chip(cx).relative().mt_4().h(px(32.)).children(
                            self.tool.map(|tool| {
                                if ruler.is_some() {
                                    tr("Drag the edges to adjust · Enter copies · Esc closes")
                                } else {
                                    tr(tool.instruction(self.snapshot.as_ref(), at, self.color_format))
                                }
                            }),
                        ),
                    )
                },
            )
            .when(self.mode == OverlayMode::Probe, |view| view.child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .m_4()
                    .p_4()
                    .rounded(px(theme.panel_radius))
                    .bg(rgb(theme.surface))
                    .text_color(rgb(theme.text))
                    .child(tr(format!("{label}  display {id}")))
                    .child(div().text_sm().child(tr(format!(
                        "display origin=({}, {})  size={}×{}  scale={scale:.2}",
                        self.bounds.origin.x,
                        self.bounds.origin.y,
                        self.bounds.size.width,
                        self.bounds.size.height
                    )))),
            ))
            .into_any_element()
    }
}

/// Only the display under the pointer shows picking aids.
fn overlay_pointer(window: &Window) -> Option<gpui::Point<Pixels>> {
    let pointer = window.mouse_position();
    let viewport = window.viewport_size();
    (pointer.x >= px(0.)
        && pointer.y >= px(0.)
        && pointer.x < viewport.width
        && pointer.y < viewport.height)
        .then_some(pointer)
}

#[cfg(target_os = "windows")]
fn native_window(window: &Window) -> Result<app_core::DesktopWindow, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => {
            Ok(app_core::DesktopWindow::from_handle(handle.hwnd.get()))
        }
        other => Err(format!("could not obtain Windows handle: {other:?}")),
    }
}

fn show_control_window(window: &Window) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    native_window(window)?
        .request_visible(true)
        .map_err(|error| error.to_string())?;
    window.activate_window();
    Ok(())
}

fn log_overlay_geometry(window: &Window, expected: Bounds<Pixels>, _cx: &App) {
    #[cfg(all(test, target_os = "windows"))]
    let probe = _cx.try_global::<RegionLatencyProbe>().cloned();
    #[cfg(all(test, target_os = "windows"))]
    if let Some(probe) = &probe {
        probe.mark("overlay_setup");
    }
    window.on_next_frame(move |window, _| {
        #[cfg(all(test, target_os = "windows"))]
        if let Some(probe) = &probe {
            probe.mark("overlay_first_callback");
        }
        window.on_next_frame(move |window, _| {
            let actual = window.bounds();
            let viewport = window.viewport_size();
            tracing::info!(
                expected_x = %expected.origin.x, expected_y = %expected.origin.y,
                actual_x = %actual.origin.x, actual_y = %actual.origin.y,
                width = %viewport.width, height = %viewport.height,
                scale = window.scale_factor(),
                "overlay geometry after presentation"
            );
            #[cfg(all(test, target_os = "windows"))]
            if let Some(probe) = &probe {
                probe.mark("overlay_second_callback");
            }
        });
    });
}

fn overlay_options(
    mode: OverlayMode,
    display_id: DisplayId,
    display: Bounds<Pixels>,
) -> WindowOptions {
    // Match gpui's window_positioning example: no titlebar, no client
    // decorations, PopUp (WS_EX_TOOLWINDOW | WS_EX_TOPMOST), no focus steal.
    let bounds = match mode {
        OverlayMode::Probe => Bounds {
            origin: display.origin + point(px(48.0), px(48.0)),
            size: size(px(420.0), px(180.0)),
        },
        OverlayMode::Fullscreen => display,
    };

    WindowOptions {
        window_bounds: Some(match mode {
            OverlayMode::Probe => WindowBounds::Windowed(bounds),
            OverlayMode::Fullscreen => WindowBounds::Fullscreen(bounds),
        }),
        display_id: Some(display_id),
        titlebar: None,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: matches!(mode, OverlayMode::Fullscreen),
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_min_size: None,
        window_decorations: None,
        tabbing_identifier: None,
        ..Default::default()
    }
}

fn commit_application_quit(cx: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(control) = cx.try_global::<UnixLaunchControl>() {
        control.0.lock().unwrap().stop_accepting();
    }
    cx.quit();
}

fn close_application(cx: &mut App) {
    cx.cancel_image_clipboard_read();
    cx.cancel_pending_native_drop();
    if cx.has_global::<ResidentController>() {
        let entity = cx.global::<ResidentController>().0.clone();
        let busy = entity.update(cx, |this, cx| {
            this.cancel_capture_delay(cx);
            this.discard_failed_capture_saves();
            if let Some(cancellation) = &this.native_capture_cancel {
                cancellation.cancel();
            }
            if let Some(cancellation) = &this.native_sources_cancel {
                cancellation.cancel();
            }
            this.clear_history_preview(cx);
            this.cancel_history_thumb_job();
            this.cancel_history_export(cx);
            this.cancel_upload(cx);
            this.close_editor(cx);
            // Saved like with the stop button; quitting waits for the file.
            #[cfg(target_os = "windows")]
            this.end_recording();
            #[cfg(target_os = "windows")]
            this.drop_series(cx);
            #[cfg(target_os = "windows")]
            this.cancel_cut();
            this.quitting = true;
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            {
                this.set_unix_quitting(true);
                this.stop_unix_native_services(cx);
            }
            let busy = this.refreshing
                || this.saving_cut()
                || this.capturing
                || this.copying
                || this.saving
                || this.switching_graphics
                || this.settings_saving
                || this.history_mutating
                || this.history_thumb_loading.is_some()
                || this.upload_config_loading
                || this.upload_cancel.is_some()
                || this.editor_closing
                || this.has_unseen_failure()
                || {
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    {
                        this.unix_services_stopping || this.unix_services.is_some()
                    }
                    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                    {
                        false
                    }
                };
            if busy {
                this.capture_status = "Quitting: waiting for active work…".into();
                cx.notify();
            }
            busy
        });
        if !busy {
            commit_application_quit(cx);
        }
        return;
    }
    for handle in cx.windows() {
        if let Some(control) = WindowHandle::<CaptureWorkspace>::from_handle(handle, cx) {
            let waiting = control
                .update(cx, |this, _, cx| {
                    this.cancel_capture_delay(cx);
                    this.discard_failed_capture_saves();
                    if let Some(cancellation) = &this.native_capture_cancel {
                        cancellation.cancel();
                    }
                    if let Some(cancellation) = &this.native_sources_cancel {
                        cancellation.cancel();
                    }
                    this.clear_history_preview(cx);
                    this.cancel_history_thumb_job();
                    this.cancel_history_export(cx);
                    this.cancel_upload(cx);
                    #[cfg(target_os = "windows")]
                    this.end_recording();
                    #[cfg(target_os = "windows")]
                    this.drop_series(cx);
                    #[cfg(target_os = "windows")]
                    this.cancel_cut();
                    this.quitting = true;
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    {
                        this.set_unix_quitting(true);
                        this.stop_unix_native_services(cx);
                    }
                    let busy = this.refreshing
                        || this.saving_cut()
                        || this.capturing
                        || this.copying
                        || this.saving
                        || this.settings_saving
                        || this.history_mutating
                        || this.history_thumb_loading.is_some()
                        || this.upload_config_loading
                        || this.upload_cancel.is_some()
                        || this.editor_closing
                        || this.has_unseen_failure()
                        || {
                            #[cfg(any(target_os = "linux", target_os = "macos"))]
                            {
                                this.unix_services_stopping || this.unix_services.is_some()
                            }
                            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                            {
                                false
                            }
                        };
                    if busy {
                        this.capture_status = "Quitting: waiting for active work to finish…".into();
                        this.restore_control(cx);
                        cx.notify();
                    }
                    busy
                })
                .unwrap_or(false);
            if waiting {
                return;
            }
        }
    }
    commit_application_quit(cx);
}

/// A file-opening process has no tray/hotkey owner and never forwards only Show.
/// All file I/O and decode still go through the existing editor worker.
pub fn run_open_image(path: PathBuf) {
    run_desktop(Some(path), false, || ());
}

/// Enters the desktop after native-worker and CLI admission. Linux takes its startup
/// environment before either GPUI's own threads or the supplied services can start.
/// `at_login` keeps the window closed, like `--tray`; only Windows needs it.
pub fn run_desktop<S>(open_image: Option<PathBuf>, at_login: bool, start_services: impl FnOnce() -> S) {
    #[cfg(not(target_os = "windows"))]
    let _ = at_login;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let instance = {
        let probe = std::env::args_os().any(|arg| {
            arg == "--resource-probe" || arg.as_encoded_bytes().starts_with(b"--resource-probe=")
        });
        match admit_unix_main(
            open_image.is_some(),
            probe,
            app_core::UnixSingleInstance::acquire,
        ) {
            Ok(UnixMainAdmission::Run(instance)) => {
                instance.map(|instance| Arc::new(Mutex::new(instance)))
            }
            Ok(UnixMainAdmission::Exit) => return,
            Err(error) => {
                eprintln!("shotlet: Could not establish launch ownership: {error:#}");
                std::process::exit(1);
            }
        }
    };
    with_desktop_startup(
        || {
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            let platform = Some(gpui_platform::current_platform(false));
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            let platform = None;
            platform
        },
        start_services,
        move |platform| {
            if let Some(path) = open_image {
                run_image_window(
                    Some(path),
                    false,
                    platform,
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    None,
                );
            } else {
                run_prepared(
                    platform,
                    #[cfg(target_os = "windows")]
                    at_login,
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    instance,
                );
            }
        },
    );
}

#[cfg(target_os = "linux")]
static START_FINISHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the first window has drawn: from then on a failure is no failed start.
#[cfg(target_os = "linux")]
pub fn start_finished() -> bool {
    START_FINISHED.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(target_os = "linux")]
fn finish_start_when_drawn(handle: WindowHandle<CaptureWorkspace>, cx: &mut App) {
    handle
        .update(cx, |_, window, _| {
            // The first callback runs before its frame is drawn, so the second one follows it.
            window.on_next_frame(|window, _| {
                window.on_next_frame(|_, _| {
                    START_FINISHED.store(true, std::sync::atomic::Ordering::Release);
                });
            });
        })
        .ok();
}

fn with_desktop_startup<P, S>(
    prepare: impl FnOnce() -> P,
    start_services: impl FnOnce() -> S,
    run: impl FnOnce(P),
) {
    let platform = prepare();
    let _services = start_services();
    run(platform);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
type UnixLaunchOwner = Arc<Mutex<app_core::UnixSingleInstance>>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct UnixLaunchControl(UnixLaunchOwner);
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl gpui::Global for UnixLaunchControl {}

#[cfg(any(target_os = "linux", target_os = "macos"))]
enum UnixMainAdmission {
    Run(Option<app_core::UnixSingleInstance>),
    Exit,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn admit_unix_main(
    open_image: bool,
    resource_probe: bool,
    acquire: impl FnOnce() -> anyhow::Result<app_core::UnixInstanceAdmission>,
) -> anyhow::Result<UnixMainAdmission> {
    if open_image || resource_probe {
        return Ok(UnixMainAdmission::Run(None));
    }
    match acquire()? {
        app_core::UnixInstanceAdmission::Owner(owner) => Ok(UnixMainAdmission::Run(Some(owner))),
        app_core::UnixInstanceAdmission::Forwarded => Ok(UnixMainAdmission::Exit),
        app_core::UnixInstanceAdmission::WindowedOnly(reason) => {
            eprintln!("shotlet: {reason}");
            Ok(UnixMainAdmission::Run(None))
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn reopen_unix_windows(cx: &mut App) {
    // Defer native reopening: Cocoa can deliver this while dispatching a native event.
    cx.defer(|cx| {
        if let Some(owner) = cx
            .try_global::<ResidentController>()
            .map(|owner| owner.0.clone())
        {
            owner.update(cx, |this, cx| this.unix_reopen(cx));
        } else {
            for handle in cx.windows() {
                if let Some(handle) = WindowHandle::<CaptureWorkspace>::from_handle(handle, cx) {
                    handle.update(cx, |this, _, cx| this.unix_reopen(cx)).ok();
                }
            }
        }
        cx.activate(true);
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn listen_unix_reopen(
    owner: gpui::Entity<CaptureWorkspace>,
    instance: Option<UnixLaunchOwner>,
    cx: &mut App,
) {
    let Some(instance) = instance else {
        return;
    };
    // The service owner must survive removal of the last native UI window.
    cx.set_quit_mode(gpui::QuitMode::Explicit);
    cx.set_global(ResidentController(owner.clone()));
    owner.update(cx, |this, _| this.resident = true);
    cx.set_global(UnixLaunchControl(instance.clone()));
    let result = instance.lock().unwrap().listen();
    match result {
        Ok(mut events) => {
            let services_owner = owner.downgrade();
            let services_instance = instance;
            cx.defer(move |cx| {
                services_owner
                    .update(cx, |this, cx| {
                        this.start_unix_native_services(services_instance, cx)
                    })
                    .ok();
            });
            let owner = owner.downgrade();
            cx.spawn(async move |cx| {
                while events.recv().await.is_some() {
                    if owner
                        .update(cx, |this, cx| {
                            this.unix_reopen(cx);
                            cx.activate(true);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                cx.update(close_application);
            })
            .detach();
        }
        Err(error) => {
            tracing::error!(%error, "Could not start launch listener; closing the app");
            cx.defer(close_application);
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn listen_unix_reopen_from_window(
    handle: WindowHandle<CaptureWorkspace>,
    instance: Option<UnixLaunchOwner>,
    cx: &mut App,
) {
    if let Ok(owner) = handle.update(cx, |_, _, cx| cx.entity()) {
        listen_unix_reopen(owner, instance, cx);
    }
}

fn run_image_window(
    path: Option<PathBuf>,
    native_services: bool,
    platform: Option<std::rc::Rc<dyn gpui::Platform>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))] instance: Option<UnixLaunchOwner>,
) {
    let platform = platform.unwrap_or_else(|| gpui_platform::current_platform(false));
    let fonts = caption::CaptionFonts(platform.text_system());
    let app = gpui::Application::with_platform(platform).with_assets(assets::AppAssets);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    app.on_reopen(reopen_unix_windows);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let listener = instance.clone();
    #[cfg(target_os = "macos")]
    let receiver = std::rc::Rc::new(std::cell::RefCell::new(
        None::<(gpui::Entity<CaptureWorkspace>, gpui::AsyncApp)>,
    ));
    #[cfg(target_os = "macos")]
    let early_open = std::rc::Rc::new(std::cell::RefCell::new(None::<PathBuf>));
    #[cfg(target_os = "macos")]
    {
        let receiver = receiver.clone();
        let early_open = early_open.clone();
        app.on_open_urls(move |urls| {
            let [url] = urls.as_slice() else {
                return;
            };
            let Ok(path) = file_open_url(url) else {
                return;
            };
            let Some((owner, cx)) = receiver.borrow().clone() else {
                if early_open.borrow().is_none() {
                    *early_open.borrow_mut() = Some(path);
                }
                return;
            };
            cx.spawn(async move |cx| {
                owner.update(cx, |this, cx| this.queue_open_image(path, cx));
            })
            .detach();
        });
    }
    app.run(move |cx: &mut App| {
        cx.set_global(fonts);
        redaction_editor::bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.defer(close_application));
        cx.bind_keys([
            KeyBinding::new("escape", CloseOverlay, None),
            KeyBinding::new("ctrl-shift-o", OpenProbeOverlays, Some("CaptureWorkspace")),
            KeyBinding::new(
                "ctrl-shift-f",
                OpenFullscreenOverlays,
                Some("CaptureWorkspace"),
            ),
            KeyBinding::new("ctrl-shift-c", CapturePrimary, Some("CaptureWorkspace")),
            KeyBinding::new(
                if cfg!(target_os = "macos") {
                    "cmd-q"
                } else {
                    "ctrl-q"
                },
                Quit,
                None,
            ),
        ]);
        let bounds = Bounds::centered(None, size(px(1060.), px(760.)), cx);
        let handle = cx
            .open_kit_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(680.), px(480.))),
                    ..app_window_options("Shotlet")
                },
                |window, cx| {
                    let owner = cx.new(|cx| {
                        CaptureWorkspace::with_native_services(
                            Some(window.window_handle()),
                            native_services,
                            cx,
                        )
                    });
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    let close_owner = owner.downgrade();
                    #[cfg_attr(windows, allow(unused_variables))]
                    window.on_window_should_close(cx, move |window, cx| {
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        {
                            let close_owner = close_owner.clone();
                            let handle = window.window_handle();
                            cx.defer(move |cx| {
                                handle
                                    .update(cx, |_, window, cx| {
                                        close_owner
                                            .update(cx, |this, cx| {
                                                this.close_unix_control(window, cx)
                                            })
                                            .ok();
                                    })
                                    .ok();
                            });
                        }
                        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                        cx.defer(close_application);
                        false
                    });
                    window.focus(&owner.read(cx).focus_handle.clone(), cx);
                    owner
                },
            )
            .expect("Could not open image window");
        #[cfg(target_os = "linux")]
        finish_start_when_drawn(handle, cx);
        handle
            .update(cx, |this, _, cx| {
                if let Some(path) = path {
                    this.queue_open_image(path, cx);
                }
            })
            .ok();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        listen_unix_reopen_from_window(handle, listener, cx);
        #[cfg(target_os = "macos")]
        handle
            .update(cx, |_, window, cx| {
                *receiver.borrow_mut() = Some((cx.entity(), cx.to_async()));
                if let Some(path) = early_open.borrow_mut().take() {
                    cx.defer_in(window, move |this, _, cx| this.queue_open_image(path, cx));
                }
            })
            .ok();
        cx.activate(true);
    });
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    drop(instance); // Keep ownership through GPUI/native teardown.
}

#[cfg(any(test, target_os = "macos"))]
fn file_open_url(url: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(url.len() <= 12288, "File URL exceeds its limit");
    let value = url
        .strip_prefix("file://localhost/")
        .map(|v| format!("/{v}"))
        .or_else(|| url.strip_prefix("file:///").map(|v| format!("/{v}")))
        .ok_or_else(|| anyhow::anyhow!("Only local file URLs can open images"))?;
    anyhow::ensure!(
        !value.contains(['?', '#']),
        "File URLs cannot contain query or fragment components"
    );
    let mut output = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' {
            let high = bytes.next().and_then(|b| (b as char).to_digit(16));
            let low = bytes.next().and_then(|b| (b as char).to_digit(16));
            let (high, low) = high
                .zip(low)
                .ok_or_else(|| anyhow::anyhow!("Invalid file URL encoding"))?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        anyhow::ensure!(byte != 0 && output.len() < 4096, "Invalid file URL path");
        output.push(byte);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(std::ffi::OsString::from_vec(output)))
    }
    #[cfg(not(unix))]
    {
        Ok(PathBuf::from(String::from_utf8(output)?))
    }
}

pub fn run() {
    run_desktop(None, false, || ());
}

fn run_prepared(
    platform: Option<std::rc::Rc<dyn gpui::Platform>>,
    #[cfg(target_os = "windows")] at_login: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))] instance: Option<UnixLaunchOwner>,
) {
    #[cfg(target_os = "macos")]
    {
        run_image_window(None, instance.is_some(), platform, instance);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(mode) =
        std::env::args().find_map(|arg| arg.strip_prefix("--resource-probe=").map(str::to_owned))
    {
        run_resource_probe(&mode, platform);
        return;
    }
    #[cfg(target_os = "windows")]
    {
        drop(platform);
        run_resident(at_login);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        tracing::info!(
            version = app_core::version(),
            "starting overlay + capture spike"
        );

        let platform = platform.unwrap_or_else(|| gpui_platform::current_platform(false));
        let fonts = caption::CaptionFonts(platform.text_system());
        let app = gpui::Application::with_platform(platform).with_assets(assets::AppAssets);
        #[cfg(target_os = "linux")]
        app.on_reopen(reopen_unix_windows);
        #[cfg(target_os = "linux")]
        let listener = instance.clone();
        #[cfg(target_os = "linux")]
        let native_services = instance.is_some();
        #[cfg(not(target_os = "linux"))]
        let native_services = true;
        app.run(move |cx: &mut App| {
            cx.set_global(fonts);
            redaction_editor::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.defer(close_application));
            cx.bind_keys([
                KeyBinding::new("escape", CloseOverlay, None),
                KeyBinding::new("ctrl-shift-o", OpenProbeOverlays, Some("CaptureWorkspace")),
                KeyBinding::new(
                    "ctrl-shift-f",
                    OpenFullscreenOverlays,
                    Some("CaptureWorkspace"),
                ),
                KeyBinding::new("ctrl-shift-c", CapturePrimary, Some("CaptureWorkspace")),
                KeyBinding::new(
                    if cfg!(target_os = "macos") {
                        "cmd-q"
                    } else {
                        "ctrl-q"
                    },
                    Quit,
                    None,
                ),
            ]);

            let bounds = Bounds::centered(None, size(px(1060.0), px(760.0)), cx);
            let handle = cx
                .open_kit_window(
                    WindowOptions {
                        window_min_size: Some(size(px(680.), px(480.))),
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..app_window_options("Shotlet")
                    },
                    |window, cx| {
                        let shell = cx.new(|cx| {
                            if native_services {
                                CaptureWorkspace::new(window, cx)
                            } else {
                                CaptureWorkspace::with_native_services(
                                    Some(window.window_handle()),
                                    false,
                                    cx,
                                )
                            }
                        });
                        shell.update(cx, |this, cx| this.show_library_if_active(cx));
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        let close_owner = shell.downgrade();
                        window.on_window_should_close(cx, move |window, cx| {
                            #[cfg(any(target_os = "linux", target_os = "macos"))]
                            {
                                let close_owner = close_owner.clone();
                                let handle = window.window_handle();
                                cx.defer(move |cx| {
                                    handle
                                        .update(cx, |_, window, cx| {
                                            close_owner
                                                .update(cx, |this, cx| {
                                                    this.close_unix_control(window, cx)
                                                })
                                                .ok();
                                        })
                                        .ok();
                                });
                            }
                            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                            cx.defer(close_application);
                            false
                        });
                        let focus = shell.read(cx).focus_handle.clone();
                        window.focus(&focus, cx);
                        shell
                    },
                )
                .expect("Could not open the main window");
            #[cfg(target_os = "linux")]
            finish_start_when_drawn(handle, cx);
            #[cfg(target_os = "linux")]
            listen_unix_reopen_from_window(handle, listener, cx);
            #[cfg(not(target_os = "linux"))]
            let _ = handle;
            cx.activate(true);
        });
        #[cfg(target_os = "linux")]
        drop(instance); // Keep ownership through GPUI/native teardown.
    }
}

#[cfg(target_os = "windows")]
fn run_resident(at_login: bool) {
    let mut arguments = std::env::args_os().skip(1);
    let upload = arguments
        .next()
        .filter(|argument| argument == "--upload")
        .and_then(|_| arguments.next());
    if let Some(path) = &upload
        && let Err(error) = std::path::absolute(path)
            .map_err(anyhow::Error::from)
            .and_then(|path| app_core::request_upload(&path))
    {
        eprintln!("shotlet: {error:#}");
        std::process::exit(1);
    }
    let request = if upload.is_some() {
        app_core::LaunchRequest::Upload
    } else {
        app_core::LaunchRequest::Show
    };
    let instance = match app_core::SingleInstance::acquire(request) {
        Ok(Some(instance)) => Arc::new(Mutex::new(instance)),
        Ok(None) => return,
        Err(error) => {
            tracing::error!(%error, "Could not establish single-instance ownership; app will not start");
            std::process::exit(1);
        }
    };
    let listener = instance.clone();
    // Only the entry that starts the app at login asks for this.
    let hidden =
        at_login || upload.is_some() || std::env::args_os().nth(1).is_some_and(|arg| arg == "--tray");
    let deadline = std::env::args()
        .find_map(|arg| {
            arg.strip_prefix("--exit-after=")
                .and_then(|value| value.parse::<u64>().ok())
        })
        .map(|seconds| seconds.clamp(10, 660));
    let platform = gpui_platform::current_platform(false);
    let fonts = caption::CaptionFonts(platform.text_system());
    gpui::Application::with_platform(platform)
        .with_assets(assets::AppAssets)
        .with_windowing(gpui::WindowingRequest::Headless)
        .run(move |cx| {
            cx.set_global(fonts);
            cx.set_quit_mode(gpui::QuitMode::Explicit);
            redaction_editor::bind_keys(cx);
            let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
            cx.set_global(ResidentController(controller.clone()));
            if let Err(error) = listener.lock().unwrap().listen(|request| match request {
                app_core::LaunchRequest::Show => app_core::request_reopen(),
                app_core::LaunchRequest::Upload => app_core::request_uploads(),
            }) {
                tracing::error!(%error, "Could not start launch listener");
                cx.quit();
                return;
            }
            cx.on_action(|_: &Quit, cx| cx.defer(close_application));
            cx.bind_keys([
                KeyBinding::new("escape", CloseOverlay, None),
                KeyBinding::new("ctrl-shift-o", OpenProbeOverlays, Some("CaptureWorkspace")),
                KeyBinding::new(
                    "ctrl-shift-f",
                    OpenFullscreenOverlays,
                    Some("CaptureWorkspace"),
                ),
                KeyBinding::new("ctrl-shift-c", CapturePrimary, Some("CaptureWorkspace")),
                KeyBinding::new(
                    if cfg!(target_os = "macos") {
                        "cmd-q"
                    } else {
                        "ctrl-q"
                    },
                    Quit,
                    None,
                ),
            ]);
            controller.update(cx, |this, cx| {
                if !hidden || this.tray.is_none() {
                    this.show_control(cx);
                }
            });
            if let Some(seconds) = deadline {
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(seconds))
                        .await;
                    cx.update(close_application);
                })
                .detach();
            }
        });
    // Keep ownership until GPUI has released its tray and hotkey registrations.
    drop(instance);
}

/// Explicit diagnostic mode, never enabled by an ordinary application launch.
#[cfg(not(target_os = "macos"))]
fn run_resource_probe(mode: &str, platform: Option<std::rc::Rc<dyn gpui::Platform>>) {
    assert!(
        matches!(mode, "headless" | "empty"),
        "unknown resource probe mode"
    );
    let seconds = std::env::args()
        .find_map(|arg| {
            arg.strip_prefix("--probe-seconds=")
                .and_then(|value| value.parse::<u64>().ok())
        })
        .unwrap_or(45)
        .clamp(10, 660);
    struct Empty;
    impl Render for Empty {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(crate::ui::TitleBar::new().child("Shotlet resource probe"))
                .child(div().flex_1().bg(rgb(0x1a1a1a)))
        }
    }
    let platform = platform.unwrap_or_else(|| gpui_platform::current_platform(false));
    let application = gpui::Application::with_platform(platform).with_assets(assets::AppAssets);
    let application = if mode == "headless" {
        application.with_windowing(gpui::WindowingRequest::Headless)
    } else {
        application
    };
    let show_window = mode == "empty";
    application.run(move |cx| {
        if show_window {
            cx.open_kit_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1060.0), px(760.0)),
                        cx,
                    ))),
                    ..app_window_options("Shotlet resource probe")
                },
                |window, cx| {
                    window.on_window_should_close(cx, |_, cx| {
                        cx.defer(|cx| cx.quit());
                        false
                    });
                    cx.new(|_| Empty)
                },
            )
            .expect("open empty probe window");
        }
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(seconds))
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    fn track_gui_errors() -> Arc<std::sync::atomic::AtomicUsize> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tracing_subscriber::prelude::*;
        struct CountErrors(Arc<AtomicUsize>);
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CountErrors {
            fn on_event(
                &self,
                event: &tracing::Event<'_>,
                _: tracing_subscriber::layer::Context<'_, S>,
            ) {
                if *event.metadata().level() == tracing::Level::ERROR {
                    self.0.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        let errors = Arc::new(AtomicUsize::new(0));
        tracing_subscriber::registry()
            .with(CountErrors(errors.clone()))
            .with(tracing_subscriber::fmt::layer().with_test_writer())
            .with(tracing_subscriber::filter::LevelFilter::ERROR)
            .try_init()
            .unwrap();
        errors
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "uses synthetic images, writes PNG fixtures, replaces clipboard and opens editors to verify capture profiles"]
    fn save_only_and_copy_only_have_separate_side_effects() {
        let errors = track_gui_errors();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/captures/output-modes-{}",
            probe_timestamp()
        ));
        let directory = root.clone();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        let before =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        gpui_platform::application().with_assets(assets::AppAssets).with_windowing(gpui::WindowingRequest::Headless).run(move |cx| {
            cx.set_quit_mode(gpui::QuitMode::Explicit);
            let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
            cx.set_global(ResidentController(controller.clone()));
            controller.update(cx, |this, _| this.history_database = Some(directory.join("history.sqlite3")));
            let owner = controller.downgrade();
            cx.spawn(async move |cx| {
                let checked = async {
                    for profile in [CaptureOutputProfile::SaveOnly, CaptureOutputProfile::CopyOnly, CaptureOutputProfile::SaveAndCopy] {
                        owner.update(cx, |this, cx| {
                            let shot = CapturedImage {
                                desktop_layout: None, display_id: "fixture".into(), window_id: None, width: 2, height: 2,
                                pixels: Arc::new(image::RgbaImage::from_pixel(2, 2, image::Rgba([91, 42, 17, 255]))),
                                png_path: directory.join(match profile { CaptureOutputProfile::CopyOnly => "copy-only.png", CaptureOutputProfile::SaveOnly => "save-only.png", _ => "save-and-copy.png" }),
                                elapsed_ms: 0, source_format: app_core::PixelFormat::Rgba8UnormSrgb, display_geometry: None };
                            this.last_saved = Some(directory.join("old.png"));
                            // The job's captured profile must win over later settings values.
                            this.output_profile = CaptureOutputProfile::AnnotateFirst;
                            let render = render_thumbnail(&shot);
                            this.finish_quick_capture(vec![shot], render, profile, cx);
                        }).map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                            if owner.update(cx, |this, _| !this.copying && !this.saving).map_err(|e| e.to_string())? { break; }
                            if deadline.elapsed().as_secs() > 5 { return Err("output timed out".to_string()); }
                        }
                        let state = owner.update(cx, |this, _| (this.last_saved.is_some(), this.last_capture.is_some())).map_err(|e| e.to_string())?;
                        if state != (profile.saves(), !profile.saves()) { return Err("incorrect output retention state".into()); }
                        if profile == CaptureOutputProfile::SaveOnly && unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() } != before { return Err("Save only changed clipboard".into()); }
                    }
                    owner.update(cx, |this, cx| this.show_control(cx)).map_err(|e| e.to_string())?;
                    let started = std::time::Instant::now();
                    loop {
                        cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                        if owner.update(cx, |this, _| this.control.is_some() && !this.switching_graphics).map_err(|e| e.to_string())? { break; }
                        if started.elapsed().as_secs() > 8 { return Err("control window timed out".into()); }
                    }
                    let before_edit = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
                    for region in [false, true] {
                        owner.update(cx, |this, cx| {
                            let shot = CapturedImage {
                                desktop_layout: None, display_id: u64::from(cx.primary_display().unwrap().id()).to_string(), window_id: None, width: 2, height: 2,
                                pixels: Arc::new(image::RgbaImage::from_pixel(2, 2, image::Rgba([91, 42, 17, 255]))),
                                png_path: directory.join("annotate-first.png"), elapsed_ms: 0, source_format: app_core::PixelFormat::Rgba8UnormSrgb, display_geometry: None };
                            if region {
                                this.save_selection(shot, app_core::PixelRegion { x: 0, y: 0, width: 1, height: 2 }, CaptureOutputProfile::AnnotateFirst, cx);
                            } else {
                                let render = render_frame(&shot);
                                this.finish_quick_capture(vec![shot], render, CaptureOutputProfile::AnnotateFirst, cx);
                            }
                        }).map_err(|e| e.to_string())?;
                        let started = std::time::Instant::now();
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                            if owner.update(cx, |this, _| this.editor.is_some() && !this.capturing).map_err(|e| e.to_string())? { break; }
                            if started.elapsed().as_secs() > 8 { return Err("annotate-first editor timed out".into()); }
                        }
                        owner.update(cx, |this, cx| {
                            assert!(!this.copying && !this.saving && this.last_capture.is_none());
                            assert_eq!(this.last_saved.as_ref(), Some(&directory.join("save-and-copy.png")));
                            this.close_editor(cx);
                        }).map_err(|e| e.to_string())?;
                        let started = std::time::Instant::now();
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                            if owner.update(cx, |this, _| this.editor.is_none() && !this.editor_closing).map_err(|e| e.to_string())? { break; }
                            if started.elapsed().as_secs() > 8 { return Err("editor cancel timed out".into()); }
                        }
                        if unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() } != before_edit { return Err("Annotate first changed clipboard".into()); }
                        if directory.join("annotate-first.png").exists() { return Err("Annotate first saved source pixels".into()); }
                    }
                    Ok(())
                }.await;
                *report.lock().unwrap() = Some(checked); cx.update(close_application);
            }).detach();
        });
        result
            .lock()
            .unwrap()
            .take()
            .expect("output mode test did not finish")
            .unwrap();
        assert!(root.join("save-only.png").exists());
        assert!(!root.join("copy-only.png").exists());
        assert_eq!(
            app_core::capture_history_page(&root.join("history.sqlite3"), None)
                .unwrap()
                .len(),
            2
        );
        assert_ne!(
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() },
            before
        );
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "runs the native headless executor with synthetic history; no windows or clipboard writes"]
    fn history_filters_cancel_stale_requests_without_opening_windows() {
        let errors = track_gui_errors();
        let history_errors = errors.clone();
        let root = std::env::temp_dir().join(format!(
            "shotlet-history-ui-{}-{}",
            std::process::id(),
            probe_timestamp()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let capture = root.join("capture.png");
        let imported = root.join("import.png");
        image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 20, 110, 255]))
            .save(&capture)
            .unwrap();
        image::RgbaImage::new(3, 2).save(&imported).unwrap();
        let capture_bytes = std::fs::read(&capture).unwrap();
        let import_bytes = std::fs::read(&imported).unwrap();
        let export_directory = root.join("exported");
        std::fs::create_dir_all(&export_directory).unwrap();
        let database = root.join("history.sqlite3");
        app_core::record_saved_capture(&database, &capture).unwrap();
        app_core::import_capture_files(&database, std::slice::from_ref(&imported)).unwrap();
        let clipboard =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui::Application::with_platform(gpui_platform::current_platform(false)).with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                controller.update(cx, |this, cx| {
                    this.history_database = Some(database);
                    cx.notify();
                });
                cx.spawn(async move |cx| {
                    let checked: Result<(), String> = async {
                        // Native startup enumeration can log access errors for unrelated protected windows.
                        let startup = std::time::Instant::now();
                        while controller.update(cx, |this, _| this.refreshing) {
                            if startup.elapsed().as_secs() > 8 {
                                return Err("Startup enumeration timed out".into());
                            }
                            cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                        }
                        history_errors.store(0, std::sync::atomic::Ordering::Relaxed);
                        controller.update(cx, |this, cx| {
                            this.history_visible = true;
                            this.refresh_history(None, cx);
                            this.set_history_filter(app_core::HistoryFilter::Captures, cx);
                            this.set_history_filter(app_core::HistoryFilter::Imports, cx);
                            this.set_history_query("capture".into(), cx);
                            this.set_history_query("import".into(), cx);
                            assert!(workspace::valid_search("Grüße 😀"));
                            assert!(!workspace::valid_search("line\nbreak"));
                            assert!(!workspace::valid_search(&"x".repeat(513)));
                            Ok::<_, String>(())
                        })?;
                        for phase in 0..5 {
                            if phase > 0 {
                                controller.update(cx, |this, cx| {
                                    if phase == 1 {
                                        this.set_history_filter(
                                            app_core::HistoryFilter::Captures,
                                            cx,
                                        );
                                        let cancel = this
                                            .history_cancel
                                            .clone()
                                            .ok_or("Missing active history cancellation")?;
                                        this.hide_history(cx);
                                        this.refresh_history(None, cx);
                                        if !cancel.load(std::sync::atomic::Ordering::Relaxed)
                                            || this.history_refresh_pending
                                            || !this.history_entries.is_empty()
                                            || !this.history_query.is_empty()
                                            || this.history_search_input.is_some()
                                        {
                                            return Err(
                                                "Hide history did not cancel/release its page"
                                                    .to_string(),
                                            );
                                        }
                                    } else if phase == 2 {
                                        this.history_visible = true;
                                        this.refresh_history(None, cx);
                                    } else if phase == 3 {
                                        let revision = this.history_revision;
                                        this.select_history_page(revision, cx);
                                        if this.history_selected.len() != 1 {
                                            return Err(
                                                "Select all did not select the displayed page"
                                                    .into(),
                                            );
                                        }
                                        this.remove_history_captures(
                                            this.history_selected.clone(),
                                            cx,
                                        );
                                        this.refresh_history(None, cx);
                                        if !this.history_mutating || !this.history_refresh_pending {
                                            return Err(
                                                "Bulk removal did not coalesce a pending refresh"
                                                    .into(),
                                            );
                                        }
                                    } else {
                                        this.history_mutating = true;
                                        this.refresh_history(None, cx);
                                        this.finish_history_mutation(false, cx);
                                        if this.history_mutating || this.history_refresh_pending || !this.history_loading {
                                            return Err("Canceled/failed metadata write stranded its pending refresh".into());
                                        }
                                    }
                                    Ok(())
                                })?;
                            }
                            let deadline = std::time::Instant::now();
                            loop {
                                if controller.update(cx, |this, _| {
                                    !this.history_loading
                                        && !this.capturing
                                        && !this.history_mutating
                                        && !this.history_refresh_pending
                                        && !this.refreshing
                                        && this.history_thumb_loading.is_none()
                                }) {
                                    break;
                                }
                                if deadline.elapsed().as_secs() > 8 {
                                    return Err("History filter test timed out".into());
                                }
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(20))
                                    .await;
                            }
                            controller.update(cx, |this, cx| {
                                let expected = if phase == 0 {
                                    "import.png"
                                } else {
                                    "capture.png"
                                };
                                if phase == 1 {
                                    if this.history_visible
                                        || !this.history_entries.is_empty()
                                        || !this.history_status.is_empty()
                                        || this.history_preview.is_some()
                                        || this.history_preview_cancel.is_some()
                                        || !this.history_preview_status.is_empty()
                                        || !this.history_thumbs.is_empty()
                                        || this.history_thumb_loading.is_some()
                                        || !this.history_thumb_failed.is_empty()
                                    {
                                        return Err(
                                            "A hidden history request applied stale rows/status"
                                                .into(),
                                        );
                                    }
                                } else if phase >= 3 {
                                    if !this.history_entries.is_empty()
                                        || !this.history_selected.is_empty()
                                        || !this.history_action_status.contains("Removed 1")
                                    {
                                        return Err(
                                            "Bulk removal did not refresh/clear the selected page"
                                                .into(),
                                        );
                                    }
                                } else if this.history_entries.len() != 1
                                    || this.history_entries[0].path.file_name().unwrap() != expected
                                {
                                    return Err("History applied an obsolete filter result".into());
                                }
                                if this.history_cancel.is_some()
                                    || this.graphics
                                    || !cx.windows().is_empty()
                                {
                                    return Err(
                                        "History retained work or opened a graphics window".into(),
                                    );
                                }
                                if phase == 0 {
                                    let revision = this.history_revision;
                                    let id = this.history_entries[0].id;
                                    this.toggle_history_selection(id, revision.wrapping_sub(1), cx);
                                    if !this.history_selected.is_empty() {
                                        return Err(
                                            "Stale selection changed the current page".into()
                                        );
                                    }
                                    this.toggle_history_selection(id, revision, cx);
                                    if this.history_selected != vec![id] {
                                        return Err("Row selection failed".into());
                                    }
                                    this.toggle_history_selection(id, revision, cx);
                                    if !this.history_selected.is_empty() {
                                        return Err("Row deselection failed".into());
                                    }
                                    this.relink_history_image(id, revision.wrapping_sub(1), cx);
                                    this.relink_history_image(i64::MAX, revision, cx);
                                    if this.history_mutating {
                                        return Err("A stale/missing entry opened the relink picker".into());
                                    }
                                    this.history_mutating = true;
                                    this.relink_history_image(id, revision, cx);
                                    this.set_history_filter(app_core::HistoryFilter::Captures, cx);
                                    this.history_mutating = false;
                                    if this.history_filter != app_core::HistoryFilter::Imports
                                        || this.history_revision != revision
                                    {
                                        return Err(
                                            "History changed filters during a metadata write"
                                                .into(),
                                        );
                                    }
                                    if !this.history_thumbs.contains_key(&id)
                                        || this.history_thumb_loading.is_some()
                                        || this.capturing
                                    {
                                        return Err(
                                            "Visible library page did not publish its thumbnail"
                                                .into(),
                                        );
                                    }
                                    this.preview_history_image(id, revision, cx);
                                    if this.capturing
                                        || this.history_preview_cancel.is_some()
                                        || this
                                            .history_preview
                                            .as_ref()
                                            .is_none_or(|(current, _)| *current != id)
                                    {
                                        return Err(
                                            "Cached thumbnail did not open the explicit preview"
                                                .into(),
                                        );
                                    }
                                    this.preview_history_image(id, revision, cx);
                                    if this.history_preview.is_some()
                                        || !this.history_thumbs.contains_key(&id)
                                    {
                                        return Err(
                                            "Hide preview dropped the visible-page thumbnail"
                                                .into(),
                                        );
                                    }
                                }
                                Ok::<_, String>(())
                            })?;
                            if phase == 2 {
                                controller.update(cx, |this, cx| {
                                    this.preview_history_image(this.history_entries[0].id, this.history_revision, cx);
                                });
                                controller.update(cx, |this, cx| {
                                    if this.capturing || this.history_preview_cancel.is_some() {
                                        return Err("Cached thumbnail started another preview job".into());
                                    }
                                    let (id, render) = this.history_preview.as_ref().ok_or("History preview was not published")?;
                                    let bytes = render.as_bytes(0).ok_or("History preview has no pixel data")?;
                                    if bytes.len() != 2 * 3 * 4 || bytes[..4] != [110,20,7,255] {
                                        return Err("Preview resized a small source or lost BGRA color order".into());
                                    }
                                    let id = *id;
                                    let released = Arc::downgrade(render);
                                    this.preview_history_image(id, this.history_revision, cx);
                                    if this.history_preview.is_some()
                                        || this.history_preview_cancel.is_some()
                                        || !this.history_preview_status.is_empty()
                                    {
                                        return Err("Hide preview retained its image/job/status".into());
                                    }
                                    if released.upgrade().is_none() || !this.history_thumbs.contains_key(&id)
                                    {
                                        return Err("Hide preview released the visible-page thumbnail".into());
                                    }
                                    Ok::<_, String>(())
                                })?;
                                controller.update(cx, |this, cx| {
                                    this.saving = true;
                                    this.begin_history_export(vec![this.history_entries[0].path.clone()], export_directory.clone(), this.history_revision, cx);
                                });
                                let started = std::time::Instant::now();
                                while controller.update(cx, |this, _| this.saving) {
                                    if started.elapsed().as_secs() > 8 { return Err("Selected export timed out".into()); }
                                    cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                                }
                                controller.update(cx, |this, _| {
                                    if this.history_export_cancel.is_some() || !this.save_status.starts_with("Exported 1")
                                        || this.last_saved.is_some() || this.last_capture.is_some() {
                                        return Err("Selected export lost its result or changed the last capture".into());
                                    }
                                    Ok::<_, String>(())
                                })?;
                            }
                        }
                        controller.update(cx, |this, cx| this.hide_history(cx));
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("History filter test did not finish")
            .unwrap();
        assert_eq!(std::fs::read(&capture).unwrap(), capture_bytes);
        assert_eq!(std::fs::read(&imported).unwrap(), import_bytes);
        assert_eq!(
            std::fs::read(root.join("exported/capture.png")).unwrap(),
            capture_bytes
        );
        assert_eq!(std::fs::read_dir(root.join("exported")).unwrap().count(), 1);
        let remaining =
            app_core::capture_history_page(&root.join("history.sqlite3"), None).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].path, imported);
        assert_eq!(
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() },
            clipboard
        );
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "native headless upload UI with a synthetic PNG and loopback server; no clipboard writes"]
    fn manual_upload_keeps_clipboard_and_capture_unchanged() {
        use std::io::{Read, Write};
        let errors = track_gui_errors();
        let event_errors = errors.clone();
        let root = std::env::temp_dir().join(format!(
            "shotlet-upload-ui-{}-{}",
            std::process::id(),
            probe_timestamp()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("saved.png");
        image::RgbaImage::new(3, 2).save(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let source = path.clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let config = root.join("destination.json");
        std::fs::write(&config, format!(r#"{{"url":"http://{}/upload","field":"file","json_pointer":"/url","allow_http":true}}"#, listener.local_addr().unwrap())).unwrap();
        let destination = app_core::UploadDestination::load(&config).unwrap();
        let server = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && started.elapsed().as_secs() < 5 =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(1))
                    }
                    error => panic!("Synthetic upload accept failed: {error:?}"),
                }
            };
            // Windows and BSD sockets inherit O_NONBLOCK from the listener.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            stream
                .set_write_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let mut headers = Vec::new();
            let mut byte = [0];
            while !headers.ends_with(b"\r\n\r\n") {
                assert!(headers.len() < 8192);
                stream.read_exact(&mut byte).unwrap();
                headers.push(byte[0]);
            }
            let headers = String::from_utf8(headers).unwrap();
            assert!(headers.starts_with("POST /upload HTTP/1.1"));
            let length: usize = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().unwrap())
                })
                .unwrap();
            assert!(length < 8192);
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let response = r#"{"url":"https://example.invalid/share/native"}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        });
        let clipboard =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui::Application::with_platform(gpui_platform::current_platform(false))
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.spawn(async move |cx| {
                    let checked: Result<(), String> = async {
                        let started = std::time::Instant::now();
                        while controller.update(cx, |this, _| this.refreshing) {
                            if started.elapsed().as_secs() > 8 {
                                return Err("Upload fixture startup timed out".into());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                        }
                        event_errors.store(0, std::sync::atomic::Ordering::Relaxed);
                        controller.update(cx, |this, cx| {
                            this.start_upload(cx);
                            if this.upload_cancel.is_some() {
                                return Err(
                                    "Upload started without a destination/source".to_owned()
                                );
                            }
                            this.upload_destination = Some(destination);
                            this.start_upload(cx);
                            if this.upload_cancel.is_some() {
                                return Err("Upload started without a saved PNG".to_owned());
                            }
                            this.history_database =
                                Some(source.parent().unwrap().join("history.sqlite3"));
                            this.last_saved = Some(source.with_file_name("other-last.png"));
                            this.history_visible = true;
                            this.history_revision = 1;
                            this.history_entries = vec![app_core::HistoryEntry {
                                id: 7,
                                path: source.clone(),
                                width: 3,
                                height: 2,
                                created_at: Default::default(),
                                mime_type: "image/png".into(),
                                bytes: 2048,
                                details: Default::default(),
                            }];
                            this.upload_history_image(7, 0, cx);
                            this.upload_history_image(999, 1, cx);
                            this.history_loading = true;
                            this.upload_history_image(7, 1, cx);
                            this.history_loading = false;
                            this.history_mutating = true;
                            this.upload_history_image(7, 1, cx);
                            this.history_mutating = false;
                            if this.upload_cancel.is_some() {
                                return Err(
                                    "Stale, missing or busy history entry started an upload".into(),
                                );
                            }
                            this.upload_history_image(7, 1, cx);
                            this.upload_history_image(7, 1, cx);
                            Ok(())
                        })?;
                        let started = std::time::Instant::now();
                        while controller.update(cx, |this, _| this.upload_cancel.is_some()) {
                            if started.elapsed().as_secs() > 8 {
                                controller.update(cx, |this, cx| this.cancel_upload(cx));
                                return Err("Upload UI timed out".into());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                        }
                        controller.update(cx, |this, cx| {
                            if this.upload_url.as_deref()
                                != Some("https://example.invalid/share/native")
                                || !this.upload_status.starts_with("Uploaded saved.png")
                                || this.last_saved.as_ref()
                                    != Some(&source.with_file_name("other-last.png"))
                                || this.last_capture.is_some()
                                || !cx.windows().is_empty()
                                || this.graphics
                            {
                                return Err(format!(
                                    "Upload UI did not preserve state or publish its link: {}",
                                    this.upload_status
                                ));
                            }
                            Ok(())
                        })?;
                        controller.update(cx, |this, cx| {
                            this.upload_history_visible = true;
                            this.refresh_upload_history(None, cx);
                            this.hide_upload_history(cx);
                            this.upload_history_visible = true;
                            this.refresh_upload_history(None, cx);
                        });
                        for phase in 0..2 {
                            let started = std::time::Instant::now();
                            while controller.update(cx, |this, _| this.upload_history_loading) {
                                if started.elapsed().as_secs() > 8 {
                                    return Err("Upload history timed out".into());
                                }
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(20))
                                    .await;
                            }
                            controller.update(cx, |this, cx| {
                                if phase == 0 {
                                    if this.upload_history_entries.len() != 1
                                        || &*this.upload_history_entries[0].url
                                            != "https://example.invalid/share/native"
                                        || &*this.upload_history_entries[0].filename != "saved.png"
                                    {
                                        return Err(
                                            "Successful upload was not restored from history"
                                                .to_owned(),
                                        );
                                    }
                                    let id = this.upload_history_entries[0].id;
                                    this.remove_upload_entry(id, this.upload_history_revision, cx);
                                } else {
                                    if !this.upload_history_entries.is_empty()
                                        || this.history_mutating
                                    {
                                        return Err(
                                            "Upload history removal did not finish".to_owned()
                                        );
                                    }
                                    this.hide_upload_history(cx);
                                }
                                Ok(())
                            })?;
                        }
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        server.join().unwrap();
        result
            .lock()
            .unwrap()
            .take()
            .expect("Upload UI did not finish")
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert!(
            app_core::upload_history_page(&root.join("history.sqlite3"), None, || false)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() },
            clipboard
        );
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens a real fullscreen annotation overlay; clipboard is not modified"]
    fn direct_edit_selection_cancel_has_no_output_side_effects() {
        let errors = track_gui_errors();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/captures/direct-edit-{}",
            probe_timestamp()
        ));
        let directory = root.clone();
        let clipboard =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        let (application, fonts) = {
            let platform = gpui_platform::current_platform(false);
            let fonts = caption::CaptionFonts(platform.text_system());
            (
                gpui::Application::with_platform(platform).with_assets(assets::AppAssets),
                fonts,
            )
        };
        application
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_global(fonts);
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                controller.update(cx, |this, _| {
                    this.history_database = Some(directory.join("history.sqlite3"));
                    this.output_directory = Some(directory);
                    this.backend = XcapBackend::new(this.output_directory.as_ref().unwrap());
                });
                let style_fonts = cx.global::<caption::CaptionFonts>().0.clone();
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let checked = async {
                        cx.background_spawn(async move {
                            let mut masks = Vec::new();
                            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                                let asset = caption::rasterize(style_fonts.as_ref(), "Style 123".into(), caption::TextStyle { size: 24, color: 0x22c55e, bold, italic, font: None }, || false)?;
                                if asset.bold != bold || asset.italic != italic || asset.stamp.width > 1024 || asset.stamp.height > 128 || asset.bytes() > 4 * 1024 * 1024 {
                                    return Err("Native text style lost metadata or exceeded its admission bounds".to_string());
                                }
                                masks.push(asset.stamp.mask);
                            }
                            if (1..masks.len()).any(|index| masks[..index].contains(&masks[index])) {
                                return Err("Native style variants did not change the shaped glyphs".to_string());
                            }
                            let single = caption::rasterize(style_fonts.as_ref(), "Row".into(), caption::TextStyle { size: 16, color: 0x22c55e, ..Default::default() }, || false)?;
                            for (text, rows) in [("Row\n\nRow", 3), ("Row\n", 2)] {
                                let block = caption::rasterize(style_fonts.as_ref(), text.into(), caption::TextStyle { size: 16, color: 0x22c55e, ..Default::default() }, || false)?;
                                let row_bytes = single.stamp.mask.len();
                                if block.stamp.width != single.stamp.width || block.stamp.height != single.stamp.height * rows
                                    || block.stamp.mask[..row_bytes] != *single.stamp.mask
                                    || block.stamp.mask[row_bytes..2*row_bytes].iter().any(|alpha| *alpha != 0)
                                    || (rows == 3 && block.stamp.mask[2*row_bytes..] != *single.stamp.mask)
                                {
                                    return Err("Native multiline layout did not preserve blank/trailing rows or glyph pixels".to_string());
                                }
                            }
                            for (text, size) in [("A\nB\nC\nD\nE", 16), ("Row\nRow\nRow\nRow", 36)] {
                                if caption::rasterize(style_fonts.as_ref(), text.into(), caption::TextStyle { size, ..Default::default() }, || false).is_ok() {
                                    return Err("Native multiline rasterization exceeded its line/mask limits".to_string());
                                }
                            }
                            Ok::<_, String>(())
                        }).await?;
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, _| !this.refreshing)
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 8 {
                                return Err("control startup timed out".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                        }
                        owner
                            .update(cx, |this, cx| this.select_region_to_edit(cx))
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, _| this.preview_active && !this.capturing)
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 8 {
                                return Err("direct editor startup timed out".into());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                        }
                        let overlay = owner
                            .update(cx, |this, _| this.overlays[0])
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            if overlay
                                .update(cx, |overlay, window, cx| {
                                    let editor = overlay.editor.clone().unwrap();
                                    editor.update(cx, |editor, cx| {
                                        editor.source_effects_probe(window, cx)
                                    })
                                })
                                .map_err(|e| e.to_string())??
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 8 {
                                return Err("source effect preview timed out".into());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(40))
                            .await;
                        owner
                            .update(cx, |this, cx| this.cancel_overlays(cx))
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            let ready = owner
                                .update(cx, |this, cx| {
                                    !this.editor_closing
                                        && this.editor.is_none()
                                        && !this.switching_graphics
                                        && !this.graphics
                                        && cx.windows().is_empty()
                                })
                                .map_err(|e| e.to_string())?;
                            if ready {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 5 {
                                return Err("editor cancel timed out".into());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                        }
                        let unchanged = owner
                            .update(cx, |this, _| {
                                this.last_capture.is_none()
                                    && this.last_saved.is_none()
                                    && !this.saving
                                    && !this.copying
                                    && !this.edit_selection
                            })
                            .map_err(|e| e.to_string())?;
                        if !unchanged {
                            return Err("direct edit changed output state".into());
                        }
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(close_application);
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("direct edit test did not finish")
            .unwrap();
        assert!(
            !root.exists(),
            "unmodified source or selection was written to disk"
        );
        assert_eq!(
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() },
            clipboard
        );
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens an editor and replaces clipboard with a tiny redacted fixture"]
    fn redaction_editor_opens_and_exports_copy() {
        let errors = track_gui_errors();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/captures/redaction-test-{}",
            probe_timestamp()
        ));
        let output = root.clone();
        std::fs::create_dir_all(&root).unwrap();
        let selected_path = root.join("selected.png");
        image::RgbaImage::from_pixel(4, 3, image::Rgba([211, 109, 37, 255]))
            .save(&selected_path)
            .unwrap();
        let selected_original = std::fs::read(&selected_path).unwrap();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                controller.update(cx, |this, cx| {
                    this.output_directory = Some(output.clone());
                    this.history_database = Some(output.join("history.sqlite3"));
                    this.last_capture = Some(CapturedImage {
                        desktop_layout: None,
                        display_id: "fixture".into(),
                        window_id: None,
                        width: 4,
                        height: 3,
                        pixels: Arc::new(image::RgbaImage::from_pixel(
                            4,
                            3,
                            image::Rgba([17, 42, 91, 255]),
                        )),
                        png_path: output.join("source.png"),
                        elapsed_ms: 0,
                        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                        display_geometry: None,
                    });
                    this.show_control(cx);
                });
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let checked = async {
                        for phase in 0..3 {
                            let started = std::time::Instant::now();
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(20))
                                    .await;
                                let ready = owner
                                    .update(cx, |this, _| match phase {
                                        0 => this.control.is_some() && !this.switching_graphics,
                                        1 => this.editor.is_some() && !this.capturing,
                                        _ => {
                                            !this.capturing
                                                && !this.copying
                                                && !this.saving
                                                && this.last_saved.is_some()
                                        }
                                    })
                                    .map_err(|e| e.to_string())?;
                                if ready {
                                    break;
                                }
                                if started.elapsed().as_secs() > 8 {
                                    return Err(format!("editor phase {phase} timed out"));
                                }
                            }
                            owner
                                .update(cx, |this, cx| match phase {
                                    0 => this.open_history_editor(
                                        this.output_directory
                                            .as_ref()
                                            .unwrap()
                                            .join("selected.png"),
                                        cx,
                                    ),
                                    1 => this.export_redaction(
                                        this.editor.unwrap().read(cx).unwrap().source.clone(),
                                        vec![app_core::PixelRegion {
                                            x: 0,
                                            y: 0,
                                            width: 2,
                                            height: 2,
                                        }],
                                        None,
                                        None,
                                        Vec::new(),
                                        Vec::new(),
                                        None,
                                        Vec::new(),
                                        Vec::new(),
                                        OutputMode::SaveAndCopy,
                                        cx,
                                    ),
                                    _ => {}
                                })
                                .map_err(|e| e.to_string())?;
                        }
                        owner
                            .update(cx, |this, _| this.last_saved.clone().unwrap())
                            .map_err(|e| e.to_string())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(close_application);
                })
                .detach();
            });
        let path = result
            .lock()
            .unwrap()
            .take()
            .expect("editor test did not finish")
            .unwrap();
        let image = image::open(path).unwrap().into_rgba8();
        assert_eq!(*image.get_pixel(0, 0), image::Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(3, 2), image::Rgba([211, 109, 37, 255]));
        assert_eq!(std::fs::read(selected_path).unwrap(), selected_original);
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens real fullscreen overlays from the tray state with synthetic pixels; no capture, file or clipboard output"]
    fn first_overlay_from_the_tray_stays_open_and_follows_real_geometry_changes() {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_test_writer()
            .try_init()
            .unwrap();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let checked: Result<(), String> = async {
                        let pause = |cx: &mut gpui::AsyncApp, ms| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(ms))
                        };
                        // Every round starts without any window, like Print Screen from the tray.
                        for round in 0..3 {
                            cx.update(|cx| {
                                cx.request_windowing(gpui::WindowingRequest::Windowed(
                                    gpui::GraphicalEnvironment::detect(),
                                ))
                            })
                            .await
                            .map_err(|e| e.to_string())?;
                            owner
                                .update(cx, |this, cx| {
                                    this.graphics = true;
                                    let mut renders = HashMap::new();
                                    let shots: Vec<_> = cx
                                        .displays()
                                        .iter()
                                        .map(|display| {
                                            let id = u64::from(display.id()).to_string();
                                            let shot = CapturedImage {
                                                desktop_layout: None,
                                                png_path: format!("synthetic-{id}.png").into(),
                                                display_id: id,
                                                window_id: None,
                                                width: 640,
                                                height: 360,
                                                pixels: Arc::new(image::RgbaImage::from_pixel(
                                                    640,
                                                    360,
                                                    image::Rgba([60, 110, 170, 255]),
                                                )),
                                                elapsed_ms: 0,
                                                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                                                display_geometry: None,
                                            };
                                            renders.insert(shot.png_path.clone(), render_frame(&shot));
                                            shot
                                        })
                                        .collect();
                                    let setup = SelectionSetup {
                                        // A real click during the test must not finish the selection.
                                        profile: CaptureOutputProfile::AnnotateFirst,
                                        ..Default::default()
                                    };
                                    this.show_overlays(OverlayMode::Fullscreen, &shots, &renders, setup, cx);
                                })
                                .map_err(|e| e.to_string())?;
                            pause(cx, 500).await;
                            owner
                                .update(cx, |this, cx| {
                                    let displays = cx.displays().len();
                                    if !this.preview_active || this.live_overlay_count(cx) != displays {
                                        return Err(format!(
                                            "round {round}: overlay closed itself: {}",
                                            this.capture_status
                                        ));
                                    }
                                    for handle in &this.overlays {
                                        handle
                                            .update(cx, |overlay, window, _| {
                                                (window.bounds() == overlay.bounds
                                                    && overlay.editor.is_some())
                                                .then_some(())
                                                .ok_or("overlay does not cover its display")
                                            })
                                            .map_err(|e| e.to_string())??;
                                    }
                                    Ok(())
                                })
                                .map_err(|e| e.to_string())??;
                            // A window that leaves its display extent still ends the selection.
                            if round == 2 {
                                owner
                                    .update(cx, |this, cx| {
                                        this.overlays[0].update(cx, |_, window, _| {
                                            window.resize(size(px(800.), px(600.)))
                                        })
                                    })
                                    .map_err(|e| e.to_string())?
                                    .map_err(|e| e.to_string())?;
                                pause(cx, 300).await;
                                let status = owner
                                    .update(cx, |this, _| {
                                        (!this.preview_active).then(|| this.capture_status.clone())
                                    })
                                    .map_err(|e| e.to_string())?;
                                if !status.is_some_and(|s| s.contains("display geometry changed")) {
                                    return Err("resized overlay kept its selection".into());
                                }
                            } else {
                                owner
                                    .update(cx, |this, cx| this.cancel_overlays(cx))
                                    .map_err(|e| e.to_string())?;
                            }
                            let deadline = std::time::Instant::now();
                            while !owner
                                .update(cx, |this, cx| {
                                    !this.switching_graphics && !this.graphics && cx.windows().is_empty()
                                })
                                .map_err(|e| e.to_string())?
                            {
                                if deadline.elapsed().as_secs() > 5 {
                                    return Err("cancel did not return to the tray state".into());
                                }
                                pause(cx, 20).await;
                            }
                        }
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("tray overlay test did not finish")
            .unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "optimized timing of reused fullscreen overlays with synthetic pixels; no capture, file or clipboard output"]
    fn overlay_toolbar_presentation_cost() {
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                // Keep the hidden windows between rounds, as with an open control window.
                controller.update(cx, |this, _| {
                    this.resident = false;
                    this.graphics = true;
                });
                cx.spawn(async move |cx| {
                    let checked: Result<[Vec<f64>; 2], String> = async {
                        let mut samples = [Vec::new(), Vec::new()];
                        for round in 0..42 {
                            let kind = round % 2;
                            let probe = RegionLatencyProbe {
                                started: std::time::Instant::now(),
                                events: Arc::new(Mutex::new(Vec::new())),
                            };
                            let (pixels, displays) = cx.update(|cx| {
                                let mut renders = HashMap::new();
                                let shots: Vec<_> = cx
                                    .displays()
                                    .iter()
                                    .map(|display| {
                                        let id = u64::from(display.id()).to_string();
                                        let shot = CapturedImage {
                                            desktop_layout: None,
                                            png_path: format!("synthetic-{id}.png").into(),
                                            display_id: id,
                                            window_id: None,
                                            width: 2560,
                                            height: 1440,
                                            pixels: Arc::new(image::RgbaImage::from_pixel(
                                                2560,
                                                1440,
                                                image::Rgba([60, 110, 170, 255]),
                                            )),
                                            elapsed_ms: 0,
                                            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                                            display_geometry: None,
                                        };
                                        renders.insert(shot.png_path.clone(), render_frame(&shot));
                                        shot
                                    })
                                    .collect();
                                let pixels = Arc::downgrade(&shots[0].pixels);
                                let started = RegionLatencyProbe {
                                    started: std::time::Instant::now(),
                                    ..probe.clone()
                                };
                                cx.set_global(started);
                                controller.update(cx, |this, cx| {
                                    let setup = SelectionSetup {
                                        tool: (kind == 0).then_some(tools::ScreenTool::Measure),
                                        profile: CaptureOutputProfile::AnnotateFirst,
                                        ..Default::default()
                                    };
                                    this.show_overlays(
                                        OverlayMode::Fullscreen,
                                        &shots,
                                        &renders,
                                        setup,
                                        cx,
                                    )
                                });
                                (pixels, shots.len())
                            });
                            let deadline = std::time::Instant::now();
                            loop {
                                let done: Vec<_> = probe
                                    .events
                                    .lock()
                                    .unwrap()
                                    .iter()
                                    .filter(|(stage, _)| *stage == "overlay_second_callback")
                                    .map(|(_, at)| *at)
                                    .collect();
                                if done.len() == displays {
                                    // The first round of each kind also creates windows or shaders.
                                    if round > 1 {
                                        samples[kind].push(done.into_iter().fold(0., f64::max));
                                    }
                                    break;
                                }
                                if deadline.elapsed().as_secs() > 5 {
                                    return Err(format!("round {round} was not presented"));
                                }
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(2))
                                    .await;
                            }
                            controller.update(cx, |this, cx| this.close_overlays(cx));
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(60))
                                .await;
                            if pixels.upgrade().is_some() {
                                return Err(format!("round {round} kept its frozen pixels"));
                            }
                        }
                        Ok(samples)
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        let samples = result
            .lock()
            .unwrap()
            .take()
            .expect("timing did not finish")
            .unwrap();
        for (name, mut values) in ["picking only", "with toolbar"].into_iter().zip(samples) {
            values.sort_by(f64::total_cmp);
            println!(
                "{name}: n={} p50={:.1} max={:.1} ms to the second frame",
                values.len(),
                values[values.len() / 2],
                values[values.len() - 1]
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens one real region overlay after a countdown; no file or clipboard output"]
    fn delayed_region_can_cancel_and_complete() {
        let errors = track_gui_errors();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let checked = async {
                        owner
                            .update(cx, |this, cx| {
                                this.start_delayed_region(cx);
                                assert!(this.capture_delay.is_some());
                                this.cancel_capture_delay(cx);
                            })
                            .map_err(|e| e.to_string())?;
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(3100))
                            .await;
                        let canceled = owner
                            .update(cx, |this, cx| {
                                this.capture_delay.is_none()
                                    && !this.capturing
                                    && !this.graphics
                                    && cx.windows().is_empty()
                            })
                            .map_err(|e| e.to_string())?;
                        if !canceled {
                            return Err("canceled countdown started capture".to_string());
                        }
                        owner
                            .update(cx, |this, cx| this.start_delayed_region(cx))
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                            if owner
                                .update(cx, |this, cx| {
                                    this.capture_delay.is_none()
                                        && this.preview_active
                                        && this.live_overlay_count(cx) > 0
                                })
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 8 {
                                return Err("countdown did not open region selection".into());
                            }
                        }
                        owner
                            .update(cx, |this, cx| this.close_overlays(cx))
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                            if owner
                                .update(cx, |this, cx| {
                                    !this.switching_graphics
                                        && !this.graphics
                                        && cx.windows().is_empty()
                                })
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 5 {
                                return Err("cancel did not detach graphics".into());
                            }
                        }
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("countdown test did not finish")
            .unwrap();
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "captures the real desktop and opens/cancels region overlays 101 times; release measurement only"]
    fn resident_region_latency() {
        if cfg!(debug_assertions) {
            panic!("run this measurement with --release");
        }
        let errors = track_gui_errors();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        let output = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/captures/region-latency-{}",
            probe_timestamp()
        ));
        let destination = output.clone();
        let clipboard =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        gpui_platform::application().with_assets(assets::AppAssets).with_windowing(gpui::WindowingRequest::Headless).run(move |cx| {
            cx.set_quit_mode(gpui::QuitMode::Explicit);
            let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
            cx.set_global(ResidentController(controller.clone()));
            controller.update(cx, |this, _| this.backend = XcapBackend::new(destination));
            let owner = controller.downgrade();
            cx.spawn(async move |cx| {
                let measured = async {
                    let deadline = std::time::Instant::now();
                    loop {
                        if !owner.update(cx, |this, _| this.refreshing).map_err(|e| e.to_string())? { break; }
                        if deadline.elapsed().as_secs() > 10 { return Err("metadata timeout".to_string()); }
                        cx.background_executor().timer(std::time::Duration::from_millis(5)).await;
                    }
                    let displays = owner.update(cx, |this, _| this.xcap_displays.clone()).map_err(|e| e.to_string())?;
                    if displays.is_empty() { return Err("no displays available".to_string()); }
                    let mut samples = Vec::new();
                    for cycle in 0..101 {
                        let probe = RegionLatencyProbe { started: std::time::Instant::now(), events: Arc::new(Mutex::new(Vec::new())) };
                        owner.update(cx, |this, cx| {
                            if !this.hotkey.as_ref().is_some_and(|key| key.is_registered("Ctrl+Shift+R", app_core::CaptureCommand::Region)) {
                                return Err("region hotkey is unavailable; no input injected".to_string());
                            }
                            cx.set_global(probe.clone());
                            Ok(())
                        }).map_err(|e| e.to_string())??;
                        send_region_probe_hotkey().map_err(|error| format!("cycle {cycle}: {error}"))?;
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_millis(2)).await;
                            let count = probe.events.lock().unwrap().iter().filter(|(stage, _)| *stage == "overlay_second_callback").count();
                            if count == displays.len() { break; }
                            if probe.started.elapsed().as_secs() > 10 {
                                let status = owner.update(cx, |this, _| this.capture_status.clone()).unwrap_or_default();
                                return Err(format!("region cycle {cycle} timed out: {status}"));
                            }
                        }
                        let compositor_probe = probe.clone();
                        cx.background_spawn(async move {
                            app_core::wait_for_desktop_compositor().map_err(|e| e.to_string())?;
                            compositor_probe.mark("compositor_complete_proxy");
                            Ok::<_, String>(())
                        }).await?;
                        let overlays = owner.update(cx, |this, _| this.overlays.clone()).map_err(|e| e.to_string())?;
                        if overlays.len() != displays.len() { return Err("missing display overlay".to_string()); }
                        for handle in &overlays {
                            let valid = handle.update(cx, |overlay, window, cx| {
                                let Some(editor) = &overlay.editor else { return false; };
                                let snapshot = &editor.read(cx).source;
                                let viewport = window.viewport_size();
                                overlay.active
                                    && (f32::from(viewport.width) * window.scale_factor() - snapshot.width as f32).abs() <= 1.0
                                    && (f32::from(viewport.height) * window.scale_factor() - snapshot.height as f32).abs() <= 1.0
                                    && window.bounds().origin == overlay.bounds.origin
                            }).map_err(|e| e.to_string())?;
                            if !valid { return Err(format!("overlay geometry/snapshot mismatch in cycle {cycle}")); }
                        }
                        probe.mark("geometry_checked");
                        samples.push(probe.events.lock().unwrap().clone());
                        // Route cancellation through the rendered overlay's action listener.
                        overlays[0].update(cx, |_, window, cx| window.dispatch_action(Box::new(CloseOverlay), cx)).map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_millis(5)).await;
                            if owner.update(cx, |this, cx| !this.switching_graphics && !this.graphics && cx.windows().is_empty()).map_err(|e| e.to_string())? { break; }
                            if deadline.elapsed().as_secs() > 10 { return Err(format!("cancel action/detach timeout in cycle {cycle}")); }
                        }
                        if unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() } != clipboard {
                            return Err("region cancel changed clipboard (or external clipboard activity)".into());
                        }
                    }
                    Ok((displays, samples))
                }.await;
                *report.lock().unwrap() = Some(measured);
                cx.update(|cx| cx.quit());
            }).detach();
        });
        let (displays, samples) = result
            .lock()
            .unwrap()
            .take()
            .expect("region probe did not finish")
            .unwrap();
        assert_eq!(
            errors.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "GPUI logged region lifecycle errors"
        );
        assert!(!output.exists(), "canceled previews wrote files");
        let displays = displays
            .iter()
            .map(|d| {
                format!(
                    "{{\"width\":{},\"height\":{},\"scale\":{}}}",
                    d.width, d.height, d.scale_factor
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let rows = samples
            .iter()
            .enumerate()
            .map(|(cycle, events)| {
                let events = events
                    .iter()
                    .map(|(stage, ms)| format!("{{\"stage\":\"{stage}\",\"elapsed_ms\":{ms}}}"))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{{\"cycle\":{cycle},\"events\":[{events}]}}")
            })
            .collect::<Vec<_>>()
            .join(",\n");
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/performance/region-latency.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("{{\"scenario\":\"injected native region hotkey to compositor proxy\",\"displays\":[{displays}],\"samples\":[{rows}]}}\n")).unwrap();
        let mut warm: Vec<f64> = samples[1..]
            .iter()
            .map(|events| {
                events
                    .iter()
                    .find(|(stage, _)| *stage == "compositor_complete_proxy")
                    .unwrap()
                    .1
            })
            .collect();
        warm.sort_by(f64::total_cmp);
        println!(
            "region compositor proxy: n=100 p50={:.2} p95={:.2} p99={:.2} max={:.2} ms",
            warm[49], warm[94], warm[98], warm[99]
        );
    }

    #[cfg(target_os = "windows")]
    fn probe_timestamp() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }

    #[cfg(target_os = "windows")]
    fn send_region_probe_hotkey() -> Result<(), String> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        let keys = [VK_CONTROL, VK_SHIFT, 0x52];
        let pressed: Vec<_> = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, 0x52]
            .iter()
            .copied()
            .filter(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
            .collect();
        if !pressed.is_empty() {
            return Err(format!(
                "release modifier/R keys before running the hotkey probe: {pressed:?}"
            ));
        }
        let event = |key, flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let mut inputs = Vec::new();
        inputs.extend(keys.iter().map(|key| event(*key, 0)));
        inputs.extend(keys.iter().rev().map(|key| event(*key, KEYEVENTF_KEYUP)));
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent != inputs.len() as u32 {
            let releases: Vec<_> = keys
                .iter()
                .rev()
                .map(|key| event(*key, KEYEVENTF_KEYUP))
                .collect();
            unsafe {
                SendInput(
                    releases.len() as u32,
                    releases.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                );
            }
            return Err(format!(
                "native hotkey injection failed after {sent} events"
            ));
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    pub(super) fn save_ui_probe_window(
        directory: &std::path::Path,
        filename: &str,
        window_id: &str,
    ) -> Result<(), String> {
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?; // XCap excludes this process; target only our synthetic HWND.
        use windows_sys::Win32::{
            Foundation::RECT,
            Graphics::Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, SelectObject,
            },
            Storage::Xps::PrintWindow,
            UI::WindowsAndMessaging::GetWindowRect,
        };
        const PW_RENDERFULLCONTENT: u32 = 2;
        let handle = window_id.parse::<isize>().map_err(|e| e.to_string())? as *mut _;
        // SAFETY: GDI objects are owned here, checked before use and released on every path;
        // the DIB section holds exactly width * height 32-bit pixels.
        let pixels = unsafe {
            let mut rect: RECT = std::mem::zeroed();
            if GetWindowRect(handle, &mut rect) == 0 {
                return Err("synthetic window missing".into());
            }
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            if width <= 0 || height <= 0 {
                return Err("synthetic window is empty".into());
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bits = std::ptr::null_mut();
            let bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let mut captured = None;
            if !dc.is_null() && !bitmap.is_null() && !bits.is_null() {
                let previous = SelectObject(dc, bitmap);
                if PrintWindow(handle, dc, PW_RENDERFULLCONTENT) != 0 {
                    GdiFlush();
                    let length = width as usize * height as usize * 4;
                    let mut bytes =
                        std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec();
                    for pixel in bytes.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                        pixel[3] = 255;
                    }
                    captured = image::RgbaImage::from_raw(width as u32, height as u32, bytes);
                }
                SelectObject(dc, previous);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
            captured.ok_or("synthetic window capture failed")?
        };
        pixels.save(directory.join(filename)).map_err(|e| e.to_string())
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens the editor with synthetic pixels and saves only its own window for UI inspection"]
    fn editor_toolbar_visual_probe() {
        let errors = track_gui_errors();
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-preview");
        let pixels = image::RgbaImage::from_fn(1280, 720, |x, y| {
            let color = if y < 72 {
                [226, 232, 242, 255]
            } else if x < 220 {
                [240, 244, 250, 255]
            } else if x > 280 && x < 1180 && y > 145 && y < 240 {
                [208, 226, 253, 255]
            } else if x > 280 && x < 1180 && y > 300 && y % 80 < 32 {
                [228, 235, 244, 255]
            } else {
                [252, 253, 255, 255]
            };
            image::Rgba(color)
        });
        let source = CapturedImage {
            desktop_layout: None,
            display_id: "synthetic-ui".into(),
            window_id: None,
            width: 1280,
            height: 720,
            png_path: directory.join("unused-source.png"),
            pixels: Arc::new(pixels),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        let platform = gpui_platform::current_platform(false);
        let fonts = caption::CaptionFonts(platform.text_system());
        gpui::Application::with_platform(platform)
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_global(fonts);
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                controller.update(cx, |this, cx| {
                    this.last_capture = Some(source);
                    this.output_directory = Some(directory.clone());
                    this.show_control(cx);
                });
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let checked = async {
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, _| {
                                    this.control.is_some() && !this.switching_graphics
                                })
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 10 {
                                return Err("control did not open".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(5))
                                .await;
                        }
                        owner
                            .update(cx, |this, cx| this.open_redaction_editor(cx))
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, _| this.editor.is_some())
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 10 {
                                return Err("editor did not open".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(5))
                                .await;
                        }
                        for (width, height, filename) in [
                            (1000., 760., "editor-wide.png"),
                            (760., 500., "editor-narrow.png"),
                        ] {
                            let window_id = owner
                                .update(cx, |this, cx| {
                                    this.editor
                                        .unwrap()
                                        .update(cx, |editor, window, cx| {
                                            editor.prepare_toolbar_probe(cx);
                                            use raw_window_handle::{
                                                HasWindowHandle, RawWindowHandle,
                                            };
                                            window.resize(size(px(width), px(height)));
                                            show_control_window(window).unwrap();
                                            match HasWindowHandle::window_handle(window)
                                                .unwrap()
                                                .as_raw()
                                            {
                                                RawWindowHandle::Win32(handle) => {
                                                    handle.hwnd.get().to_string()
                                                }
                                                _ => unreachable!(),
                                            }
                                        })
                                        .unwrap()
                                })
                                .map_err(|e| e.to_string())?;
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(200))
                                .await;
                            let directory = directory.clone();
                            cx.background_executor()
                                .spawn(async move {
                                    std::fs::create_dir_all(&directory)
                                        .map_err(|e| e.to_string())?;
                                    save_ui_probe_window(&directory, filename, &window_id)
                                })
                                .await?;
                        }
                        owner
                            .update(cx, |this, cx| {
                                this.close_editor(cx);
                                this.retire_ui(cx);
                            })
                            .map_err(|e| e.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, cx| {
                                    if !this.editor_closing && this.control.is_some() {
                                        this.retire_ui(cx);
                                    }
                                    !this.editor_closing
                                        && !this.switching_graphics
                                        && !this.graphics
                                })
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 10 {
                                return Err("editor teardown timed out".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(5))
                                .await;
                        }
                        Ok::<_, String>(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("visual probe completed")
            .unwrap();
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens the native control pages; no capture, files or clipboard writes"]
    fn control_pages_render_and_cancel_hidden_history() {
        let errors = track_gui_errors();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                controller.update(cx, |this, cx| this.show_control(cx));
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let checked = async {
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, _| {
                                    this.control.is_some() && !this.switching_graphics
                                })
                                .map_err(|error| error.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 10 {
                                return Err("control opening timed out".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(5))
                                .await;
                        }
                        for page in [
                            ControlPage::History,
                            ControlPage::Sources,
                            ControlPage::History,
                            ControlPage::Uploads,
                            ControlPage::Settings,
                            ControlPage::History,
                        ] {
                            owner
                                .update(cx, |this, cx| {
                                    let capture_cancel =
                                        Arc::new(std::sync::atomic::AtomicBool::new(false));
                                    let upload_cancel =
                                        Arc::new(std::sync::atomic::AtomicBool::new(false));
                                    if this.page != page {
                                        this.history_visible = true;
                                        this.upload_history_visible = true;
                                        this.history_cancel = Some(capture_cancel.clone());
                                        this.upload_history_cancel = Some(upload_cancel.clone());
                                        this.show_page(page, cx);
                                        assert!(
                                            capture_cancel
                                                .load(std::sync::atomic::Ordering::Relaxed)
                                        );
                                        assert!(
                                            upload_cancel
                                                .load(std::sync::atomic::Ordering::Relaxed)
                                        );
                                        assert_eq!(
                                            this.history_visible,
                                            page == ControlPage::History
                                        );
                                        assert_eq!(
                                            this.upload_history_visible,
                                            page == ControlPage::Uploads
                                        );
                                        assert!(
                                            this.history_entries.is_empty()
                                                && this.upload_history_entries.is_empty()
                                        );
                                        assert!(
                                            this.history_preview.is_none()
                                                && this.history_search_input.is_none()
                                                && this.history_thumbs.is_empty()
                                                && this.history_thumb_loading.is_none()
                                        );
                                    }
                                    assert!(this.page == page);
                                })
                                .map_err(|error| error.to_string())?;
                            // Allow each invalidated native page to render, without injecting input.
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(40))
                                .await;
                        }
                        let window_id = owner
                            .update(cx, |this, cx| {
                                this.control
                                    .unwrap()
                                    .update(cx, |_, window, _| {
                                        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                                        window.resize(size(px(1000.), px(720.)));
                                        match HasWindowHandle::window_handle(window)
                                            .unwrap()
                                            .as_raw()
                                        {
                                            RawWindowHandle::Win32(handle) => {
                                                handle.hwnd.get().to_string()
                                            }
                                            _ => unreachable!(),
                                        }
                                    })
                                    .unwrap()
                            })
                            .map_err(|e| e.to_string())?;
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(80))
                            .await;
                        let empty_window_id = window_id.clone();
                        cx.background_executor()
                            .spawn(async move {
                                let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                    .join("../../target/ui-preview");
                                save_ui_probe_window(
                                    &directory,
                                    "workspace-empty.png",
                                    &empty_window_id,
                                )
                            })
                            .await?;
                        for (width, height, filename, library) in [
                            (1000., 720., "workspace-library.png", true),
                            (680., 480., "workspace-library-compact.png", true),
                            (1000., 720., "workspace-capture-menu.png", false),
                        ] {
                            owner
                                .update(cx, |this, cx| {
                                    this.show_page(ControlPage::History, cx);
                                    if library {
                                        this.history_entries = (1..=3)
                                            .map(|id| app_core::HistoryEntry {
                                                id,
                                                path: PathBuf::from(format!(
                                                    "Example screenshot {id}.png"
                                                )),
                                                width: 1920,
                                                height: 1080,
                                                created_at: "2026-11-09 14:32".into(),
                                                mime_type: "image/png".into(),
                                                bytes: 2048,
                                                details: Default::default(),
                                            })
                                            .collect();
                                        this.history_selected = vec![1];
                                        this.history_status = "3 example images".into();
                                    }
                                    this.control
                                        .unwrap()
                                        .update(cx, |_, window, _| {
                                            window.resize(size(px(width), px(height)))
                                        })
                                        .unwrap();
                                    cx.notify();
                                })
                                .map_err(|e| e.to_string())?;
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(80))
                                .await;
                            let window_id = window_id.clone();
                            cx.background_executor()
                                .spawn(async move {
                                    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                        .join("../../target/ui-preview");
                                    save_ui_probe_window(&directory, filename, &window_id)
                                })
                                .await?;
                        }
                        for (page, filename) in [
                            (ControlPage::Uploads, "workspace-uploads.png"),
                            (ControlPage::Settings, "workspace-settings.png"),
                        ] {
                            owner
                                .update(cx, |this, cx| {
                                    this.show_page(page, cx);
                                    this.control
                                        .unwrap()
                                        .update(cx, |_, window, _| {
                                            window.resize(size(px(1000.), px(720.)))
                                        })
                                        .unwrap();
                                })
                                .map_err(|e| e.to_string())?;
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(80))
                                .await;
                            let window_id = window_id.clone();
                            cx.background_executor()
                                .spawn(async move {
                                    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                        .join("../../target/ui-preview");
                                    save_ui_probe_window(&directory, filename, &window_id)
                                })
                                .await?;
                        }
                        owner
                            .update(cx, |this, cx| this.retire_ui(cx))
                            .map_err(|error| error.to_string())?;
                        let deadline = std::time::Instant::now();
                        loop {
                            if owner
                                .update(cx, |this, cx| {
                                    !this.switching_graphics
                                        && !this.graphics
                                        && cx.windows().is_empty()
                                })
                                .map_err(|error| error.to_string())?
                            {
                                break;
                            }
                            if deadline.elapsed().as_secs() > 10 {
                                return Err("control closing timed out".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(5))
                                .await;
                        }
                        Ok::<_, String>(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("native page test completed")
            .unwrap();
        assert_eq!(errors.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens and closes the real resident control window 101 times; release measurement only"]
    fn resident_control_render_latency() {
        if cfg!(debug_assertions) {
            panic!("run this measurement with --release");
        }
        let errors = track_gui_errors();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .with_windowing(gpui::WindowingRequest::Headless)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
                cx.set_global(ResidentController(controller.clone()));
                let owner = controller.downgrade();
                cx.spawn(async move |cx| {
                    let measured = async {
                        let ready = std::time::Instant::now();
                        loop {
                            if !owner
                                .update(cx, |this, _| this.refreshing)
                                .map_err(|e| e.to_string())?
                            {
                                break;
                            }
                            if ready.elapsed().as_secs() > 10 {
                                return Err("metadata startup timed out".to_string());
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(5))
                                .await;
                        }
                        let mut samples = Vec::new();
                        for cycle in 0..101 {
                            let frames = Arc::new(Mutex::new(Vec::new()));
                            let observed = frames.clone();
                            owner
                                .update(cx, |this, cx| {
                                    cx.set_global(ControlLatencyProbe {
                                        started: std::time::Instant::now(),
                                        frames_ms: frames,
                                    });
                                    this.show_control(cx);
                                })
                                .map_err(|e| e.to_string())?;
                            let deadline = std::time::Instant::now();
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(5))
                                    .await;
                                if observed.lock().unwrap().len() == 2 {
                                    break;
                                }
                                if deadline.elapsed().as_secs() > 10 {
                                    return Err(format!("render timeout in cycle {cycle}"));
                                }
                            }
                            let times = observed.lock().unwrap().clone();
                            samples.push([times[0], times[1]]);
                            owner
                                .update(cx, |this, cx| this.retire_ui(cx))
                                .map_err(|e| e.to_string())?;
                            let deadline = std::time::Instant::now();
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(5))
                                    .await;
                                if owner
                                    .update(cx, |this, cx| {
                                        !this.switching_graphics
                                            && !this.graphics
                                            && cx.windows().is_empty()
                                    })
                                    .map_err(|e| e.to_string())?
                                {
                                    break;
                                }
                                if deadline.elapsed().as_secs() > 10 {
                                    return Err(format!("detach timeout in cycle {cycle}"));
                                }
                            }
                        }
                        Ok(samples)
                    }
                    .await;
                    *report.lock().unwrap() = Some(measured);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        let samples = result
            .lock()
            .unwrap()
            .take()
            .expect("probe did not finish")
            .unwrap();
        assert_eq!(
            errors.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "GPUI logged errors during the measured lifecycle"
        );
        let rows = samples
            .iter()
            .enumerate()
            .map(|(cycle, times)| {
                format!(
                    "{{\"cycle\":{cycle},\"first_frame_callback_ms\":{},\"second_frame_callback_ms\":{}}}",
                    times[0], times[1]
                )
            })
            .collect::<Vec<_>>()
            .join(",\n");
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/performance/control-open-latency.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("{{\"scenario\":\"resident control reopen after graphics detach\",\"release\":true,\"samples\":[{rows}]}}\n")).unwrap();
        println!(
            "first renderer attach: {:.2} ms to first frame callback",
            samples[0][0]
        );
        for (index, label) in ["first_frame_callback", "second_frame_callback"]
            .iter()
            .enumerate()
        {
            let mut warm: Vec<f64> = samples[1..].iter().map(|times| times[index]).collect();
            warm.sort_by(f64::total_cmp);
            println!(
                "{label}: n=100 p50={:.2} p95={:.2} p99={:.2} max={:.2} ms",
                warm[49], warm[94], warm[98], warm[99]
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens real UI, saves a desktop capture and replaces clipboard contents"]
    fn resident_capture_reopen_and_graphics_detach() {
        let errors = track_gui_errors();
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application().with_assets(assets::AppAssets).with_windowing(gpui::WindowingRequest::Headless).run(move |cx| {
            cx.set_quit_mode(gpui::QuitMode::Explicit);
            let controller = cx.new(|cx| CaptureWorkspace::new_controller(None, cx));
            cx.set_global(ResidentController(controller.clone()));
            controller.update(cx, |this, _| this.backend = XcapBackend::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/captures/resident-test")));
            let owner = controller.downgrade();
            cx.spawn(async move |cx| {
                let checked = async {
                    let started = std::time::Instant::now();
                    loop {
                        if !owner.update(cx, |this, _| this.refreshing).map_err(|e| e.to_string())? { break; }
                        if started.elapsed().as_secs() > 8 { return Err("initial enumeration timed out".to_string()); }
                        cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                    }
                    let mut clipboard_sequence = 0;
                    for phase in 0..7 {
                        owner.update(cx, |this, cx| match phase {
                            0 => this.capture_primary(cx),
                            1 | 3 => this.show_control(cx),
                                2 => {
                                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                                    this.control.unwrap().update(cx, |_, window, _| {
                                        if let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).unwrap().as_raw() {
                                            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(handle.hwnd.get() as _, 0x0010, 0, 0); }
                                        }
                                    }).unwrap();
                                }
                                4 => this.retire_ui(cx),
                            5 => this.open_overlays(OverlayMode::Fullscreen, cx),
                            6 => this.close_overlays(cx),
                            _ => unreachable!(),
                        }).map_err(|e| e.to_string())?;
                        let started = std::time::Instant::now();
                        loop {
                            cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
                            let ready = owner.update(cx, |this, cx| {
                                if this.switching_graphics || this.capturing || this.copying || this.saving { return false; }
                                match phase {
                                    0 => !this.graphics && this.control.is_none() && cx.windows().is_empty() && this.last_saved.is_some(),
                                    1 | 3 => this.graphics && this.control.is_some(),
                                    5 => this.graphics && this.preview_active && this.live_overlay_count(cx) > 0,
                                    _ => !this.graphics && this.control.is_none() && cx.windows().is_empty(),
                                }
                            }).map_err(|e| e.to_string())?;
                            if ready { break; }
                            if started.elapsed().as_secs() > 10 {
                                let status = owner.update(cx, |this, _| this.capture_status.clone()).unwrap_or_default();
                                return Err(format!("resident phase {phase} timed out: {status}"));
                            }
                        }
                        if phase == 0 { clipboard_sequence = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }; }
                        else if unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() } != clipboard_sequence {
                            return Err("UI open/close/cancel changed clipboard".into());
                        }
                    }
                    Ok(())
                }.await;
                *report.lock().unwrap() = Some(checked);
                cx.update(|cx| cx.quit());
            }).detach();
        });
        assert_eq!(
            errors.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "GPUI logged lifecycle errors"
        );
        result
            .lock()
            .unwrap()
            .take()
            .expect("resident test did not finish")
            .unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens GPUI, saves a test image and replaces clipboard contents"]
    fn saved_pixels_are_released_and_explicit_recopy_works() {
        let directory = std::env::temp_dir().join(format!(
            "shotlet-release-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("capture.png");
        let output = path;
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                let control = cx
                    .open_kit_window(app_window_options("Shotlet"), |window, cx| {
                        cx.new(|cx| CaptureWorkspace::new(window, cx))
                    })
                    .unwrap();
                let pixels = Arc::new(image::RgbaImage::from_pixel(
                    2,
                    2,
                    image::Rgba([12, 34, 56, 255]),
                ));
                let weak_pixels = Arc::downgrade(&pixels);
                let shell = control
                    .update(cx, |this, _, cx| {
                        this.history_database = Some(output.with_extension("sqlite3"));
                        let shot = CapturedImage {
                            desktop_layout: None,
                            display_id: "test".into(),
                            window_id: None,
                            width: 2,
                            height: 2,
                            pixels,
                            png_path: output,
                            elapsed_ms: 0,
                            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                            display_geometry: None,
                        };
                        this.last_capture = Some(shot.clone());
                        this.copy_and_save(vec![shot], cx);
                        cx.entity().downgrade()
                    })
                    .unwrap();
                cx.spawn(async move |cx| {
                    let check = async {
                        for stage in 0..2 {
                            let started = std::time::Instant::now();
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(10))
                                    .await;
                                let idle = shell
                                    .update(cx, |this, _| !this.copying && !this.saving)
                                    .map_err(|error| error.to_string())?;
                                if idle {
                                    break;
                                }
                                if started.elapsed().as_secs() > 8 {
                                    return Err("output timed out".to_string());
                                }
                            }
                            let valid = shell
                                .update(cx, |this, _| {
                                    this.last_capture.is_none()
                                        && this.last_saved.is_some()
                                        && this.clipboard_status.contains("copied")
                                })
                                .map_err(|error| error.to_string())?;
                            if !valid || weak_pixels.upgrade().is_some() {
                                return Err("source pixels retained or copy/save failed".into());
                            }
                            if stage == 0 {
                                shell
                                    .update(cx, |this, cx| this.copy_last_capture(cx))
                                    .map_err(|error| error.to_string())?;
                            }
                        }
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(check);
                    cx.update(close_application);
                })
                .detach();
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("test did not complete")
            .unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn thumbnail_is_bounded_bgra_without_changing_source_pixels() {
        let source = CapturedImage {
            desktop_layout: None,
            display_id: "test".into(),
            window_id: None,
            width: 800,
            height: 480,
            pixels: Arc::new(image::RgbaImage::from_pixel(
                800,
                480,
                image::Rgba([12, 34, 56, 255]),
            )),
            png_path: PathBuf::from("unused.png"),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let render = render_thumbnail(&source);
        let bytes = render.as_bytes(0).unwrap();
        // Small pictures keep their size; larger ones are covered by `fit_inside`.
        assert_eq!(bytes.len(), 800 * 480 * 4);
        assert_eq!(&bytes[..4], &[56, 34, 12, 255]);
        assert_eq!(source.pixels.get_pixel(0, 0).0, [12, 34, 56, 255]);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens GPUI and replaces clipboard contents with a small test image"]
    fn quit_waits_for_copy_and_png_save() {
        let directory = std::env::temp_dir().join(format!(
            "shotlet-quit-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("capture.png");
        let output = path.clone();
        let waited = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = waited.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                let control = cx
                    .open_kit_window(app_window_options("Shotlet"), |window, cx| {
                        cx.new(|cx| CaptureWorkspace::new(window, cx))
                    })
                    .unwrap();
                control
                    .update(cx, |this, _, cx| {
                        this.history_database = Some(output.with_extension("sqlite3"));
                        let shot = CapturedImage {
                            desktop_layout: None,
                            display_id: "test".into(),
                            window_id: None,
                            width: 2,
                            height: 2,
                            png_path: output,
                            pixels: Arc::new(image::RgbaImage::from_pixel(
                                2,
                                2,
                                image::Rgba([12, 34, 56, 255]),
                            )),
                            elapsed_ms: 0,
                            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                            display_geometry: None,
                        };
                        this.last_capture = Some(shot.clone());
                        this.copy_and_save(vec![shot], cx);
                    })
                    .unwrap();
                close_application(cx);
                observed.store(
                    control
                        .read(cx)
                        .is_ok_and(|shell| shell.quitting && shell.saving),
                    std::sync::atomic::Ordering::SeqCst,
                );
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(10))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        assert!(
            waited.load(std::sync::atomic::Ordering::SeqCst),
            "quit did not wait for output"
        );
        let decoded = image::open(&path)
            .expect("PNG must be complete before quit")
            .into_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [12, 34, 56, 255]);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "opens real GPUI overlays and saves desktop captures; do not use the clipboard during this test"]
    fn repeated_region_cancel_preserves_clipboard_and_reuses_windows() {
        use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
        let capture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/captures/region-cancel-test");
        let file_count = || {
            std::fs::read_dir(&capture_dir)
                .map(|entries| entries.count())
                .unwrap_or(0)
        };
        let files_before = file_count();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::ERROR)
            .with_test_writer()
            .try_init()
            .expect("initialize regression-test logging");
        let outcome = Arc::new(Mutex::new(None));
        let reported = outcome.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                let opened = cx.open_kit_window(app_window_options("Shotlet"), |window, cx| {
                    cx.new(|cx| {
                        let mut shell = CaptureWorkspace::new(window, cx);
                        shell.backend = XcapBackend::new(
                            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                .join("../../target/captures/region-cancel-test"),
                        );
                        shell
                    })
                });
                let control = match opened {
                    Ok(handle) => handle,
                    Err(error) => {
                        *reported.lock().unwrap() =
                            Some(Err(format!("open control window: {error}")));
                        cx.quit();
                        return;
                    }
                };
                let shell = control
                    .update(cx, |_, _, cx| cx.entity().downgrade())
                    .unwrap();
                cx.spawn(async move |cx| {
                    let result = async {
                        let clipboard_before = unsafe { GetClipboardSequenceNumber() };
                        let mut first_handles = None;
                        for _ in 0..2 {
                            shell
                                .update(cx, |this, cx| {
                                    this.open_overlays(OverlayMode::Fullscreen, cx)
                                })
                                .map_err(|error| error.to_string())?;
                            let started = std::time::Instant::now();
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(25))
                                    .await;
                                let (capturing, active, status, handles) = shell
                                    .update(cx, |this, _| {
                                        (
                                            this.capturing,
                                            this.preview_active,
                                            this.capture_status.clone(),
                                            this.overlays
                                                .iter()
                                                .map(|handle| {
                                                    AnyWindowHandle::from(*handle).window_id()
                                                })
                                                .collect::<Vec<_>>(),
                                        )
                                    })
                                    .map_err(|error| error.to_string())?;
                                if !capturing {
                                    if !active {
                                        return Err(format!("preview did not open: {status}"));
                                    }
                                    if let Some(first) = &first_handles {
                                        if *first != handles {
                                            return Err("overlay windows were recreated".into());
                                        }
                                    } else {
                                        first_handles = Some(handles);
                                    }
                                    break;
                                }
                                if started.elapsed() > std::time::Duration::from_secs(8) {
                                    return Err("capture timed out".into());
                                }
                            }
                            // Same handler used by Escape; no physical mouse/keyboard input is injected.
                            shell
                                .update(cx, |this, cx| this.close_overlays(cx))
                                .map_err(|error| error.to_string())?;
                            let started = std::time::Instant::now();
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(25))
                                    .await;
                                let restored = control
                                    .update(cx, |this, window, cx| {
                                        window.is_visible()
                                            && !this.preview_active
                                            && this.live_overlay_count(cx) == 0
                                            && this.overlays.iter().all(|handle| {
                                                handle.read(cx).is_ok_and(|overlay| {
                                                    overlay.editor.is_none()
                                                        && overlay.snapshot.is_none()
                                                        && overlay.drag_start.is_none()
                                                })
                                            })
                                    })
                                    .map_err(|error| error.to_string())?;
                                if restored {
                                    break;
                                }
                                if started.elapsed() > std::time::Duration::from_secs(3) {
                                    return Err("cancel did not restore the control window".into());
                                }
                            }
                            if unsafe { GetClipboardSequenceNumber() } != clipboard_before {
                                return Err("cancel changed the clipboard sequence".into());
                            }
                        }
                        Ok(())
                    }
                    .await;
                    *reported.lock().unwrap() = Some(result);
                    cx.update(close_application);
                })
                .detach();
            });
        outcome
            .lock()
            .unwrap()
            .take()
            .expect("regression test did not finish")
            .unwrap();
        assert_eq!(
            file_count(),
            files_before,
            "cancel persisted desktop previews"
        );
    }

    #[test]
    fn fullscreen_overlay_keeps_entire_display_bounds() {
        for bounds in [
            Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(2560.0), px(1440.0)),
            },
            Bounds {
                origin: point(px(-1536.0), px(-200.0)),
                size: size(px(1536.0), px(864.0)),
            },
        ] {
            let options = overlay_options(OverlayMode::Fullscreen, DisplayId::from(1), bounds);
            assert!(
                matches!(options.window_bounds, Some(WindowBounds::Fullscreen(actual)) if actual == bounds)
            );
            assert!(options.focus);
            assert!(matches!(options.kind, WindowKind::PopUp));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod private_wayland_clipboard_fixture {
    use super::*;
    fn named_display_only<T>(
        socket: Option<&std::ffi::OsStr>,
        construct: impl FnOnce() -> T,
    ) -> Result<T, &'static str> {
        if socket.is_some() {
            return Err("Private fixture refuses WAYLAND_SOCKET descriptor overrides");
        }
        Ok(construct())
    }
    #[test]
    fn descriptor_override_refuses_before_constructing_a_native_platform() {
        let constructed = std::cell::Cell::new(false);
        for socket in [std::ffi::OsStr::new("3"), std::ffi::OsStr::new("")] {
            assert!(named_display_only(Some(socket), || constructed.set(true)).is_err());
            assert!(!constructed.get());
        }
        named_display_only(None, || constructed.set(true)).unwrap();
        assert!(constructed.get());
    }
    #[test]
    #[ignore = "requires an owned private Wayland compositor and synthetic producer; never uses the user clipboard"]
    fn focused_wayland_paste_uses_native_offer_and_existing_editor() {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        let root = PathBuf::from(
            std::env::var_os("SHOTLET_PRIVATE_WAYLAND_CLIPBOARD")
                .expect("Private fixture root required"),
        )
        .canonicalize()
        .unwrap();
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("shotlet-private-wayland-")
        );
        let metadata = root.metadata().unwrap();
        assert_eq!(metadata.uid(), unsafe { geteuid() });
        assert_eq!(metadata.mode() & 0o077, 0);
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap())
            .canonicalize()
            .unwrap();
        assert_eq!(runtime, root.join("runtime"));
        assert!(std::env::var_os("DISPLAY").is_none());
        let display = std::env::var_os("WAYLAND_DISPLAY").unwrap();
        let display = PathBuf::from(display);
        assert_eq!(display.components().count(), 1);
        assert!(
            runtime
                .join(display)
                .symlink_metadata()
                .unwrap()
                .file_type()
                .is_socket()
        );
        let output = root.join("output");
        std::fs::create_dir_all(&output).unwrap();
        let result = Arc::new(Mutex::new(None::<Result<(), String>>));
        let report = result.clone();
        let platform = named_display_only(std::env::var_os("WAYLAND_SOCKET").as_deref(), || {
            gpui_platform::current_platform(false)
        })
        .expect("Private named-socket context required before constructing the native platform");
        let fonts = caption::CaptionFonts(platform.text_system());
        gpui::Application::with_platform(platform)
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                cx.set_global(fonts);
                redaction_editor::bind_keys(cx);
                let directory = output.clone();
                let handle = cx
                    .open_kit_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                                None,
                                size(px(1060.0), px(760.0)),
                                cx,
                            ))),
                            ..app_window_options("Shotlet")
                        },
                        move |window, cx| {
                            let controller = cx.new(|cx| CaptureWorkspace::new(window, cx));
                            controller.update(cx, |this, _| {
                                this.output_directory = Some(directory);
                                this.settings_loading = false;
                                this.history_database = None;
                            });
                            let focus = controller.read(cx).focus_handle.clone();
                            window.focus(&focus, cx);
                            controller
                        },
                    )
                    .expect("Private native control window");
                let controller = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
                cx.set_global(ResidentController(controller.clone()));
                let owner = controller.downgrade();
                let directory = output.clone();
                cx.spawn(async move |cx| {
                    let checked = async {
                        let started = std::time::Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                            let control = owner
                                .update(cx, |this, _| this.control)
                                .map_err(|e| e.to_string())?;
                            if let Some(control) = control {
                                let active = control
                                    .update(cx, |_, window, _| window.is_window_active())
                                    .map_err(|e| e.to_string())?;
                                if active
                                    && owner
                                        .update(cx, |this, _| !this.image_input_busy())
                                        .map_err(|e| e.to_string())?
                                {
                                    break;
                                }
                            }
                            if started.elapsed() > std::time::Duration::from_secs(8) {
                                let state = owner
                                    .update(cx, |this, _| {
                                        format!(
                                            "control={} graphics={} switching={} busy={} status={}",
                                            this.control.is_some(),
                                            this.graphics,
                                            this.switching_graphics,
                                            this.image_input_busy(),
                                            this.capture_status
                                        )
                                    })
                                    .map_err(|e| e.to_string())?;
                                return Err(format!(
                                    "Private Wayland focus/window timed out: {state}"
                                ));
                            }
                        }
                        owner
                            .update(cx, |this, cx| {
                                this.settings_loading = false;
                                this.output_directory = Some(directory.clone());
                                this.paste_image(cx);
                            })
                            .map_err(|e| e.to_string())?;
                        let started = std::time::Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(20))
                                .await;
                            let state = owner
                                .update(cx, |this, _| {
                                    (this.capturing, this.editor, this.capture_status.clone())
                                })
                                .map_err(|e| e.to_string())?;
                            if let Some(editor) = state.1 {
                                editor
                                    .update(cx, |editor, _, _| {
                                        assert_eq!(editor.source.pixels.dimensions(), (2, 1));
                                        assert_eq!(
                                            editor.source.pixels.as_raw(),
                                            &[11, 23, 37, 0, 43, 59, 71, 128]
                                        );
                                    })
                                    .map_err(|e| e.to_string())?;
                                break;
                            }
                            if !state.0 {
                                return Err(format!("Private Wayland paste failed: {}", state.2));
                            }
                            if started.elapsed() > std::time::Duration::from_secs(8) {
                                return Err("Private Wayland paste timed out".into());
                            }
                        }
                        owner
                            .update(cx, |this, _| {
                                assert!(this.last_capture.is_none() && this.last_saved.is_none());
                                assert_eq!(this.clipboard_status, "No capture yet");
                            })
                            .map_err(|e| e.to_string())?;
                        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
                cx.activate(true);
            });
        result
            .lock()
            .unwrap()
            .take()
            .expect("Private native fixture did not complete")
            .unwrap();
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "linux_session_context_tests.rs"]
mod linux_session_context_tests;

#[cfg(test)]
#[path = "desktop_startup_tests.rs"]
mod desktop_startup_tests;
