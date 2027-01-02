//! Application core. This crate must not depend on GPUI.

mod image_print;
#[cfg(target_os = "windows")]
pub use image_print::print_windows_pixels;
pub use image_print::{PrintPaper, print_fit, write_print_postscript};

#[cfg(target_os = "windows")]
#[doc(hidden)]
pub mod windows_child;

mod arrows;
mod mark_style;
pub mod editor_document;
mod callouts;
mod layers;
mod pen;
mod pointer_picture;
pub use callouts::{BalloonAnnotation, LensAnnotation, PictureAnnotation, scale_picture};
pub use layers::{DrawAnnotation, HighlightAnnotation};
pub use pointer_picture::{POINTER_TIP, pointer_picture};
pub use pen::{MAX_DOCUMENT_PEN_POINTS, MAX_PEN_POINTS, MAX_PEN_WIDTH, PenAnnotation};
mod capture;
#[cfg(target_os = "linux")]
pub use capture::{linux_wayland_markers, linux_wayland_session};
mod capture_catalog;
#[cfg(test)]
extern crate self as app_core;
#[cfg(target_os = "macos")]
mod capture_macos_ax;
mod capture_macos_coordinates;
#[cfg(test)]
mod capture_macos_coordinates_metadata_tests;
#[cfg(target_os = "macos")]
mod capture_macos_cursor;
#[cfg(target_os = "macos")]
mod capture_macos_image;
#[cfg(any(target_os = "macos", test))]
#[path = "../../../vendor/xcap/src/macos/display_inventory.rs"]
mod capture_macos_inventory;
#[cfg(target_os = "macos")]
mod capture_macos_loop;
mod capture_macos_model;
#[cfg(test)]
mod capture_template_protocol_tests;
mod desktop_composite_macos;
pub use capture_macos_coordinates::{MacDesktopLayout, MacDesktopPolicy, MacDisplayCoordinates};
pub use desktop_composite_macos::stitch_macos_desktop_with_cancel;
#[cfg(target_os = "macos")]
mod capture_macos_display;
#[cfg(any(target_os = "macos", test))]
mod capture_macos_pixels;
#[cfg(target_os = "macos")]
mod capture_macos_sck;
#[cfg(target_os = "macos")]
pub use capture_macos_sck::hide_macos_capture_view;
#[cfg(target_os = "macos")]
mod capture_macos_video;
#[cfg(any(target_os = "windows", test))]
mod display_pixels;
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub use capture_macos_video::{
    preflight_macos_video_source_in_worker, run_macos_video_source_in_worker,
};
#[cfg(target_os = "macos")]
mod capture_macos_scroll;
#[cfg(target_os = "macos")]
pub use capture_macos_scroll::capture_macos_scroll_with_cancel;
mod capture_native;
pub use capture_macos_model::{
    MAC_AX_ARRAY_LIMIT, MAC_AX_MESSAGE_MILLIS, MAC_AX_PARENT_LIMIT, MAC_VIDEO_DRIFT_SLACK_NS,
    MAC_VIDEO_GAP_SLACK_NS, MacDisplayProof, MacFrameClock, MacFrameLease, MacFrameSlot,
    MacLogicalRect, MacMediaTimestamp, MacScrollRequest, MacScrollStop, MacScrollSummary,
    MacVideoRequest, MacVideoSummary, MacWindowProof,
};
#[cfg(target_os = "linux")]
mod capture_visibility;
mod image_url;
mod native_capture_job;
#[cfg(target_os = "linux")]
pub use capture_visibility::hide_capture_window;
mod native_drop;
pub use native_drop::{NativeDropMime, NativeDropReply, NativeDropSource, acquire_native_drop};
mod portal_capture;
pub use image_url::{ImageUrlSource, MAX_IMAGE_URL_BYTES};
pub use native_capture_job::{
    NativeCaptureCall, NativeCaptureCancellation, NativeCaptureCheck, NativeCaptureContext,
    NativeCaptureExecutor, NativeCaptureReply, NativeSourceInventory,
    install_native_capture_executor, install_native_capture_preparation, prepare_native_capture,
    validate_native_frames,
};
pub use portal_capture::{
    PortalCaptureCursor, PortalCaptureSource, PortalScrollRequest, PortalScrollSummary,
    PortalStreamSource, PortalVideoRequest, PortalVideoSummary, capture_portal_scroll_with_cancel,
    capture_portal_with_cancel,
};
mod capture_options;
mod image_cancel;
mod raster_ops;
#[cfg(target_os = "windows")]
mod recycle_bin;
#[cfg(target_os = "windows")]
pub use recycle_bin::move_to_recycle_bin;
pub use capture_catalog::{
    CaptureCatalog, CaptureMonitorBinding, CaptureMonitorIdentity, CaptureRegionTemplate,
    CaptureTemplateGeometry, PreparedRegionTemplate, capture_monitor_identities,
};
pub use capture_options::{
    CaptureCursor, CaptureOptions, CaptureWindowFrame, CaptureWindowShadow,
    CaptureWindowTransparency,
};
pub use raster_ops::{
    canvas_rgba_with_cancel, composite_rgba_with_cancel, flip_rgba_with_cancel,
    resize_nearest_rgba_with_cancel, rotate_rgba_with_cancel,
};
mod desktop_composite;
pub use desktop_composite::{
    capture_stitched_desktop, capture_stitched_desktop_with_cancel, stitch_desktop,
    stitch_desktop_with_cancel,
};
mod resample;
pub use resample::{ExportSize, downscale_export, downscale_export_with_cancel};
mod file_identity;
pub use file_identity::FileIdentity;
mod combine;
pub use combine::{MAX_COMBINED_IMAGES, combine_image_files};
mod filenames;
mod last_region;
mod link_format;
pub use link_format::LinkFormat;
pub use arrows::ArrowAnnotation;
pub use mark_style::{ArrowKind, LineStyle, MarkPath, MarkStyle, NumberStyle};
pub use filenames::{
    CaptureNaming, MAX_NAME_TEMPLATE, NAME_PLACEHOLDERS, NameDetails, capture_number, cuid2, local_time,
    restart_capture_number, validate_capture_folder_template, validate_capture_name_template,
    web_file_name,
};
pub use last_region::{load_last_region, save_last_region};
mod capture_color;
mod capture_rgb;
pub use capture_rgb::{
    NativeRgbColor, NativeRgbPacking, NativeRgbPrimaries, NativeRgbSource, NativeRgbTransfer,
    decode_native_rgb_with_cancel,
};
#[cfg(any(target_os = "windows", test))]
mod capture_half_tiles;
#[cfg(any(target_os = "windows", test))]
mod capture_windows_admission;
mod clipboard;
mod clipboard_input;
#[cfg(target_os = "windows")]
pub use clipboard_input::{NativeAcquisitionBudget, native_acquisition_budget};
mod managed_color;
pub use clipboard_input::{
    CLIPBOARD_FILE_BYTES, ClipboardFileReference, ClipboardInspectKind, ClipboardPathEncoding,
    ClipboardSnapshot, NativeClipboardBackend, capture_clipboard_image_with_cancel,
    inspect_clipboard_with_cancel, read_clipboard_image,
};
#[cfg(target_os = "windows")]
mod clipboard_windows;

