use anyhow::{Context, Result, bail, ensure};
use app_core::{CaptureBackend, CapturedImage, ExportSize, PixelFormat, XcapBackend};
use serde_json::json;
use std::{ffi::OsString, path::Path, sync::Arc};

const HELP: &str = "screenshots — native capture and image tools

Desktop: screenshots [--show | --tray]
Open image: screenshots --open FILE
Headless commands (no desktop UI; outputs and uploads require explicit actions):
  screenshots --help | --version
  screenshots formats show|set-capture POLICY_JSON|set-library POLICY_JSON [--config FILE]
  screenshots formats validate FILE
  screenshots formats export NEW.json|import FILE [--config FILE]
  screenshots clipboard inspect|text|files|image-info
  screenshots clipboard image NEW.png
  screenshots autostart status|enable|disable
  screenshots desktop associations status|enable|disable
  screenshots desktop notify TITLE BODY
  screenshots hash-file FILE [--expect SHA256_HEX]
  screenshots print-image INPUT --printer NAME --paper a4|letter [--server HOST:PORT]
      (numeric loopback IPv4 server required on Linux/macOS; one page/copy; spool acceptance only)
  screenshots image convert INPUT OUTPUT [--width N] [--height N]
      [--rotate 90|180|270] [--flip-horizontal] [--flip-vertical]
      [--jpeg-quality 1..100] [--webp-quality 1..100]
  screenshots image compose INPUT OUTPUT [--padding N] [--background RRGGBB|RRGGBBAA]
      [--watermark FILE --at X Y]
  screenshots image resize INPUT OUTPUT WIDTH HEIGHT
  screenshots image remove-strip INPUT OUTPUT horizontal|vertical START LENGTH
  screenshots image combine horizontal|vertical OUTPUT INPUT INPUT [INPUT...]
  screenshots image compare FIRST SECOND OUTPUT.png
  screenshots image split INPUT DIRECTORY --columns N --rows N
  screenshots image info INPUT
  screenshots image-url URL OUTPUT [--allow-http] [--recipe FILE]
  screenshots image pixel INPUT X Y
  screenshots editor-document inspect SCENE.json
  screenshots editor-document render INPUT SCENE.json OUTPUT
  screenshots screen-color DISPLAY X Y [--global|--global-points]
  screenshots ruler X1 Y1 X2 Y2 [--dpi X_DPI Y_DPI]
  screenshots image metadata INPUT
  screenshots list displays|windows
  screenshots capture display|window ID OUTPUT
  screenshots capture region DISPLAY X Y WIDTH HEIGHT OUTPUT
  screenshots capture-regions DIRECTORY DISPLAY X Y WIDTH HEIGHT [DISPLAY X Y WIDTH HEIGHT...]
  screenshots capture desktop OUTPUT
  screenshots capture-sequence display ID DIRECTORY --count N --interval-ms MS
      [--start-at RFC3339] [--format png|jpeg|webp] [--jpeg-quality 1..100] [--webp-quality 1..100]
  screenshots capture-task display|window ID OUTPUT [--recipe FILE]
      [--delay-ms 0..3600000] [--jpeg-quality 1..100] [--webp-quality 1..100] [--upload PROFILE]
  screenshots capture-task region DISPLAY X Y WIDTH HEIGHT OUTPUT [same options]
  screenshots history DATABASE [--before ID] [--search WORDS]
  screenshots history-audit DATABASE [--cursor ID]
  screenshots history-manage import|remove|remove-missing|relink DATABASE ARGUMENTS...
  screenshots history-manage export DATABASE DIRECTORY original|strip-metadata|configured ID... [--config FILE]
  screenshots history-manage move DATABASE ID NEW_IMAGE
  screenshots history-manage transfer DATABASE ID NEW_IMAGE
  screenshots history-manage trash DATABASE DIRECTORY ID... (1–100 IDs)
  screenshots history-manage trash-list DATABASE [CURSOR]
  screenshots history-manage restore DATABASE TRASH_UUID [NEW_IMAGE]
  screenshots history-manage purge DATABASE TRASH_UUID... (1–100 IDs)
  screenshots history-manage retention DATABASE POLICY.json preview|apply
  screenshots history-manage index-identities DATABASE [CURSOR]
  screenshots history-manage pending-move DATABASE
  screenshots history-manage pending-save DATABASE
  screenshots history-manage recover-save DATABASE OPERATION finish|cancel
  screenshots history-manage recover-move DATABASE OPERATION finish|cancel
  screenshots history-manage recover-file DATABASE OPERATION finish|cancel
  screenshots history-query captures|uploads DATABASE [--order newest|oldest|date-newest|date-oldest]
      [--cursor ID|TIMESTAMP/ID] [--from YYYY-MM-DD] [--through YYYY-MM-DD]
      [--search TEXT] [--source all|captures|imports]
  screenshots storage check DATABASE
  screenshots storage backup DATABASE NEW_DATABASE
  screenshots storage inspect-parts DIRECTORY
  screenshots upload PROFILE PNG
  screenshots upload-images PROFILE IMAGE...
  screenshots upload-file PROFILE FILE
  screenshots upload-files PROFILE FILE... (1–20 files)
  screenshots link format plain|markdown|html [--label TEXT] (upload-result JSON on stdin)
  screenshots link qr OUTPUT.png (upload-result JSON on stdin)
  screenshots s3-upload PROFILE FILE
  screenshots provider-upload PROFILE FILE
  screenshots provider-credentials target|store|remove PROFILE
  screenshots oauth login|refresh|remove|target PROFILE [--allow-loopback-http]
  screenshots sharex inspect PROFILE [--options FILE]
  screenshots sharex image|file|text|url|url-sharing PROFILE INPUT_FILE [--options FILE]
  screenshots s3-credentials target|store|remove PROFILE
  screenshots credentials target|store|remove PROFILE_JSON [--username NAME]
  screenshots qr generate TEXT OUTPUT_PNG
  screenshots qr scan INPUT
  screenshots ocr INPUT [--language LANG]
  screenshots ocr-region DISPLAY X Y WIDTH HEIGHT [--language LANG]
  screenshots qr-region DISPLAY X Y WIDTH HEIGHT
  screenshots ocr-portal-region display|window X Y WIDTH HEIGHT [--language LANG]
  screenshots qr-portal-region display|window X Y WIDTH HEIGHT
  screenshots workflow RECIPE INPUT OUTPUT
  screenshots task run|validate PROFILE.json
  screenshots schedule add DATABASE ID PROFILE --at RFC3339 [--every-ms N --count N|--forever]
      [--until RFC3339] [--missed skip|once|pause] [--grace-ms N] [--wake]
  screenshots schedule list|serve DATABASE
  screenshots schedule pause|resume|remove DATABASE ID
  screenshots schedule resolve DATABASE RUN_ID complete|skip
  screenshots capture-catalog monitors|validate|bind|add|defaults|capture|run-task|host-config ...
  screenshots capture-portal display|window OUTPUT [--cursor exclude|include] [--delay-ms MS] [--recipe FILE]
  screenshots task-host validate CONFIG.json
  screenshots task-host serve CONFIG.json ENDPOINT.json
  screenshots task-host trigger ENDPOINT.json PROFILE_ID
  screenshots task-host status|stop ENDPOINT.json
  screenshots gif OUTPUT.gif --delay-ms N INPUT INPUT... (2–16 images)
  screenshots stitch-scroll OUTPUT MIN_OVERLAP INPUT INPUT [INPUT...]
  screenshots scroll-capture WINDOW OUTPUT.png --region X Y WIDTH HEIGHT [--steps N] [--wheel N] [--settle-ms N] [--delay-ms N] [--min-overlap N] [--tolerance N] [--trim-top N] [--trim-bottom N]
  screenshots scroll-capture-portal display|window OUTPUT.png --width N --height N --frames N --interval-ms N [--minimum-overlap N]
  screenshots record x11|gdigrab|avfoundation|portal-display|portal-window|test OUTPUT.mkv|OUTPUT.gif --seconds N --fps N --width N --height N
      [--x X --y Y] [--cursor show|hide] [--display ID] (display is required only for macOS avfoundation video)
      Portal modes require the selected raster to match --width/--height; offsets are unavailable.
      [--audio-mode test|pulse|alsa|dshow|avfoundation --audio-device NAME --audio-channels 1|2] (MKV only)
  screenshots record-audio test|pulse|alsa|dshow|avfoundation OUTPUT.wav --seconds N [--device NAME] [--channels 1|2]

