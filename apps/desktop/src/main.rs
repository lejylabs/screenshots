mod audio_record;
mod autostart;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod autostart_macos;
#[cfg(target_os = "windows")]
mod autostart_windows;
mod capture_catalog;
mod capture_format_command;
mod capture_portal;
mod capture_regions;
mod capture_scheduling;
mod capture_sequence;
mod capture_task;
mod capture_worker;
mod cli;
mod clipboard_command;
mod desktop_integration;
#[cfg(target_os = "linux")]
mod desktop_services_process;
mod editor_document;
mod file_clipboard;
mod file_logging;
mod gif_assembly;
mod hash_file;
mod history_audit;
mod history_manage;
mod image_collection;
mod image_info;
mod image_tools;
mod image_url;
#[cfg(target_os = "linux")]
mod linux_start;
mod metadata_jpeg;
mod metadata_webp;
mod native_worker;
mod oauth_provider;
mod ocr;
#[cfg(target_os = "windows")]
mod ocr_windows_native;
#[cfg(target_os = "windows")]
mod ocr_windows;
mod png_metadata;
mod print_image;
mod qr;
mod record;
#[cfg(target_os = "windows")]
mod record_windows;
mod region_analysis;
mod s3;
mod screen_tools;
mod scroll_capture;
mod scroll_stitch;
mod sharex;
mod sharing_provider;
#[cfg(unix)]
mod sharing_provider_unix;
#[cfg(target_os = "windows")]
mod sharing_provider_windows;
#[cfg(any(unix, target_os = "windows"))]
mod sharing_provider_worker;
mod storage_backend;
mod task;
mod task_clipboard;
mod task_host;
#[cfg(all(test, unix))]
mod test_peer;
mod upload_batch;
mod upload_file;
mod upload_files;
mod upload_results;
#[cfg(target_os = "windows")]
mod windows_drop_spawn;
mod workflow;

fn main() {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(all(target_os = "windows", screenshots_native_drop_acceptance))]
    if arguments
        .first()
        .is_some_and(|value| value == "--owned-native-drop-acceptance")
    {
        let result = (|| {
            anyhow::ensure!(
                arguments.len() == 2,
                "One explicit acceptance case is required"
            );
            windows_drop_spawn::install()?;
            let case = arguments[1]
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Invalid acceptance case"))?;
            if case.starts_with("gpui-") {
                // URL drops use the real isolated executor; installation stores only a function pointer.
                capture_worker::install()?;
                app_ui::run_windows_native_drop_editor_acceptance(case)
            } else {
                app_ui::run_windows_native_drop_acceptance(case)
            }
        })();
        if let Err(error) = result {
            eprintln!("owned native acceptance: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    let result = launch(
        arguments,
        |arguments| {
            if app_core::try_finish_update(arguments)? {
                return Ok(true);
            }
            #[cfg(target_os = "linux")]
            if desktop_services_process::try_child(arguments)? {
                return Ok(true);
            }
            #[cfg(target_os = "windows")]
            if windows_drop_spawn::try_child(arguments)?
                || app_core::try_recording_child(arguments)?
            {
                return Ok(true);
            }
            if file_clipboard::try_child(arguments)? {
                return Ok(true);
            }
            if print_image::try_child(arguments)? {
                return Ok(true);
            }
            capture_worker::try_child(arguments)
        },
        || {
            #[cfg(target_os = "linux")]
            desktop_services_process::install()?;
            capture_worker::install()?;
            app_ui::install_image_tools(image_tools())?;
            storage_backend::install()?;
            file_clipboard::install()?;
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            app_ui::install_unix_native_drop_reader()?;
            #[cfg(target_os = "windows")]
            {
                windows_drop_spawn::install()?;
                app_core::install_recording_process();
            }
            Ok(())
        },
        cli::run,
        || {
            let mut args = std::env::args_os().skip(1);
            let open_image = args
                .next()
                .filter(|arg| arg == "--open")
                .and_then(|_| args.next())
                .map(|path| std::path::absolute(path).expect("Could not resolve image path"));
            #[cfg(target_os = "windows")]
            let at_login = open_image.is_none() && autostart_windows::started_by_store_task();
            #[cfg(not(target_os = "windows"))]
            let at_login = false;
            let desktop = move || app_ui::run_desktop(open_image, at_login, file_logging::init);
            #[cfg(target_os = "linux")]
            linux_start::run(desktop);
            #[cfg(not(target_os = "linux"))]
            desktop();
        },
    );
    capture_worker::drain_owned_workers();
    file_clipboard::drain_owned_workers();
    if let Err(error) = result {
        eprintln!("shotlet: {error:#}");
        std::process::exit(1);
    }
}

/// The same bounded implementations as the command line, for the app window.
fn image_tools() -> app_ui::ImageTools {
    app_ui::ImageTools {
        #[cfg(target_os = "windows")]
        text: ocr_windows_native::recognize,
        #[cfg(target_os = "windows")]
        text_languages: ocr_windows_native::languages,
        #[cfg(not(target_os = "windows"))]
        text: |pixels, language| {
            let language = if language.is_empty() { "eng" } else { language };
            let found = ocr::recognize_pixels(pixels, language)?;
            Ok(found["text"].as_str().unwrap_or_default().to_owned())
        },
        #[cfg(not(target_os = "windows"))]
        text_languages: || Ok(Vec::new()),
        qr: |pixels| {
            let found = qr::scan_pixels(pixels)?;
            Ok(found["codes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|code| code["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"))
        },
        qr_code: qr::generate_pixels,
        sha256: |path| Ok(hash_file::digest(path)?.0),
        autostart: autostart::state,
        #[cfg(target_os = "windows")]
        explorer_menu: desktop_integration::explorer_menu,
        notify: desktop_integration::submit_notification,
    }
}

fn launch(
    arguments: Vec<std::ffi::OsString>,
    try_child: impl FnOnce(&[std::ffi::OsString]) -> anyhow::Result<bool>,
    install: impl FnOnce() -> anyhow::Result<()>,
    cli: impl FnOnce(Vec<std::ffi::OsString>) -> anyhow::Result<bool>,
    run_desktop: impl FnOnce(),
) -> anyhow::Result<()> {
    if try_child(&arguments)? {
        return Ok(());
    }
    install()?;
    if cli(arguments)? {
        return Ok(());
    }
    run_desktop();
    Ok(())
}

#[cfg(test)]
#[path = "desktop_startup_tests.rs"]
mod desktop_startup_tests;