mod export;
pub use export::{ExportReport, export_saved_pngs, export_saved_pngs_with_metadata};
#[cfg(target_os = "windows")]
mod desktop_events;
#[cfg(target_os = "windows")]
mod fullscreen;
#[cfg(target_os = "windows")]
pub use fullscreen::FullscreenWatch;
#[cfg(target_os = "windows")]
mod window_controls;
#[cfg(target_os = "windows")]
pub use window_controls::{move_pointer, window_outlines};
#[cfg(target_os = "windows")]
mod single_instance;
#[cfg(target_os = "windows")]
pub use desktop_events::{DesktopEvent, desktop_events, double_click_time, request_reopen, request_uploads};
#[cfg(target_os = "windows")]
pub use single_instance::{LaunchRequest, SingleInstance};
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod single_instance_unix;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use single_instance_unix::{UnixInstanceAdmission, UnixSingleInstance};
mod blur;
mod color_format;
pub use color_format::ColorFormat;
mod folder_zip;
pub use folder_zip::{FolderZip, zip_folder};
#[cfg(target_os = "windows")]
mod upload_requests;
#[cfg(target_os = "windows")]
pub use upload_requests::{request_upload, take_upload_requests};
mod bmp_export;
mod bmp_input;
mod gif_assembly;
mod history_thumbnail;
mod scrolling;
mod strip;
pub use bmp_export::save_bmp;
pub use gif_assembly::assemble_gif;
pub use scrolling::{ScrollAppend, ScrollAssembler, ScrollMatchOptions};
pub use strip::{
    ImageCut, cuts_leave_something, remove_image_cuts, remove_image_strip,
    remove_image_strip_with_cancel,
};
mod tiff_export;
mod tiff_input;
pub use tiff_export::save_tiff;
mod text;
mod themes;
pub use text::TextAnnotation;
mod history;
mod history_query;
pub use history_query::{
    HistoryDateCursor, HistoryDatePage, HistoryPage, HistoryQuery, HistorySort,
    query_capture_history, query_capture_history_by_date, query_upload_history,
    query_upload_history_by_date,
};
mod storage;
pub use storage::{
    HistoryHealth, PartInspection, backup_history_database, check_history_database,
    inspect_part_files,
};
mod pixelation;
mod webp_lossy;
pub use blur::blur_preview_bgra;
pub use webp_lossy::save_lossy_webp;
mod selection;
pub use pixelation::PixelationGrid;
mod cloud_account;
mod cloud_drive;
mod oauth_provider;
pub use cloud_account::{CloudAccount, CloudSignIn};
pub use cloud_drive::{DriveAccount, DriveService, DriveSignIn};
mod sharex;
mod sharex_interpreter;
pub use sharex::{
    ClassifiedUploadProfile, ShareXEvent, ShareXInputKind, ShareXOutcome, ShareXPrepared,
    classify_upload_profile,
};
mod provider_credentials;
pub use oauth_provider::{OAuthEvent, OAuthOutcome, OAuthProfile};
mod s3_credentials;
pub use provider_credentials::{
    read_provider_credentials, remove_provider_credentials, save_provider_credentials,
};
mod capture_format;
mod s3_upload;
mod storage_target;
mod image_change;
pub use image_change::{
    ImageComparison, ImageSize, MAX_IMAGE_PARTS, Watermark, WatermarkColor, WatermarkPlace,
    compare_images, flatten_on_white, image_parts, resize_image,
};
mod image_style;
pub use image_style::{ImageStyle, StyleAmount, StyleBackground, StyleBorder, StyleLook};
mod recording_preview;
pub use recording_preview::load_recording_preview;
mod saved_image;
pub use capture_format::{
    CaptureFormatPolicy, CaptureFormatPresence, CaptureFormatSettings, CaptureImageQuality,
    LibraryExportPolicy,
};
pub use saved_image::{
    SavedImageExport, SavedImageExportReport, SavedImageInfo, export_saved_image_as,
    export_saved_images, inspect_saved_image, load_image_thumbnail, load_saved_image,
    saved_image_png_without_metadata,
};
mod network;
pub use network::{NetworkProxy, set_network_proxy};
mod after_capture;
pub use after_capture::{AfterCapture, CaptureClipboard, CaptureProgram};
mod settings;
mod upload;
mod upload_credentials;
mod update;
pub use update::{
    AvailableUpdate, ReadyUpdate, ReleaseArtifact, ReleaseManifest, UpdateChannel, UpdateOutcome,
    UpdateState,
    check_for_update, download_update, install_update, issues_page, try_finish_update,
};
pub use history::transfer_history_file;
pub use history::{
    CaptureSaveOutcome, PendingCaptureSave, copy_saved_image_with_history,
    copy_saved_png_with_history, pending_capture_save, recover_capture_save,
    save_capture_with_history, save_capture_with_history_policy,
    save_saved_image_with_history_policy,
};
pub use history::{
    HistoryEntry, HistoryFilter, ImportReport, MoveOutcome, MoveRecovery, PendingMove,
    UploadHistoryEntry, capture_history_page, capture_history_page_filtered, history_database_path,
    import_capture_files, lookup_history_entry, move_history_file, pending_history_move,
    CaptureDetails, HistoryLibrary, HistoryPicture, load_history_picture, load_pictures_by_name, record_capture_thumbnail,
    record_capture_window, set_capture_tags,
    record_saved_capture, record_saved_recording, record_uploaded_png, recover_history_move, relink_history_entry,
    remove_history_entries, remove_history_entry, RemovedCapture, remove_history_captures, restore_history_captures, remove_upload_history_entry,
    search_capture_history, upload_history_page,
};
pub use history::{IdentityIndexReport, prime_history_file_identities};
pub use history::{
    RetentionPlan, RetentionPolicy, RetentionReport, TrashEntry, TrashPage, apply_retention,
    plan_retention, purge_history_trash, recover_history_file_operation,
    remove_missing_history_entries, restore_history_trash, trash_history_file, trash_history_page,
};
pub use s3_credentials::{read_s3_credentials, remove_s3_credentials, save_s3_credentials};
pub use s3_upload::{
    S3Credentials, S3Outcome, S3Profile, delete_s3_object, upload_s3_file, upload_s3_file_with_cancellation,
    upload_s3_object,
};
pub use storage_target::{
    FtpProtocol, MAX_UPLOAD_BYTES, StorageBackend, StorageTarget, StorageUpload, install_storage_backend, storage_backend,
    upload_extension, valid_extension,
};
pub use selection::{
    FrameAnnotation, PixelRegion, crop_snapshot, edit_snapshot, redact_snapshot,
    render_annotated_snapshot, render_document_snapshot, render_edited_snapshot,
    render_filtered_snapshot, render_ordered_snapshot, render_ordered_snapshot_with_cancel,
    render_pixelated_snapshot, render_text_snapshot,
};
pub use settings::{
    CameraShape, CaptureHotkeys, CaptureOutputProfile, CapturePreferences, CaptureSettings, CustomShortcut,
    DEFAULT_JPEG_QUALITY, Language, MessagePreview, RecordingDevice, RecordingPreferences, RegionPreset,
    ScreenCorner, SeriesPreferences, ShortcutAction, UploadName, VideoQuality, parse_system_language,
    system_language,
};
pub use themes::{
    CustomTheme, ThemeColors, UiTheme, format_color, mix_colors, parse_color,
};
pub use upload::{
    NamedUploadDestination, UploadAuthentication, UploadCancellation, UploadConfiguration,
    UploadDestination, UploadDestinationCatalog, UploadMethod, UploadOutcome, UploadProgress,
    UploadProgressReceiver, UploadProgressReporter, probe_upload, upload_any_file, upload_file, upload_png, upload_text,
    upload_png_bytes_with_progress, upload_png_with_progress, upload_progress_channel,
    upload_saved_image_with_progress,
};