Image input: PNG/JPEG/WebP, supported truecolor BMP or uncompressed TIFF, <=32 MiB encoded and <=256 MiB decoded.
Output: PNG/JPEG/WebP; image convert also supports BMP/TIFF output.
WebP is lossless unless --webp-quality is explicit.
Existing files are never replaced.
Convert resize does not upscale; image resize permits nearest-neighbour upscaling.
Convert width alone or height alone keeps the aspect ratio.
Capture reads desktop pixels only when explicitly requested; it saves one image
without history or clipboard output. Linux window capture requires X11/XWayland.
Upload is an explicit network action and prints the server-returned URL.
Upload profiles use the documented ShareX subset for .sxcu (case-insensitive),
or native destination JSON for any other extension; profiles are not saved.
Native platform capabilities/permissions still apply.
Credential store reads a secret from piped stdin; secrets are never arguments.
The profile must already contain an HTTPS credential reference/authentication.
";

/// Return false only for the pre-existing desktop launch arguments.
pub fn run(args: Vec<OsString>) -> Result<bool> {
    let Some(command) = args.first().and_then(|value| value.to_str()) else {
        ensure!(args.is_empty(), "Command must be UTF-8; use --help");
        return Ok(false);
    };
    match command {
        "formats" => crate::capture_format_command::run(&args[1..])?,
        "print-image" => crate::print_image::run(&args[1..])?,
        "--open" => {
            // A desktop menu starts the entry for images without a file.
            ensure!(
                args.len() == 1
                    || args.len() == 2
                        && !args[1].is_empty()
                        && args[1].as_encoded_bytes().len() <= 4096,
                "Usage: screenshots --open [FILE] (path at most 4096 bytes)"
            );
            return Ok(false);
        }
        "--show" | "--tray" | "--resource-probe" => return Ok(false),
        value if value.starts_with("--resource-probe=") || value.starts_with("--exit-after=") => {
            return Ok(false);
        }
        "--help" | "-h" => {
            ensure!(args.len() == 1, "--help takes no arguments");
            print!("{HELP}");
        }
        "--version" | "-V" => {
            ensure!(args.len() == 1, "--version takes no arguments");
            println!("screenshots {}", app_core::version());
        }
        "image"
            if args.get(1).is_some_and(|arg| {
                arg == "compose" || arg == "resize" || arg == "remove-strip"
            }) =>
        {
            crate::image_tools::run(&args[1..])?
        }
        "image"
            if args
                .get(1)
                .is_some_and(|arg| arg == "combine" || arg == "compare" || arg == "split") =>
        {
            crate::image_collection::run(&args[1..])?
        }
        "image"
            if args
                .get(1)
                .is_some_and(|arg| arg == "info" || arg == "pixel") =>
        {
            crate::image_info::run(&args[1..])?
        }
        "image" if args.get(1).is_some_and(|arg| arg == "metadata") => {
            crate::png_metadata::run(&args[2..])?
        }
        "image" => convert(&args[1..])?,
        "list" => list(&args[1..])?,
        "capture" => capture(&args[1..])?,
        "capture-regions" => crate::capture_regions::run(&args[1..])?,
        "capture-sequence" => crate::capture_sequence::run(&args[1..])?,
        "capture-task" => crate::capture_task::run(&args[1..])?,
        "autostart" => crate::autostart::run(&args[1..])?,
        "history" => history(&args[1..])?,
        "history-audit" => crate::history_audit::run(&args[1..])?,
        "history-manage" => crate::history_manage::run(&args[1..])?,
        "hash-file" => crate::hash_file::run(&args[1..])?,
        "clipboard" => crate::clipboard_command::run(&args[1..])?,
        "screen-color" => crate::screen_tools::run(&args[1..], true)?,
        "ruler" => crate::screen_tools::run(&args[1..], false)?,
        "image-url" => crate::image_url::run(&args[1..])?,
        "editor-document" => crate::editor_document::run(&args[1..])?,
        "history-query" => history_query(&args[1..])?,
        "storage" => storage(&args[1..])?,
        "credentials" => credentials(&args[1..])?,
        "qr" => crate::qr::run(&args[1..])?,
        "ocr" => crate::ocr::run(&args[1..])?,
        "ocr-region" => {
            crate::region_analysis::run(&args[1..], crate::region_analysis::Analysis::Ocr)?
        }
        "qr-region" => {
            crate::region_analysis::run(&args[1..], crate::region_analysis::Analysis::Qr)?
        }
        "ocr-portal-region" => {
            crate::region_analysis::run_portal(&args[1..], crate::region_analysis::Analysis::Ocr)?
        }
        "qr-portal-region" => {
            crate::region_analysis::run_portal(&args[1..], crate::region_analysis::Analysis::Qr)?
        }
        "workflow" => crate::workflow::run(&args[1..])?,
        "task" => crate::task::run(&args[1..])?,
        "schedule" => crate::capture_scheduling::run(&args[1..])?,
        "capture-catalog" => crate::capture_catalog::run(&args[1..])?,
        "capture-portal" => crate::capture_portal::run(&args[1..])?,
        "task-host" => crate::task_host::run(&args[1..])?,
        "gif" => crate::gif_assembly::run(&args[1..])?,
        "stitch-scroll" => crate::scroll_stitch::run(&args[1..])?,
        "scroll-capture" => crate::scroll_capture::run(&args[1..])?,
        "scroll-capture-portal" => crate::capture_portal::run_scroll(&args[1..])?,
        "record" => crate::record::run(&args[1..])?,
        "record-audio" => crate::audio_record::run(&args[1..])?,
        "desktop" => crate::desktop_integration::run(&args[1..])?,
        "upload-images" => crate::upload_batch::run(&args[1..])?,
        "upload-file" => crate::upload_file::run(&args[1..])?,
        "upload-files" => crate::upload_files::run(&args[1..])?,
        "link" => crate::upload_results::run(&args[1..])?,
        "s3-upload" => crate::s3::upload(&args[1..])?,
        "provider-upload" => crate::sharing_provider::upload(&args[1..])?,
        "provider-credentials" => crate::sharing_provider::credentials(&args[1..])?,
        "oauth" => crate::oauth_provider::run(&args[1..])?,
        "sharex" => crate::sharex::run(&args[1..])?,
        #[cfg(any(unix, target_os = "windows"))]
        "provider-engine" => crate::sharing_provider_worker::run(&args[1..])?,
        "s3-credentials" => crate::s3::credentials(&args[1..])?,
        "upload" => {
            ensure!(args.len() == 3, "Usage: screenshots upload PROFILE PNG");
            crate::sharex::single(&args[1..], true)?;
        }
        _ => bail!("Unknown command; use --help"),
    }
    Ok(true)
}

pub(crate) fn load_upload_profile(path: &Path) -> Result<app_core::UploadDestination> {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("sxcu"))
    {
        Ok(app_core::UploadDestination::from_sharex(path)?.0)
    } else {
        app_core::UploadDestination::load(path)
    }
}

fn text(value: &OsString) -> Result<&str> {
    value.to_str().context("Option must be valid UTF-8")
}

fn number<T: std::str::FromStr>(value: &OsString) -> Result<T> {
    text(value)?
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid numeric argument"))
}

#[cfg(test)]
#[path = "cli_parser_fuzz_tests.rs"]
mod structured_parser_fuzz_tests;

pub(crate) fn frame(pixels: image::RgbaImage) -> CapturedImage {
    CapturedImage {
        desktop_layout: None,
        display_id: String::new(),
        window_id: None,
        width: pixels.width(),
        height: pixels.height(),
        png_path: Default::default(),
        pixels: Arc::new(pixels),
        elapsed_ms: 0,
        source_format: PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
    }
}

fn convert(args: &[OsString]) -> Result<()> {
    ensure!(
        args.len() >= 3 && text(&args[0])? == "convert",
        "Usage: screenshots image convert INPUT OUTPUT [options]"
    );
    let mut width = None;
    let mut height = None;
    let mut rotation = 0;
    let mut horizontal = false;
    let mut vertical = false;
    let mut quality = app_core::DEFAULT_JPEG_QUALITY;
    let mut webp_quality = None;
    let mut seen = std::collections::HashSet::new();
    let mut index = 3;
    while index < args.len() {
        let option = text(&args[index])?;
        ensure!(seen.insert(option), "Duplicate option");
        match option {
            "--flip-horizontal" => horizontal = true,
            "--flip-vertical" => vertical = true,
            "--width" | "--height" | "--rotate" | "--jpeg-quality" | "--webp-quality" => {
                index += 1;
                let value = args.get(index).context("Missing option value")?;
                match option {
                    "--width" => width = Some(number::<u32>(value)?),
                    "--height" => height = Some(number::<u32>(value)?),
                    "--rotate" => {
                        rotation = number::<u16>(value)?;
                        ensure!(
                            matches!(rotation, 90 | 180 | 270),
                            "Rotation must be 90, 180 or 270"
                        );
                    }
                    "--webp-quality" => {
                        let value = number::<u8>(value)?;
                        ensure!((1..=100).contains(&value), "WebP quality must be 1..100");
                        webp_quality = Some(value);
                    }
                    _ => {
                        quality = number::<u8>(value)?;
                        ensure!((1..=100).contains(&quality), "JPEG quality must be 1..100");
                    }
                }
            }
            _ => bail!("Unknown image option; use --help"),
        }
        index += 1;
    }
    let destination = Path::new(&args[2]);
    let bmp = destination
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bmp"));
    let tiff = destination.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("tif") || extension.eq_ignore_ascii_case("tiff")
    });
    let output_format = if bmp || tiff {
        None
    } else {
        Some(app_core::ImageExportFormat::from_path(destination)?)
    };
    ensure!(
        webp_quality.is_none() || output_format == Some(app_core::ImageExportFormat::WebP),
        "--webp-quality requires a WebP output path"
    );
    ensure!(
        webp_quality.is_none() || !seen.contains("--jpeg-quality"),
        "Choose either WebP or JPEG quality"
    );
    ensure!(
        !(bmp || tiff) || !seen.contains("--jpeg-quality"),
        "BMP/TIFF output does not accept JPEG quality"
    );
    let size = match (width, height) {
        (Some(width), Some(height)) => ExportSize::Exact(width, height),
        (Some(width), None) => ExportSize::Width(width),
        (None, Some(height)) => ExportSize::Height(height),
        _ => ExportSize::Original,
    };
    size.validate()?;
    ensure!(!destination.try_exists()?, "Output already exists");
    let mut pixels = app_core::load_editor_image(Path::new(&args[1]))?;
    match rotation {
        90 => pixels = image::imageops::rotate90(&pixels),
        180 => image::imageops::rotate180_in_place(&mut pixels),
        270 => pixels = image::imageops::rotate270(&pixels),
        _ => {}
    }
    if horizontal {
        image::imageops::flip_horizontal_in_place(&mut pixels);
    }
    if vertical {
        image::imageops::flip_vertical_in_place(&mut pixels);
    }
    let image = frame(pixels);
    let dimensions = size.dimensions(image.width, image.height)?;
    let format = if bmp || tiff {
        let pixels = if dimensions == (image.width, image.height) {
            image.pixels.clone()
        } else {
            Arc::new(app_core::downscale_export(&image.pixels, size)?)
        };
        drop(image);
        if bmp {
            app_core::save_bmp(&pixels, destination)?;
            "bmp"
        } else {
            app_core::save_tiff(&pixels, destination)?;
            "tiff"
        }
    } else if let Some(webp_quality) = webp_quality {
        let pixels = if dimensions == (image.width, image.height) {
            image.pixels.clone()
        } else {
            Arc::new(app_core::downscale_export(&image.pixels, size)?)
        };
        drop(image);
        app_core::save_lossy_webp(&pixels, destination, webp_quality, || false)?;
        "webp"
    } else {
        image.save_image_as(destination, quality, size)?.extension()
    };
    println!(
        "{}",
        json!({"format": format, "width": dimensions.0, "height": dimensions.1})
    );
    Ok(())
}