pub use clipboard::validate_file_clipboard_path;
pub use clipboard::{
    ImageClipboard, decode_editor_image_bytes, decode_editor_image_bytes_with_backing_and_cancel,
    decode_editor_image_bytes_with_cancel, load_editor_image, load_editor_image_with_cancel,
    load_editor_image_with_identity, load_editor_image_with_identity_and_limit,
    load_editor_image_with_identity_and_limit_with_cancel,
    load_editor_image_with_identity_limit_and_dimensions,
    load_editor_image_with_identity_limit_and_dimensions_with_cancel, load_editor_image_with_limit,
    load_png_thumbnail, load_saved_png,
};
#[cfg(unix)]
pub use clipboard::{install_file_clipboard_spawner, prepare_file_clipboard_uri};

/// Lower-case hexadecimal, for digests in names and records.
pub(crate) fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

mod capture_command;
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
mod hotkey;
mod store;
mod tray_command;
mod tray_look;
mod tray_menu;
pub use store::from_store;

/// The app's own folder of one kind. Copies from before the app was called Shotlet keep theirs:
/// moving it would strand the previous version, which an update restores if the new one fails.
fn app_folder(kind: fn(&directories::ProjectDirs) -> &std::path::Path) -> Option<std::path::PathBuf> {
    let folder = |name| {
        directories::ProjectDirs::from("", "lejylabs", name).map(|folders| kind(&folders).to_owned())
    };
    if let Some(store) = store::folder() {
        return folder("shotlet")?.file_name().map(|name| store.join(name));
    }
    folder("shotlet").map(|current| former_or(current, folder("screenshots")))
}