fn list(args: &[OsString]) -> Result<()> {
    ensure!(args.len() == 1, "Usage: screenshots list displays|windows");
    let backend = XcapBackend::new(std::path::PathBuf::new());
    let rows = match text(&args[0])? {
        "displays" => backend
            .list_displays()?
            .into_iter()
            .map(|d| {
                json!({
                    "id": d.id, "name": d.name, "x": d.x, "y": d.y,
                    "width": d.width, "height": d.height, "scale": d.scale_factor,
                    "primary": d.is_primary, "rotation": d.rotation,
                    "origin_coordinate_space": if cfg!(target_os = "macos") { "quartz_global_points" } else { "desktop_physical_pixels" },
                    "size_coordinate_space": if cfg!(target_os = "macos") && d.mac_coordinates.is_none() { "quartz_points" } else { "display_local_native_pixels" },
                    "native_geometry_verified": !cfg!(target_os = "macos") || d.mac_coordinates.is_some(),
                    "geometry_status": if cfg!(target_os = "macos") && d.mac_coordinates.is_none() { "unverified_integer_point_hints" } else { "native_pixels_verified" }, "mac_coordinates": d.mac_coordinates
                })
            })
            .collect::<Vec<_>>(),
        "windows" => backend
            .list_windows()?
            .into_iter()
            .map(|w| {
                json!({
                    "id": w.id, "title": w.title
                })
            })
            .collect(),
        _ => bail!("Choose displays or windows"),
    };
    println!("{}", json!(rows));
    Ok(())
}

fn capture(args: &[OsString]) -> Result<()> {
    if args.first().is_some_and(|arg| arg == "desktop") {
        ensure!(args.len() == 2, "Usage: screenshots capture desktop OUTPUT");
        let destination = Path::new(&args[1]);
        app_core::ImageExportFormat::from_path(destination)?;
        ensure!(!destination.try_exists()?, "Output already exists");
        let image =
            app_core::capture_stitched_desktop(&XcapBackend::new(std::path::PathBuf::new()))?;
        image.save_image_as(
            destination,
            app_core::DEFAULT_JPEG_QUALITY,
            ExportSize::Original,
        )?;
        let mut value = json!({"width": image.width, "height": image.height});
        if let Some(layout) = &image.desktop_layout {
            value["desktop_layout"] = serde_json::to_value(&**layout)?;
        }
        println!("{value}");
        return Ok(());
    }
    ensure!(
        args.len() >= 3,
        "Usage: screenshots capture display|window ID OUTPUT; or region DISPLAY X Y WIDTH HEIGHT OUTPUT"
    );
    let kind = text(&args[0])?;
    ensure!(
        matches!(
            (kind, args.len()),
            ("display" | "window", 3) | ("region", 7)
        ),
        "Invalid capture arguments; use --help"
    );
    let destination = Path::new(args.last().context("Missing output path")?);
    app_core::ImageExportFormat::from_path(destination)?;
    ensure!(!destination.try_exists()?, "Output already exists");
    let backend = XcapBackend::new(std::path::PathBuf::new());
    let id = text(&args[1])?;
    let image = match kind {
        "display" => backend.capture_display(id)?,
        "window" => backend.capture_window(id)?,
        _ => backend.capture_region(
            id,
            number(&args[2])?,
            number(&args[3])?,
            number(&args[4])?,
            number(&args[5])?,
        )?,
    };
    image.save_image_as(
        destination,
        app_core::DEFAULT_JPEG_QUALITY,
        ExportSize::Original,
    )?;
    println!("{}", json!({"width": image.width, "height": image.height}));
    Ok(())
}