fn former_or(current: std::path::PathBuf, former: Option<std::path::PathBuf>) -> std::path::PathBuf {
    former.filter(|former| !current.exists() && former.is_dir()).unwrap_or(current)
}

#[cfg(test)]
#[test]
fn an_existing_folder_of_the_former_name_stays_in_use() {
    let root = std::env::temp_dir().join(format!("shotlet-folders-{}", uuid::Uuid::new_v4()));
    let (current, former) = (root.join("shotlet"), root.join("screenshots"));
    let chosen = || former_or(current.clone(), Some(former.clone()));
    assert_eq!(chosen(), current);
    std::fs::create_dir_all(&former).unwrap();
    assert_eq!(chosen(), former);
    std::fs::create_dir(&current).unwrap();
    assert_eq!(chosen(), current);
    std::fs::remove_dir_all(root).unwrap();
}
pub use capture_command::CaptureCommand;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use hotkey::CaptureHotkey;
pub use tray_command::TrayCommand;
pub use tray_look::TrayActivity;
pub use tray_menu::TrayMenuState;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix_desktop_services;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix_desktop_services::{
    UnixDesktopAction, UnixDesktopEvent, UnixDesktopServices, UnixShortcutOperation,
    UnixShortcutReport,
};

#[cfg(target_os = "windows")]
mod native_appearance;
#[cfg(target_os = "windows")]
pub use native_appearance::{apply_native_menus, follow_app_mode, system_sound};
#[cfg(target_os = "windows")]
mod pick_menu;
#[cfg(target_os = "windows")]
pub use pick_menu::{close_pick_menu, pick_from_menu};
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use tray::SpikeTray;