fn history(args: &[OsString]) -> Result<()> {
    ensure!(
        !args.is_empty() && args.len() % 2 == 1,
        "Usage: screenshots history DATABASE [--before ID] [--search WORDS]"
    );
    let database = Path::new(&args[0]);
    ensure!(database.is_file(), "History database does not exist");
    app_core::check_history_database(database)?;
    let mut before = None;
    let mut search = None;
    for pair in args[1..].as_chunks::<2>().0 {
        match text(&pair[0])? {
            "--before" if before.is_none() => {
                let value = number::<i64>(&pair[1])?;
                ensure!(value > 0, "History cursor must be positive");
                before = Some(value);
            }
            "--search" if search.is_none() => search = Some(text(&pair[1])?),
            _ => bail!("Unknown or duplicate history option"),
        }
    }
    let mut entries = if let Some(search) = search {
        app_core::search_capture_history(
            database,
            before,
            app_core::HistoryFilter::All,
            search,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )?
    } else {
        app_core::capture_history_page(database, before)?
    };
    let has_more = entries.len() > 20;
    entries.truncate(20);
    let cursor = entries.last().map(|entry| entry.id);
    println!(
        "{}",
        json!({"entries": entries.into_iter().map(|entry| json!({
        "id": entry.id, "path": entry.path, "width": entry.width,
        "height": entry.height, "created_at": entry.created_at
    })).collect::<Vec<_>>(), "has_more": has_more, "next_before": if has_more {cursor} else {None}})
    );
    Ok(())
}

fn history_query(args: &[OsString]) -> Result<()> {
    ensure!(
        args.len() >= 2 && args.len().is_multiple_of(2),
        "Usage: screenshots history-query captures|uploads DATABASE [options]"
    );
    let kind = text(&args[0])?;
    ensure!(
        matches!(kind, "captures" | "uploads"),
        "Choose captures or uploads"
    );
    let mut query = app_core::HistoryQuery::default();
    let mut chronological = false;
    let mut cursor_value = None;
    let mut seen = std::collections::HashSet::new();
    for pair in args[2..].as_chunks::<2>().0 {
        let option = text(&pair[0])?;
        ensure!(seen.insert(option), "Duplicate history-query option");
        let value = text(&pair[1])?;
        match option {
            "--order" => {
                query.sort = match value {
                    "newest" => app_core::HistorySort::Newest,
                    "oldest" => app_core::HistorySort::Oldest,
                    "date-newest" => {
                        chronological = true;
                        app_core::HistorySort::Newest
                    }
                    "date-oldest" => {
                        chronological = true;
                        app_core::HistorySort::Oldest
                    }
                    _ => bail!("Order must be newest, oldest, date-newest or date-oldest"),
                }
            }
            "--cursor" => cursor_value = Some(value),
            "--from" => query.from = Some(value.into()),
            "--through" => query.through = Some(value.into()),
            "--search" => query.text = value.into(),
            "--source" => {
                query.filter = match value {
                    "all" => app_core::HistoryFilter::All,
                    "captures" => app_core::HistoryFilter::Captures,
                    "imports" => app_core::HistoryFilter::Imports,
                    "recordings" => app_core::HistoryFilter::Recordings,
                    _ => bail!("Source must be all, captures, imports or recordings"),
                }
            }
            _ => bail!("Unknown history-query option"),
        }
    }
    let date_cursor = if chronological {
        cursor_value
            .map(str::parse::<app_core::HistoryDateCursor>)
            .transpose()?
    } else {
        query.cursor = cursor_value
            .map(str::parse::<i64>)
            .transpose()
            .context("Invalid history cursor")?;
        None
    };
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let database = Path::new(&args[1]);
    let result = if chronological && kind == "captures" {
        let page = app_core::query_capture_history_by_date(
            database,
            &query,
            date_cursor.as_ref(),
            cancel,
        )?;
        json!({"entries":page.entries.into_iter().map(|entry| json!({"id":entry.id,"path":entry.path,"width":entry.width,"height":entry.height,"created_at":entry.created_at})).collect::<Vec<_>>(),"has_more":page.has_more,"next_cursor":page.next_cursor.map(|cursor| cursor.to_string())})
    } else if chronological {
        let page =
            app_core::query_upload_history_by_date(database, &query, date_cursor.as_ref(), cancel)?;
        json!({"entries":page.entries.into_iter().map(|entry| json!({"id":entry.id,"filename":entry.filename,"origin":entry.origin,"url":entry.url,"created_at":entry.created_at})).collect::<Vec<_>>(),"has_more":page.has_more,"next_cursor":page.next_cursor.map(|cursor| cursor.to_string())})
    } else if kind == "captures" {
        let page = app_core::query_capture_history(database, &query, cancel)?;
        json!({"entries":page.entries.into_iter().map(|entry| json!({"id":entry.id,"path":entry.path,"width":entry.width,"height":entry.height,"created_at":entry.created_at})).collect::<Vec<_>>(),"has_more":page.has_more,"next_cursor":page.next_cursor})
    } else {
        let page = app_core::query_upload_history(database, &query, cancel)?;
        json!({"entries":page.entries.into_iter().map(|entry| json!({"id":entry.id,"filename":entry.filename,"origin":entry.origin,"url":entry.url,"created_at":entry.created_at})).collect::<Vec<_>>(),"has_more":page.has_more,"next_cursor":page.next_cursor})
    };
    println!("{result}");
    Ok(())
}