mod gif_colors;
mod gif_recording;
pub use gif_recording::GifRecording;
mod scroll_join;
pub use scroll_join::{JoinStep, ScrollEnd, ScrollJoin};
#[cfg(target_os = "windows")]
mod screen_area;
#[cfg(target_os = "windows")]
pub use screen_area::{ScreenArea, capture_scrolling_area};
#[cfg(target_os = "windows")]
mod folder_watch;
#[cfg(target_os = "windows")]
pub use folder_watch::{FolderEvent, FolderWatch, MAX_WATCHED_FOLDERS};
#[cfg(target_os = "windows")]
mod area_compose;
#[cfg(target_os = "windows")]
pub use area_compose::compose_desktop_areas;
#[cfg(target_os = "windows")]
mod recording_camera;
#[cfg(target_os = "windows")]
mod recording_edit;
#[cfg(target_os = "windows")]
pub use recording_edit::{RecordingCut, cut_file_name, cut_recording, recording_picture};
#[cfg(target_os = "windows")]
mod recording_gpu;
#[cfg(target_os = "windows")]
mod recording_pointer;
#[cfg(target_os = "windows")]
mod recording_process;
#[cfg(target_os = "windows")]
pub use recording_process::{
    can_record_h265, install_recording_process, recording_devices, try_recording_child,
};
#[cfg(target_os = "windows")]
mod recording_devices;
#[cfg(target_os = "windows")]
pub use recording_devices::RecordingDevices;
#[cfg(target_os = "windows")]
mod recording_sound;
#[cfg(target_os = "windows")]
mod screen_recording;
#[cfg(target_os = "windows")]
pub use screen_recording::{
    FinishedRecording, RecordingControl, RecordingFormat, RecordingOptions, record_screen_area,
};
#[cfg(target_os = "windows")]
mod desktop_window;
#[cfg(target_os = "windows")]
pub use desktop_window::{
    DesktopWindow, cursor_position, foreground_display_capture, foreground_window_capture, pointer_display,
    wait_for_desktop_compositor,
};

pub use capture::{
    CaptureBackend, CaptureCapabilities, CaptureError, CaptureRequest, CapturedImage,
    DisplayGeometry, DisplayInfo, ImageExportFormat, MAX_CAPTURE_BYTES, PixelFormat,
    RememberedRegion, WindowInfo, XcapBackend, capture_output_dir, export_saved_png,
    export_saved_png_as, png_without_metadata, save_png_bytes, validate_display_pixel_coordinates,
    validate_image_size,
};

/// The version of the source tree, or the one that the nightly build passes in.
pub fn version() -> &'static str {
    option_env!("SHOTLET_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use unix_desktop_services::{
    X11ShortcutRegistrar, shortcut_portal_owner, shortcut_portal_request,
};

#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use unix_desktop_services::{
    LinuxDesktopProcess, LinuxDesktopProcessOwner, LinuxTaskPortal, install_linux_desktop_spawner,
    serve_linux_desktop_child,
};

#[cfg(all(target_os = "macos", feature = "native-file-clipboard-fixture"))]
#[doc(hidden)]
pub use clipboard_input::inspect_owned_macos_file_pasteboard;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod native_credentials;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[doc(hidden)]
pub use native_credentials::{
    NativeCredentialCall, NativeCredentialExecutor, execute as execute_native_credential,
    install_native_credential_executor,
};

#[doc(hidden)]
pub use clipboard::{
    FileClipboardOwner, MAX_CLIPBOARD_TEXT_BYTES, NativeClipboardOutput,
    install_native_clipboard_spawner,
};