fn storage(args: &[OsString]) -> Result<()> {
    ensure!(
        args.len() >= 2,
        "Usage: screenshots storage check|backup|inspect-parts PATH [NEW_DATABASE]"
    );
    match text(&args[0])? {
        "check" if args.len() == 2 => {
            let health = app_core::check_history_database(Path::new(&args[1]))?;
            println!(
                "{}",
                json!({"schema_version": health.schema_version, "quick_check": health.quick_check})
            );
        }
        "backup" if args.len() == 3 => {
            app_core::backup_history_database(Path::new(&args[1]), Path::new(&args[2]), || false)?;
            println!("{}", json!({"completed": true}));
        }
        "inspect-parts" if args.len() == 2 => {
            let inspection = app_core::inspect_part_files(Path::new(&args[1]), || false)?;
            let candidates = inspection
                .candidates
                .iter()
                .map(|path| path.to_string_lossy())
                .collect::<Vec<_>>();
            println!(
                "{}",
                json!({"candidates": candidates, "path_encoding": "lossy UTF-8 display", "inspected_entries": inspection.inspected_entries, "truncated": inspection.truncated,
                "ownership": "unknown; candidates may still be active; nothing was deleted"})
            );
        }
        _ => bail!("Invalid storage command; use --help"),
    }
    Ok(())
}

fn credentials(args: &[OsString]) -> Result<()> {
    use std::io::{IsTerminal, Read};
    ensure!(
        args.len() >= 2,
        "Usage: screenshots credentials target|store|remove PROFILE_JSON [--username NAME]"
    );
    let action = text(&args[0])?;
    let destination = app_core::UploadDestination::load(Path::new(&args[1]))?;
    let target = destination
        .credential_target()
        .context("Profile needs an HTTPS credential reference")?;
    match action {
        "target" if args.len() == 2 => println!("{}", json!({"target": target})),
        "remove" if args.len() == 2 => {
            destination.detach_credential()?;
            println!(
                "{}",
                json!({"removed": true, "profile_file_changed": false})
            );
        }
        "store" if args.len() == 2 || (args.len() == 4 && args[2] == "--username") => {
            ensure!(
                !std::io::stdin().is_terminal(),
                "Pipe the secret through stdin; interactive secret echo is disabled"
            );
            let mut bytes = zeroize::Zeroizing::new(Vec::new());
            std::io::stdin().lock().take(8193).read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= 8192, "Credential input exceeds its limit");
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
                if bytes.last() == Some(&b'\r') {
                    bytes.pop();
                }
            }
            let secret = std::str::from_utf8(&bytes).context("Credential input must be UTF-8")?;
            let reference = destination
                .credential_reference()
                .context("Missing credential reference")?
                .to_owned();
            let authentication = destination
                .authentication()
                .unwrap_or(app_core::UploadAuthentication::Bearer);
            let username = if args.len() == 4 {
                text(&args[3])?.to_owned()
            } else {
                String::new()
            };
            destination.attach_credential(
                reference,
                authentication,
                username,
                secret.to_owned(),
            )?;
            println!("{}", json!({"stored": true, "profile_file_changed": false}));
        }
        _ => bail!("Invalid credentials command; use --help"),
    }
    Ok(())
}
