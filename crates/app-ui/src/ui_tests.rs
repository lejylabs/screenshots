use super::*;
#[path = "format_catalog_ui_tests.rs"]
mod format_catalog_tests;
use crate::ui::test::TestWindowExt;
use gpui::{AppContext, TestAppContext, px, rgb};

#[gpui::test]
fn png_save_without_history_keeps_pixels_and_clipboard_status(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-no-history-{}",
        app_core::cuid2(24)
    ));
    std::fs::create_dir(&root).unwrap();
    let target = root.join("capture.png");
    let pixels = Arc::new(image::RgbaImage::from_pixel(
        3,
        2,
        image::Rgba([7, 11, 13, 255]),
    ));
    let shot = CapturedImage {
        desktop_layout: None,
        display_id: "fixture".into(),
        window_id: None,
        width: 3,
        height: 2,
        pixels: pixels.clone(),
        png_path: target.clone(),
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
    };
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.history_database = None;
            this.last_capture = Some(shot.clone());
            this.clipboard_status = "Clipboard: prior completed copy".into();
            this.output_captures(vec![shot], false, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.saving && !this.quitting);
            assert!(this.last_saved.is_none());
            assert!(Arc::ptr_eq(
                &this.last_capture.as_ref().unwrap().pixels,
                &pixels
            ));
            assert!(this.save_status.contains("History storage is unavailable"));
            assert_eq!(this.clipboard_status, "Clipboard: prior completed copy");
            this.save_capture_as(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(target.clone()));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.saving && this.last_saved.is_none());
            assert!(Arc::ptr_eq(
                &this.last_capture.as_ref().unwrap().pixels,
                &pixels
            ));
            assert!(this.save_status.contains("History storage is unavailable"));
            assert_eq!(this.clipboard_status, "Clipboard: prior completed copy");
        })
        .unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(root).unwrap();
}

#[gpui::test]
fn failed_capture_batch_keeps_every_source_and_save_as_retries_all(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-failed-batch-{}",
        app_core::cuid2(24)
    ));
    std::fs::create_dir(&root).unwrap();
    let pixels = [
        Arc::new(image::RgbaImage::from_pixel(
            3,
            2,
            image::Rgba([7, 11, 13, 255]),
        )),
        Arc::new(image::RgbaImage::from_pixel(
            3,
            2,
            image::Rgba([31, 37, 41, 255]),
        )),
    ];
    let weak = [Arc::downgrade(&pixels[0]), Arc::downgrade(&pixels[1])];
    let shots: Vec<_> = pixels
        .iter()
        .enumerate()
        .map(|(index, pixels)| CapturedImage {
            desktop_layout: None,
            display_id: format!("fixture-{index}"),
            window_id: None,
            width: 3,
            height: 2,
            pixels: pixels.clone(),
            png_path: root.join(format!("capture-{index}.png")),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        })
        .collect();
    let render = render_thumbnail(shots.last().unwrap());
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.history_database = None;
            this.finish_quick_capture(shots, render, CaptureOutputProfile::SaveOnly, cx);
        })
        .unwrap();
    drop(pixels);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.saving && !this.copying);
            assert_eq!(this.failed_capture_saves.len(), 2);
            assert!(this.failed_capture_saves.capacity() <= 32);
            let admitted = this
                .failed_capture_saves
                .iter()
                .try_fold(0u64, |total, capture| {
                    total.checked_add(capture.pixels.as_raw().capacity() as u64)
                })
                .unwrap();
            assert!(admitted <= app_core::MAX_CAPTURE_BYTES);
            for (capture, weak) in this.failed_capture_saves.iter().zip(&weak) {
                assert!(Arc::ptr_eq(&capture.pixels, &weak.upgrade().unwrap()));
            }
            assert!(this.save_status.contains("2 unsaved screenshot(s)"));
            assert_eq!(this.clipboard_status, "Clipboard unchanged (Save only)");
            this.save_capture_as(cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert_eq!(this.failed_capture_saves.len(), 2);
            assert!(weak.iter().all(|source| source.upgrade().is_some()));
            this.history_database = Some(root.join("history.sqlite3"));
            this.save_capture_as(cx);
        })
        .unwrap();
    let chosen = root.join("chosen.png");
    cx.simulate_new_path_selection(|_| Some(chosen.clone()));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(this.failed_capture_saves.is_empty() && this.last_capture.is_none());
            assert!(!this.saving && !this.copying);
            assert_eq!(this.save_status, "Save: 2 image(s) saved");
            assert_eq!(this.last_saved.as_ref(), Some(&chosen));
            assert_eq!(this.clipboard_status, "Clipboard unchanged (Save only)");
        })
        .unwrap();
    assert!(weak.iter().all(|source| source.upgrade().is_none()));
    assert_eq!(
        image::open(root.join("capture-0.png"))
            .unwrap()
            .into_rgba8()
            .get_pixel(0, 0)
            .0,
        [7, 11, 13, 255]
    );
    assert_eq!(
        image::open(&chosen).unwrap().into_rgba8().get_pixel(0, 0).0,
        [31, 37, 41, 255]
    );
    assert!(!root.join("capture-1.png").exists());
    assert_eq!(
        app_core::capture_history_page(&root.join("history.sqlite3"), None)
            .unwrap()
            .len(),
        2
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn partial_capture_batch_releases_saved_pixels_and_retries_only_unsaved_source(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-partial-batch-{}",
        app_core::cuid2(24)
    ));
    std::fs::create_dir(&root).unwrap();
    // A file where the folder of the first image has to be.
    let first = root.join("2");
    std::fs::write(&first, b"existing foreign target").unwrap();
    let pixels = [
        Arc::new(image::RgbaImage::from_pixel(
            2,
            1,
            image::Rgba([71, 73, 79, 255]),
        )),
        Arc::new(image::RgbaImage::from_pixel(
            3,
            1,
            image::Rgba([83, 89, 97, 255]),
        )),
    ];
    let weak = [Arc::downgrade(&pixels[0]), Arc::downgrade(&pixels[1])];
    let shots: Vec<_> = pixels
        .iter()
        .enumerate()
        .map(|(index, pixels)| CapturedImage {
            desktop_layout: None,
            display_id: format!("fixture-{index}"),
            window_id: None,
            width: pixels.width(),
            height: 1,
            pixels: pixels.clone(),
            png_path: root.join(format!("capture-{index}.png")),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        })
        .collect();
    let render = render_thumbnail(shots.last().unwrap());
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.preferences.folder_template = "{width}".into();
            this.history_database = Some(root.join("history.sqlite3"));
            this.finish_quick_capture(shots, render, CaptureOutputProfile::SaveOnly, cx);
        })
        .unwrap();
    drop(pixels);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert_eq!(this.failed_capture_saves.len(), 1);
            assert_eq!(
                this.last_capture.as_ref().unwrap().pixels.get_pixel(0, 0).0,
                [71, 73, 79, 255]
            );
            assert!(weak[0].upgrade().is_some() && weak[1].upgrade().is_none());
            assert!(this.save_status.contains("1/2 image(s) saved"));
            this.save_capture_as(cx);
        })
        .unwrap();
    let recovered = root.join("recovered.png");
    cx.simulate_new_path_selection(|_| Some(recovered.clone()));
    cx.run_until_parked();
    assert!(weak.iter().all(|source| source.upgrade().is_none()));
    assert_eq!(std::fs::read(first).unwrap(), b"existing foreign target");
    assert_eq!(
        image::open(recovered)
            .unwrap()
            .into_rgba8()
            .get_pixel(0, 0)
            .0,
        [71, 73, 79, 255]
    );
    assert_eq!(
        app_core::capture_history_page(&root.join("history.sqlite3"), None)
            .unwrap()
            .len(),
        2
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn new_capture_session_releases_failed_batch_and_cancels_previous_capture(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-retired-batch-{}",
        app_core::cuid2(24)
    ));
    std::fs::create_dir(&root).unwrap();
    let pixels = [
        Arc::new(image::RgbaImage::from_pixel(
            2,
            1,
            image::Rgba([43, 47, 53, 255]),
        )),
        Arc::new(image::RgbaImage::from_pixel(
            2,
            1,
            image::Rgba([59, 61, 67, 255]),
        )),
    ];
    let weak = [Arc::downgrade(&pixels[0]), Arc::downgrade(&pixels[1])];
    let shots: Vec<_> = pixels
        .iter()
        .enumerate()
        .map(|(index, pixels)| CapturedImage {
            desktop_layout: None,
            display_id: format!("fixture-{index}"),
            window_id: None,
            width: 2,
            height: 1,
            pixels: pixels.clone(),
            png_path: root.join(format!("capture-{index}.png")),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        })
        .collect();
    let render = render_thumbnail(shots.last().unwrap());
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.history_database = None;
            this.finish_quick_capture(shots, render, CaptureOutputProfile::SaveOnly, cx);
        })
        .unwrap();
    drop(pixels);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert_eq!(this.failed_capture_saves.len(), 2);
            let obsolete = app_core::NativeCaptureCancellation::default();
            this.native_capture_cancel = Some(obsolete.clone());
            this.begin_capturing(cx);
            assert!(obsolete.check().is_err());
            assert!(this.failed_capture_saves.is_empty() && this.last_capture.is_none());
            assert!(weak.iter().all(|source| source.upgrade().is_none()));
            this.finish_capturing(cx);
        })
        .unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(root).unwrap();
}

#[gpui::test]
fn native_capture_tokens_are_operation_owned_and_quit_cancels_the_current_job(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let (old, current, sources) = handle
        .update(cx, |this, _, cx| {
            this.begin_capturing(cx);
            let old = this.native_capture_cancel.as_ref().unwrap().clone();
            this.finish_capturing(cx);
            this.begin_capturing(cx);
            let current = this.native_capture_cancel.as_ref().unwrap().clone();
            let sources = app_core::NativeCaptureCancellation::default();
            this.native_sources_cancel = Some(sources.clone());
            this.refreshing = true;
            (old, current, sources)
        })
        .unwrap();
    old.cancel();
    assert!(current.check().is_ok());
    cx.update(close_application);
    assert!(current.check().is_err());
    assert!(sources.check().is_err());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.quitting && this.capturing && this.refreshing);
            this.finish_capturing(cx);
            assert!(this.native_capture_cancel.is_none());
            this.refreshing = false;
            this.native_sources_cancel = None;
        })
        .unwrap();
}

fn shortcut(key: &str) -> String {
    format!(
        "{}-{key}",
        if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        }
    )
}

#[gpui::test]
fn open_with_waits_for_settings_and_uses_the_existing_image_worker(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let path = std::env::temp_dir().join(format!(
        "shotlet-open-with-{}.png",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let pixels = image::RgbaImage::from_pixel(3, 2, image::Rgba([7, 22, 37, 128]));
    pixels.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = path.parent().map(PathBuf::from);
            this.settings_loading = true;
            this.queue_open_image(path.clone(), cx);
            assert_eq!(this.pending_open_image.as_ref(), Some(&path));
            assert!(!this.capturing);
            this.settings_loading = false;
            this.saving = true;
            this.finish_quit_if_idle(cx);
            assert!(this.pending_open_image.is_some());
            this.saving = false;
            this.finish_quit_if_idle(cx);
            assert!(this.pending_open_image.is_none());
            assert!(this.capturing);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.editor.is_some());
            assert!(!this.capturing);
            assert!(this.last_saved.is_none());
            assert!(this.last_capture.is_none());
            let editor = this.editor.take().unwrap();
            editor
                .update(cx, |editor, window, _| {
                    editor.release_images(window);
                    window.remove_window();
                })
                .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn file_open_urls_are_local_bounded_and_decode_paths_only() {
    assert_eq!(
        file_open_url("file:///tmp/a%20b%23c%3Fd.png").unwrap(),
        PathBuf::from("/tmp/a b#c?d.png")
    );
    assert_eq!(
        file_open_url("file://localhost/tmp/a.png").unwrap(),
        PathBuf::from("/tmp/a.png")
    );
    for value in [
        "https://example.invalid/a.png",
        "file://remote/tmp/a.png",
        "file:///tmp/a?token=1",
        "file:///tmp/a#part",
        "file:///tmp/%",
        "file:///tmp/%00.png",
    ] {
        assert!(file_open_url(value).is_err());
    }
}

#[gpui::test]
fn transparent_overlays_keep_their_alpha_surface_across_theme_changes(cx: &mut TestAppContext) {
    struct OverlayContent;
    impl Render for OverlayContent {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full()
        }
    }
    cx.update(|cx| {
        let handle = cx
            .open_kit_window(
                WindowOptions {
                    window_background: WindowBackgroundAppearance::Transparent,
                    ..Default::default()
                },
                |_, cx| cx.new(|_| OverlayContent),
            )
            .unwrap();
        let window: AnyWindowHandle = handle.into();
        for appearance in [
            app_core::UiTheme::Oldschool,
            app_core::UiTheme::Dark,
            app_core::UiTheme::Classic,
        ] {
            theme::apply(appearance, &[], cx);
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    gpui_base::Root::update(window, cx, |root, _, _| {
                        assert_eq!(root.style().background, Some(gpui::rgba(0).into()));
                    });
                })
                .unwrap();
        }
    });
}

#[gpui::test]
fn classic_appearance_projects_one_dark_and_does_not_stick_to_dark(
    cx: &mut TestAppContext,
) {
    use crate::ui::ActiveTheme as _;
    cx.update(|cx| {
        theme::init(cx);
        theme::apply(app_core::UiTheme::Classic, &[], cx);
        let theme = cx.theme().clone();
        assert_eq!(theme.colors.background, rgb(0x282c33).into());
        assert_eq!(theme.colors.sidebar, rgb(0x2f343e).into());
        assert_eq!(theme.colors.popover, rgb(0x2f343e).into());
        assert_eq!(theme.colors.title_bar, rgb(0x3b414d).into());
        assert_eq!(theme.colors.status_bar, rgb(0x3b414d).into());
        assert_eq!(theme.colors.primary, rgb(0x74ade8).into());
        assert_eq!(theme.colors.caret, rgb(0x74ade8).into());
        assert_eq!(theme.colors.list_active_border, rgb(0x74ade8).into());
        assert_eq!(theme.colors.danger, rgb(0xd07277).into());
        assert_eq!(theme.window_radius, px(10.));
        assert_eq!(gpui_base::Theme::global(cx).tokens.typography.md.size, px(16.));
        assert_eq!(theme.radius, px(6.));
        assert_eq!(theme.radius_lg, px(8.));
        theme::apply(app_core::UiTheme::Dark, &[], cx);
        let theme = cx.theme().clone();
        assert_eq!(theme.colors.background, rgb(0x141414).into());
        assert_eq!(theme.colors.primary, rgb(0xdedede).into());
        assert_eq!(theme.colors.title_bar, rgb(0x1b1b1b).into());
        assert_eq!(gpui_base::Theme::global(cx).tokens.typography.md.size, px(16.));
        assert_ne!(theme.window_radius, px(10.));
        theme::apply(app_core::UiTheme::Oldschool, &[], cx);
        let theme = cx.theme().clone();
        assert_eq!(theme.colors.title_bar, rgb(0x282d35).into());
    });
}

#[gpui::test]
fn every_appearance_keeps_title_navigation_and_status(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    cx.update_window(window, |_, window, cx| {
        theme::init(cx);
        for appearance in app_core::UiTheme::BUILT_IN.iter().copied() {
            theme::apply(appearance, &[], cx);
            window.render_frame(cx);
            window.find("title-bar");
            #[cfg(target_os = "windows")]
            {
                window.find("window-controls");
                window.find("close");
            }
            assert_eq!(window.find("workspace-heading").label(), Some("Images"));
            for id in [
                "new-capture",
                "capture-region",
                "more-captures",
                "nav-images",
                "nav-upload-history",
                "tool-screen-text",
                "nav-upload",
                "nav-tools",
                "after-capture-copy",
                "nav-destination",
                "nav-settings",
                "search-commands",
                "status-bar",
                "status-message",
                "status-folder",
            ] {
                window.find(id);
            }
        }
    })
    .unwrap();
}

#[gpui::test]
fn theme_dialog_shows_colors_at_once_and_forgets_them_when_closed(cx: &mut TestAppContext) {
    use crate::ui::{ActiveTheme as _, WindowExt as _, test::TestWindowExt as _};
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    let background = |cx: &mut TestAppContext| cx.update(|cx| cx.theme().colors.background);
    let classic = background(cx);
    handle.update(cx, |this, window, cx| this.open_theme_dialog(false, window, cx)).unwrap();
    cx.run_until_parked();
    let write = |text: &'static str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click(("theme-color", 0usize), cx);
            window.press("secondary-a", cx);
            window.input(text, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    write("#ffffff", cx);
    assert_eq!(background(cx), rgb(0xffffff).into());
    // An unfinished color keeps the last one.
    write("#12", cx);
    assert_eq!(background(cx), rgb(0xffffff).into());
    // The picker changes the chosen color: a click in the middle and the arrow keys
    // down to black.
    write("#ffffff", cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click(("theme-swatch", 0usize), cx);
        window.click("color-shade", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let middle = background(cx);
    assert!(middle.l > 0.2 && middle.l < 0.8, "{middle:?}");
    cx.update_window(window, |_, window, cx| {
        for _ in 0..10 {
            window.press("shift-down", cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(background(cx), rgb(0).into());
    // Another color leaves this one alone.
    cx.update_window(window, |_, window, cx| {
        window.click(("theme-swatch", 6usize), cx);
        window.click("color-hue", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(background(cx), rgb(0).into());
    cx.update(|cx| assert_eq!(theme::selected(cx), app_core::UiTheme::Classic));
    cx.update_window(window, |_, window, cx| window.close_dialog(cx)).unwrap();
    for _ in 0..4 {
        cx.executor().advance_clock(std::time::Duration::from_millis(400));
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).unwrap();
        cx.run_until_parked();
    }
    assert_eq!(background(cx), classic);
}

#[gpui::test]
fn themes_are_exported_and_broken_files_change_nothing(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("shotlet-theme-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.settings_loading = false;
            this.output_directory = Some(dir.clone());
            theme::apply(app_core::UiTheme::AyuLight, &[], cx);
            this.export_theme(cx);
        })
        .unwrap();
    let file = dir.join("ayu-light.theme.json");
    cx.simulate_new_path_selection(|_| Some(file.clone()));
    cx.run_until_parked();
    let (name, colors) = app_core::CustomTheme::read_file(&file).unwrap();
    // The colors of the theme itself, not those adjusted for reading.
    assert_eq!((name.as_str(), colors.accent), ("Ayu Light", 0xffaa33));

    std::fs::write(&file, "{}").unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.settings_status.starts_with("Theme exported"), "{}", this.settings_status);
            this.import_theme(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.multiple);
        Some(vec![file.clone()])
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.settings_status.starts_with("Theme not imported"));
            assert!(!this.settings_saving && this.preferences.themes.is_empty());
            assert_eq!(theme::selected(cx), app_core::UiTheme::AyuLight);
        })
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

pub(crate) fn settings_folder() -> PathBuf {
    std::env::temp_dir().join(format!("shotlet-test-settings-{}", std::process::id()))
}

pub(crate) fn open_workspace(cx: &mut TestAppContext) -> WindowHandle<CaptureWorkspace> {
    cx.update(|cx| {
        cx.open_kit_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1060.), px(760.)),
                ))),
                ..app_window_options("Shotlet")
            },
            |window, cx| {
                let view = cx.new(|cx| CaptureWorkspace::isolated_ui(window, cx));
                view.update(cx, |view, _| {
                    view.history_database = None;
                    view.output_directory = None;
                });
                let focus = view.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                view
            },
        )
        .unwrap()
    })
}

/// Picks an entry of a dropdown the way a person does.
fn pick(id: impl Into<gpui::ElementId>, label: &str, window: &mut Window, cx: &mut App) {
    use crate::ui::test::TestWindowExt;
    window.click(id, cx);
    click_label(label, window, cx);
    window.render_frame(cx);
}

pub(crate) fn click_label(label: &str, window: &mut Window, cx: &mut App) {
    use crate::ui::test::TestWindowExt;
    let target = window.find_by_label(label).bounds().center();
    window.pointer_down(target, gpui::MouseButton::Left, cx);
    window.pointer_up(target, gpui::MouseButton::Left, cx);
}

/// Moves the settings page up until the wanted control can be clicked.
fn scroll_to_control(id: &'static str, window: &mut Window, cx: &mut App) {
    for _ in 0..12 {
        window.render_frame(cx);
        let inside = window.try_find(id).is_some_and(|found| {
            let bounds = found.bounds();
            bounds.top() > px(80.) && bounds.bottom() < window.viewport_size().height - px(40.)
        });
        if inside {
            return;
        }
        // Rows leave the layout when they are far away, so scroll at a fixed place instead.
        let at = point(window.viewport_size().width - px(60.), px(300.));
        window.dispatch_event(
            gpui::InputEvent::to_platform_input(gpui::ScrollEvent {
                position: at,
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-120.))),
                ..Default::default()
            }),
            cx,
        );
    }
    panic!("{id} did not come into view");
}

/// Opens one settings page before the window is touched.
fn show_settings(
    handle: WindowHandle<CaptureWorkspace>,
    section: workspace::SettingsSection,
    cx: &mut TestAppContext,
) {
    handle
        .update(cx, |this, _, cx| this.show_settings(section, cx))
        .unwrap();
}

#[gpui::test]
fn copy_file_path_requires_a_saved_capture_and_reports_worker_failure(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.last_capture = Some(CapturedImage {
                desktop_layout: None,
                width: 1,
                height: 1,
                pixels: Arc::new(image::RgbaImage::new(1, 1)),
                png_path: PathBuf::from("unsaved.png"),
                display_id: "fixture".into(),
                window_id: None,
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            });
            this.copy_last_file_path(cx);
            assert!(!this.copying);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("image-more", cx);
        assert_eq!(window.find_by_label("Copy file path").disabled(), Some(true));
        window.press("escape", cx);
    })
    .unwrap();
    let path = PathBuf::from("C:/Saved captures/Grüße image.png");
    handle
        .update(cx, |this, _, cx| {
            this.last_saved = Some(path.clone());
            this.saving = true;
            this.copy_last_file_path(cx);
            assert!(!this.copying);
            this.saving = false;
            this.preview_active = true;
            this.copy_last_file_path(cx);
            assert!(!this.copying);
            this.preview_active = false;
            // Poison the state before native clipboard creation; the user's clipboard is untouched.
            let clipboard = this.clipboard.clone();
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _guard = clipboard.lock().unwrap();
                    panic!("synthetic clipboard state failure");
                }))
                .is_err()
            );
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("image-more", cx);
        let bounds = window.find_by_label("Copy file path").bounds();
        use crate::ui::test::TestWindowExt;
        window.pointer_down(bounds.center(), gpui::MouseButton::Left, cx);
        window.pointer_up(bounds.center(), gpui::MouseButton::Left, cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.copying);
            this.copy_last_file_path(cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.copying);
            assert_eq!(this.last_saved.as_ref(), Some(&path));
            assert!(this.last_capture.is_some());
            assert_eq!(
                this.clipboard_status,
                "Could not copy file path: Clipboard state is unavailable"
            );
        })
        .unwrap();
}

#[gpui::test]
fn a_copied_image_is_released_only_without_an_open_window(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.last_capture = Some(CapturedImage {
                desktop_layout: None,
                width: 1,
                height: 1,
                pixels: Arc::new(image::RgbaImage::new(1, 1)),
                png_path: PathBuf::from("copied.png"),
                display_id: "fixture".into(),
                window_id: None,
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            });
            this.control = Some(handle.into());
            this.expire_last_capture(cx);
        })
        .unwrap();
    let kept_after = |seconds: u64, cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(std::time::Duration::from_secs(seconds));
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| this.last_capture.is_some())
            .unwrap()
    };
    // Looks every 120 s: open at 120, closed at 130, so 240 only starts the last wait.
    assert!(kept_after(130, cx));
    handle.update(cx, |this, _, _| this.control = None).unwrap();
    assert!(kept_after(120, cx));
    assert!(kept_after(100, cx));
    assert!(!kept_after(20, cx));
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn events_wait_while_windows_change_and_a_double_click_takes_no_screenshot(
    cx: &mut TestAppContext,
) {
    use app_core::DesktopEvent::{Reopen, TrayClick, TrayDoubleClick};
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.control = Some(handle.into());
            this.switching_graphics = true;
            this.desktop_event(TrayClick, cx);
            this.desktop_event(Reopen, cx);
            this.run_waiting_event(cx);
            assert!(matches!(this.waiting_event, Some(Reopen)));
            this.switching_graphics = false;
            this.run_waiting_event(cx);
            assert!(this.waiting_event.is_none());

            this.desktop_event(TrayClick, cx);
            assert!(this.tray_click.is_some() && !this.edit_selection);
            this.desktop_event(TrayDoubleClick, cx);
            assert!(this.tray_click.is_none());
        })
        .unwrap();
    let wait = app_core::double_click_time();
    cx.executor().advance_clock(wait * 2);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.capturing && !this.edit_selection, "the double-click took a screenshot");
            // A capture that is running goes on.
            this.begin_capturing(cx);
            this.desktop_event(TrayDoubleClick, cx);
            assert!(this.capturing);
        })
        .unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
// The native worker owns the missing-file check and is not installed here; this covers
// that any failed copy is reported and leaves the capture and history untouched.
fn copy_file_failure_is_reported_without_changing_clipboard_or_capture(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let missing =
        std::env::temp_dir().join(format!("missing-file-copy-{}.png", std::process::id()));
    assert!(!missing.exists());
    handle
        .update(cx, |this, _, cx| {
            this.copy_last_file(cx);
            assert!(!this.copying);
            this.last_saved = Some(missing.clone());
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("image-more", cx);
        let bounds = window.find_by_label("Copy file").bounds();
        use crate::ui::test::TestWindowExt;
        window.pointer_down(bounds.center(), gpui::MouseButton::Left, cx);
        window.pointer_up(bounds.center(), gpui::MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.copying);
            assert!(
                this.clipboard_status
                    .starts_with("Could not copy file: ")
            );
            assert_eq!(this.last_saved.as_ref(), Some(&missing));
            assert!(this.last_capture.is_none());
            this.show_page(ControlPage::History, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            // Leaves only the library entry's own command.
            this.last_saved = None;
            this.history_entries = vec![app_core::HistoryEntry {
                id: 42,
                path: missing,
                width: 1,
                height: 1,
                created_at: "2026-11-12".into(),
                mime_type: "image/png".into(),
                bytes: 2048,
                details: Default::default(),
            }];
            this.run_history_command(
                42,
                this.history_revision.wrapping_add(1),
                HistoryCommand::CopyFile,
                cx,
            );
            assert!(!this.copying);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("history-more-actions", cx);
        let bounds = window.find_by_label("Copy file").bounds();
        use crate::ui::test::TestWindowExt;
        window.pointer_down(bounds.center(), gpui::MouseButton::Left, cx);
        window.pointer_up(bounds.center(), gpui::MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.copying);
            assert!(
                this.history_action_status
                    .starts_with("Could not copy file: ")
            );
            assert_eq!(this.history_entries.len(), 1);
        })
        .unwrap();
}

#[gpui::test]
fn custom_export_dimensions_validate_snapshot_and_release_input(cx: &mut TestAppContext) {
    for (index, axis, too_large, dimensions) in [
        (3, "Width", "6", (2, 2)),
        (4, "Height", "4", (4, 2)),
        (5, "Exact", "6", (2, 1)),
    ] {
        let handle = open_workspace(cx);
        let root =
            std::env::temp_dir().join(format!("shotlet-{axis}-save-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let pixels = Arc::new(image::RgbaImage::from_pixel(
            5,
            3,
            image::Rgba([12, 34, 56, 78]),
        ));
        handle
            .update(cx, |this, _, _| {
                this.output_directory = Some(root.clone());
                this.last_capture = Some(CapturedImage {
                    desktop_layout: None,
                    width: 5,
                    height: 3,
                    pixels: pixels.clone(),
                    png_path: root.join("unsaved.png"),
                    display_id: "fixture".into(),
                    window_id: None,
                    elapsed_ms: 0,
                    source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                    display_geometry: None,
                });
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let labels = ["", "", "", "Set width", "Set height", "Exact size"];
            let other = labels[if index == 3 { 4 } else { 3 }];
            pick(("save-as-size", 0usize), other, window, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let labels = ["", "", "", "Set width", "Set height", "Exact size"];
            pick(("save-as-size", 0usize), labels[index], window, cx);
        })
        .unwrap();
        handle
            .update(cx, |this, window, cx| {
                let input = this.export_dimension_input.clone().unwrap();
                assert_eq!(
                    input.read(cx).value().as_str(),
                    if index == 4 { "480" } else { "640" }
                );
                if let Some(height) = this.export_height_input.clone() {
                    input.update(cx, |input, cx| input.set_value("2", window, cx));
                    for invalid in ["", "0", "4", "4294967295"] {
                        height.update(cx, |input, cx| input.set_value(invalid, window, cx));
                        this.save_capture_as(cx);
                        assert!(!this.saving);
                    }
                    height.update(cx, |input, cx| input.set_value("1", window, cx));
                }
                for invalid in ["", "0", too_large, "4294967295"] {
                    input.update(cx, |input, cx| input.set_value(invalid, window, cx));
                    this.save_capture_as(cx);
                    assert!(!this.saving);
                }
                input.update(cx, |input, cx| input.set_value("2", window, cx));
                this.save_capture_as(cx);
            })
            .unwrap();
        assert!(cx.did_prompt_for_new_path());
        handle
            .update(cx, |this, window, cx| {
                this.export_dimension_input
                    .as_ref()
                    .unwrap()
                    .update(cx, |input, cx| input.set_value("1", window, cx))
            })
            .unwrap();
        handle
            .update(cx, |this, window, cx| {
                if let Some(height) = &this.export_height_input {
                    height.update(cx, |input, cx| input.set_value("2", window, cx));
                }
            })
            .unwrap();
        cx.simulate_new_path_selection(|_| Some(root.join("custom.webp")));
        cx.run_until_parked();
        let output = image::open(root.join("custom.webp")).unwrap().into_rgba8();
        assert_eq!(output.dimensions(), dimensions);
        assert!(output.pixels().all(|pixel| pixel.0 == [12, 34, 56, 78]));
        handle
            .update(cx, |this, _, _| {
                assert!(!this.saving && this.last_saved.is_none());
                assert!(Arc::ptr_eq(
                    &this.last_capture.as_ref().unwrap().pixels,
                    &pixels
                ));
                assert!(this.save_status.contains(&if index == 5 {
                    "2 x 1 px".to_string()
                } else {
                    format!("{axis} 2 px")
                }));
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.press(&shortcut("3"), cx)
        })
        .unwrap();
        handle
            .update(cx, |this, _, _| {
                assert!(this.export_dimension_input.is_none() && this.export_height_input.is_none())
            })
            .unwrap();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_file(root.join("custom.webp")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}

#[gpui::test]
fn scaled_save_as_snapshots_size_and_keeps_finalized_source_and_history(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-scaled-save-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut pixels = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]));
    for y in 0..2 {
        for x in 0..2 {
            pixels.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
        }
    }
    let pixels = Arc::new(pixels);
    let database = root.join("history.sqlite");
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(root.clone());
            this.history_database = Some(database.clone());
            this.last_capture = Some(CapturedImage {
                desktop_layout: None,
                width: 4,
                height: 4,
                pixels: pixels.clone(),
                png_path: root.join("unsaved-source.png"),
                display_id: "fixture".into(),
                window_id: None,
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            });
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        pick(("save-as-size", 0usize), "50%", window, cx);
        window.click("save-capture-as", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_new_path());
    handle
        .update(cx, |this, _, _| {
            this.export_size = app_core::ExportSize::Quarter
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(root.join("small")));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.saving);
            assert!(Arc::ptr_eq(
                &this.last_capture.as_ref().unwrap().pixels,
                &pixels
            ));
            assert!(this.last_saved.is_none() && !database.exists());
            assert!(this.save_status.contains("Size 50%"));
            assert_eq!(this.clipboard_status, "No capture yet");
        })
        .unwrap();
    let output = image::open(root.join("small.png")).unwrap().into_rgba8();
    assert_eq!(output.dimensions(), (2, 2));
    assert_eq!(output.get_pixel(0, 0).0, [0, 0, 0, 255]);
    assert_eq!(output.get_pixel(1, 1).0, [200, 100, 50, 255]);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_file(root.join("small.png")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[gpui::test]
fn filename_template_validation_failure_and_input_lifetime_are_bounded(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let blocker =
        std::env::temp_dir().join(format!("shotlet-name-blocker-{}", std::process::id()));
    std::fs::write(&blocker, b"not a folder").unwrap();
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(blocker.clone())
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut(","), cx);
        window.render_frame(cx);
    })
    .unwrap();
    handle
        .update(cx, |this, window, cx| {
            let input = this.filename_template_input.clone().unwrap();
            input.update(cx, |input, cx| input.set_value("../bad", window, cx));
            this.save_filename_template(cx);
            assert!(!this.settings_saving && this.filename_template.is_empty());
            assert!(
                this.settings_status
                    .starts_with("File names unchanged:")
            );
            input.update(cx, |input, cx| input.set_value("Shot-{date}", window, cx));
            this.save_filename_template(cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.settings_saving && this.filename_template.is_empty());
            assert!(
                this.settings_status
                    .starts_with("File names unchanged:")
            );
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert!(this.filename_template_input.is_none())
        })
        .unwrap();
    std::fs::remove_file(blocker).unwrap();
}

#[gpui::test]
fn typed_name_patterns_show_an_example_take_placeholders_and_are_saved(cx: &mut TestAppContext) {
    use crate::ui::test::TestWindowExt;
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-name-fields-{}", app_core::cuid2(24)));
    std::fs::create_dir(&root).unwrap();
    let database = root.join("history.sqlite3");
    std::fs::write(root.join("name-counter.txt"), "7").unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.history_database = Some(database.clone());
            this.show_settings(workspace::SettingsSection::Files, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    handle
        .update(cx, |this, window, cx| {
            assert_eq!(this.capture_number, Some(7));
            let input = this.filename_template_input.clone().unwrap();
            input.update(cx, |input, cx| input.set_value("Shot ", window, cx));
            let input = this.folder_template_input.clone().unwrap();
            input.update(cx, |input, cx| input.set_value("{app}/{year}", window, cx));
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        scroll_to_control("save-filename-template", window, cx);
        pick(("capture-filename-template", 1_usize), "Counter – {counter}", window, cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            let typed = this.typed_naming(cx).unwrap();
            assert_eq!(typed.name, "Shot {counter}");
            this.save_filename_template(cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert_eq!(this.settings_status, "File names saved.");
            let stored = std::fs::read_to_string(settings_folder().join("settings.json")).unwrap();
            assert!(stored.contains("Shot {counter}"), "tests keep their own settings file");
            assert_eq!(this.filename_template, "Shot {counter}");
            assert_eq!(this.preferences.folder_template, "{app}/{year}");
            // The program of the picture is used for its folder even if it is not remembered.
            this.preferences.remember_window = false;
            this.capture_origin = CaptureOrigin::Named {
                title: "Secret".into(),
                app: "Notes.exe".into(),
            };
            let shot = CapturedImage {
                desktop_layout: None,
                width: 3,
                height: 2,
                pixels: Arc::new(image::RgbaImage::new(3, 2)),
                png_path: root.join("provisional.png"),
                display_id: "fixture".into(),
                window_id: None,
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            };
            this.output_captures(vec![shot], false, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            let saved = this.last_saved.clone().unwrap();
            assert_eq!(saved.file_name().unwrap(), "Shot 7.png");
            let folder = saved.parent().and_then(|year| year.parent()).unwrap();
            assert_eq!(folder.file_name().unwrap(), "Notes");
            assert_eq!(this.capture_number, Some(8), "the page shows the next number");
        })
        .unwrap();
    let details = app_core::capture_history_page(&database, None).unwrap().remove(0).details;
    assert_eq!((&*details.title, &*details.app), ("", ""));
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn automatic_saves_use_custom_names_and_track_the_published_last_path(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-name-output-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("history.sqlite");
    let pixels = Arc::new(image::RgbaImage::from_pixel(
        3,
        2,
        image::Rgba([12, 34, 56, 255]),
    ));
    let shot = CapturedImage {
        desktop_layout: None,
        width: 3,
        height: 2,
        pixels: pixels.clone(),
        png_path: root.join("original.png"),
        display_id: "fixture".into(),
        window_id: None,
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
    };
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.history_database = Some(database.clone());
            this.filename_template = "Shot-{date}_{time}".into();
            this.last_capture = Some(shot.clone());
            this.output_captures(vec![shot.clone(), shot.clone()], false, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let saved = cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.saving && state.last_capture.is_none());
        assert_eq!(state.clipboard_status, "No capture yet");
        assert_eq!(state.save_status, "Save: 2 image(s) saved");
        state.last_saved.clone().unwrap()
    });
    assert_eq!(saved.parent().unwrap(), root);
    assert!(
        saved
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Shot-")
    );
    assert!(!shot.png_path.exists());
    assert_eq!(image::open(&saved).unwrap().into_rgba8(), *pixels);
    let files: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .collect();
    assert_eq!(files.len(), 2);
    assert_ne!(files[0], files[1]);
    let history = app_core::capture_history_page(&database, None).unwrap();
    assert_eq!(history.len(), 2);
    assert!(history.iter().any(|entry| entry.path == saved));
    assert!(history.iter().all(|entry| files.contains(&entry.path)));
    for entry in std::fs::read_dir(&root).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}

#[gpui::test]
fn default_export_format_failure_retains_active_choice(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let blocker =
        std::env::temp_dir().join(format!("shotlet-format-blocker-{}", std::process::id()));
    std::fs::write(&blocker, b"not a folder").unwrap();
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(blocker.clone());
            this.jpeg_quality = 73;
        })
        .unwrap();
    show_settings(handle, workspace::SettingsSection::Files, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        scroll_to_control("jpeg-export-quality", window, cx);
        window.within("save-as-format").click("JPEG", cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.settings_saving);
            assert_eq!(this.export_format, app_core::ImageExportFormat::Png);
            assert_eq!(this.jpeg_quality, 73);
            assert!(
                this.settings_status
                    .starts_with("Default export format unchanged:")
            );
        })
        .unwrap();
    std::fs::remove_file(blocker).unwrap();
}

#[gpui::test]
fn jpeg_quality_input_validates_preserves_failed_saves_and_releases_on_exit(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let blocker =
        std::env::temp_dir().join(format!("shotlet-jpeg-blocker-{}", std::process::id()));
    std::fs::write(&blocker, b"not a folder").unwrap();
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(blocker.clone())
        })
        .unwrap();
    show_settings(handle, workspace::SettingsSection::Files, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let _ = window.find_by_label("JPEG quality (1–100)");
    })
    .unwrap();
    handle
        .update(cx, |this, window, cx| {
            let input = this.jpeg_quality_input.clone().unwrap();
            input.update(cx, |input, cx| input.set_value("101", window, cx));
            this.save_jpeg_quality(cx);
            assert!(!this.settings_saving);
            assert!(this.settings_status.starts_with("JPEG quality unchanged:"));
            input.update(cx, |input, cx| input.set_value("73", window, cx));
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        scroll_to_control("jpeg-export-quality", window, cx);
        window.click("jpeg-export-quality", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.jpeg_quality, 90);
            assert!(!this.settings_saving);
            assert!(this.settings_status.starts_with("JPEG quality unchanged:"));
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| assert!(this.jpeg_quality_input.is_none()))
        .unwrap();
    std::fs::remove_file(blocker).unwrap();
}

#[gpui::test]
fn save_as_image_formats_keep_current_pixels_and_png_library_unchanged(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root =
        std::env::temp_dir().join(format!("shotlet-save-formats-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let pixels = Arc::new(image::RgbaImage::from_pixel(
        3,
        2,
        image::Rgba([12, 34, 56, 255]),
    ));
    let source = root.join("unsaved-source.png");
    let database = root.join("history.sqlite");
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(root.clone());
            this.jpeg_quality = 31;
            this.export_format = app_core::ImageExportFormat::WebP;
            this.history_database = Some(database.clone());
            this.last_capture = Some(CapturedImage {
                desktop_layout: None,
                width: 3,
                height: 2,
                pixels: pixels.clone(),
                png_path: source.clone(),
                display_id: "fixture".into(),
                window_id: None,
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            });
        })
        .unwrap();
    for extension in ["jpg", "webp", "tiff", "jpg"] {
        handle
            .update(cx, |this, _, cx| this.save_capture_as(cx))
            .unwrap();
        assert!(cx.did_prompt_for_new_path());
        let path = root.join(format!("export.{extension}"));
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert!(!this.saving);
                assert!(Arc::ptr_eq(
                    &this.last_capture.as_ref().unwrap().pixels,
                    &pixels
                ));
                assert!(this.last_saved.is_none());
                assert!(!source.exists() && !database.exists());
                assert_eq!(this.clipboard_status, "No capture yet");
                if extension == "tiff" {
                    assert!(this.save_status.starts_with("Image not saved:"));
                }
            })
            .unwrap();
    }
    assert!(root.join("export.jpg").exists() && root.join("export.webp").exists());
    let mut expected = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut expected, 31)
        .encode_image(&*pixels)
        .unwrap();
    assert_eq!(std::fs::read(root.join("export.jpg")).unwrap(), expected);
    assert!(!root.join("export.tiff").exists() && !root.join("export.png").exists());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    handle
        .update(cx, |this, _, _| {
            assert!(this.save_status.contains("already exists"))
        })
        .unwrap();
    handle
        .update(cx, |this, _, cx| this.save_capture_as(cx))
        .unwrap();
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.saving && this.last_capture.is_some())
        })
        .unwrap();
    handle
        .update(cx, |this, _, cx| this.save_capture_as(cx))
        .unwrap();
    // A later settings change cannot affect the already opened export dialog.
    handle
        .update(cx, |this, _, _| {
            this.export_format = app_core::ImageExportFormat::Jpeg
        })
        .unwrap();
    let bare = root.join("default-export");
    cx.simulate_new_path_selection(|_| Some(bare));
    cx.run_until_parked();
    assert!(root.join("default-export.webp").exists());
    assert!(!root.join("default-export.jpg").exists() && !root.join("default-export.png").exists());
    assert_eq!(
        image::open(root.join("default-export.webp"))
            .unwrap()
            .into_rgba8(),
        *pixels
    );
    std::fs::remove_file(root.join("default-export.webp")).unwrap();
    for extension in ["jpg", "webp"] {
        std::fs::remove_file(root.join(format!("export.{extension}"))).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}

#[cfg(target_os = "macos")]
fn mac_geometry_fixture(
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    scale: f64,
) -> app_core::MacDisplayCoordinates {
    let logical = app_core::MacLogicalRect {
        x: f64::from(x),
        y: f64::from(y),
        width: f64::from(width) / scale,
        height: f64::from(height) / scale,
    };
    let proof = app_core::MacDisplayProof {
        id: u32::MAX,
        uuid: "00000000-0000-0000-0000-000000000001".into(),
        logical,
        pixel_width: width,
        pixel_height: height,
        rotation: 0.0,
    };
    app_core::MacDisplayCoordinates::from_filter(proof, logical, logical, scale).unwrap()
}

fn exact_display() -> DisplayInfo {
    DisplayInfo {
        mac_coordinates: {
            #[cfg(target_os = "macos")]
            {
                Some(mac_geometry_fixture(320, 200, -320, 0, 1.5))
            }
            #[cfg(not(target_os = "macos"))]
            {
                None
            }
        },
        id: if cfg!(target_os = "macos") {
            "4294967295"
        } else {
            "exact-fixture"
        }
        .into(),
        name: "Fixture display".into(),
        x: -320,
        y: 0,
        width: 320,
        height: 200,
        scale_factor: 1.5,
        rotation: 0.,
        is_primary: true,
    }
}

#[test]
fn exact_region_parser_rejects_unbounded_noninteger_and_outside_values() {
    let values = |items: [&str; 4]| items.map(String::from);
    let display = exact_display();
    assert_eq!(
        workspace::exact_region_request(&display, &values(["10", "20", "30", "40"]))
            .unwrap()
            .area(),
        app_core::PixelRegion {
            x: 10,
            y: 20,
            width: 30,
            height: 40
        }
    );
    for invalid in [
        "",
        "-1",
        "+1",
        "1.5",
        " 1",
        "١",
        "4294967296",
        "00000000000",
    ] {
        assert!(
            workspace::exact_region_request(&display, &values([invalid, "0", "1", "1"])).is_err()
        );
    }
    for items in [
        ["0", "0", "0", "1"],
        ["0", "0", "1", "0"],
        ["319", "0", "2", "1"],
        ["0", "199", "1", "2"],
        ["4294967295", "0", "1", "1"],
    ] {
        assert!(workspace::exact_region_request(&display, &values(items)).is_err());
    }
}

#[gpui::test]
fn exact_region_fields_are_named_validate_and_release_with_the_page(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(std::env::temp_dir());
            let mut capabilities = this.backend.capabilities();
            capabilities.capture_region = true;
            this.test_capture_capabilities = Some(capabilities);
            this.xcap_displays = vec![exact_display()];
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("3"), cx);
        window.render_frame(cx);
        let _ = window.find_by_label("Region width");
        window.click(
            if cfg!(target_os = "macos") {
                "exact-region-4294967295"
            } else {
                "exact-region-exact-fixture"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(this.exact_region_status.starts_with("The region must"));
            assert!(this.exact_region_inputs.is_some());
            assert!(!this.capturing && this.last_capture.is_none() && this.last_saved.is_none());
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.exact_region_inputs.is_none());
            assert!(this.exact_region_status.is_empty());
            this.capture_exact_region(exact_display(), cx);
            assert!(!this.capturing);
        })
        .unwrap();
}

#[gpui::test]
fn region_presets_load_without_capture_reject_stale_actions_and_preserve_failed_saves(
    cx: &mut TestAppContext,
) {
    use crate::ui::test::TestWindowExt as _;
    let handle = open_workspace(cx);
    let blocker =
        std::env::temp_dir().join(format!("shotlet-preset-blocker-{}", std::process::id()));
    std::fs::write(&blocker, b"not a folder").unwrap();
    let preset = app_core::RegionPreset::new(
        "Small",
        app_core::PixelRegion {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        },
    )
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(blocker.clone());
            let mut capabilities = this.backend.capabilities();
            capabilities.capture_region = true;
            this.test_capture_capabilities = Some(capabilities);
            this.xcap_displays = vec![exact_display()];
            this.region_presets = vec![preset.clone()];
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("3"), cx);
        window.render_frame(cx);
        let bounds = window.find_by_label("Use region preset Small").bounds();
        window.pointer_down(bounds.center(), gpui::MouseButton::Left, cx);
        window.pointer_up(bounds.center(), gpui::MouseButton::Left, cx);
    })
    .unwrap();
    handle
        .update(cx, |this, window, cx| {
            let values: Vec<_> = this
                .exact_region_inputs
                .as_ref()
                .unwrap()
                .iter()
                .map(|input| input.read(cx).value().to_string())
                .collect();
            assert_eq!(values, ["10", "20", "30", "40"]);
            assert_eq!(
                this.region_preset_name
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .value()
                    .as_ref(),
                "Small"
            );
            assert!(!this.capturing && this.last_capture.is_none());
            this.region_presets[0].x = 11;
            this.use_region_preset(&preset, window, cx);
            this.remove_region_preset(&preset, cx);
            assert_eq!(this.region_presets[0].x, 11);
            assert!(!this.settings_saving);
            this.save_region_preset(exact_display(), cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.settings_saving);
            assert_eq!(this.region_presets[0].x, 11);
            assert!(
                this.exact_region_status
                    .starts_with("Region presets unchanged:")
            );
            assert!(!this.capturing && this.last_saved.is_none());
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert!(this.region_preset_name.is_none() && this.exact_region_inputs.is_none())
        })
        .unwrap();
    std::fs::remove_file(blocker).unwrap();
}

#[gpui::test]
fn open_image_cancel_and_invalid_input_release_admission(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(std::env::temp_dir())
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press(&shortcut("o"), cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            this.open_image(cx);
            assert!(this.capturing);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("shift-v"), cx);
    })
    .unwrap();
    cx.update(|cx| {
        assert_eq!(
            handle.read(cx).unwrap().capture_status,
            "Choosing an image…"
        )
    });
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing);
        assert_eq!(state.capture_status, "Image selection canceled.");
        assert!(
            state.editor.is_none() && state.last_capture.is_none() && state.last_saved.is_none()
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("o"), cx)
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![PathBuf::from("missing-image.png")]));
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing);
        assert!(state.capture_status.starts_with("Could not load image:"));
        assert!(
            state.editor.is_none() && state.last_capture.is_none() && state.last_saved.is_none()
        );
    });
    handle
        .update(cx, |this, _, cx| this.open_image(cx))
        .unwrap();
    handle
        .update(cx, |this, _, _| this.quitting = true)
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![PathBuf::from("must-not-load.png")]));
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing && state.editor.is_none());
        assert_eq!(state.capture_status, "Choosing an image…");
    });
}

#[gpui::test]
fn open_image_preserves_source_and_opens_without_output(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-open-image-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("original.png");
    image::RgbImage::from_pixel(3, 2, image::Rgb([12, 34, 56]))
        .save_with_format(&path, image::ImageFormat::Jpeg)
        .unwrap();
    let original = std::fs::read(&path).unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.open_image(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing);
        assert!(state.editor.is_some(), "{}", state.capture_status);
        assert!(state.last_capture.is_none() && state.last_saved.is_none());
        let editor = state.editor.unwrap().read(cx).unwrap();
        assert_eq!(editor.source.pixels.dimensions(), (3, 2));
    });
    let editor = cx.update(|cx| handle.read(cx).unwrap().editor.unwrap());
    cx.update_window(editor.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("export-upload").is_some());
        assert_eq!(window.find("export-upload").disabled(), Some(true));
    })
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&root).unwrap();
}

#[gpui::test]
fn library_open_image_opens_webp_without_importing_or_writing_output(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root =
        std::env::temp_dir().join(format!("shotlet-library-open-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("original.webp");
    let pixels = image::RgbaImage::from_pixel(3, 2, image::Rgba([12, 34, 56, 78]));
    pixels.save(&path).unwrap();
    let original = std::fs::read(&path).unwrap();
    handle
        .update(cx, |this, _, _| this.output_directory = Some(root.clone()))
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx);
        window.render_frame(cx);
        pick("add-image", "Open image in editor…", window, cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(!options.multiple && options.files && !options.directories);
        Some(vec![path.clone()])
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert_eq!(this.page, ControlPage::History);
            assert!(!this.capturing && this.last_capture.is_none() && this.last_saved.is_none());
            assert!(this.history_entries.is_empty());
            let editor = this.editor.unwrap().read(cx).unwrap();
            assert_eq!(&*editor.source.pixels, &pixels);
        })
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
}

fn drop_paths(handle: WindowHandle<CaptureWorkspace>, paths: &[PathBuf], cx: &mut TestAppContext) {
    use gpui::InputEvent as _;
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let position = point(px(600.), px(350.));
        for event in [
            gpui::FileDropEvent::Entered {
                position,
                paths: gpui::ExternalPaths(paths.iter().cloned().collect()),
            },
            gpui::FileDropEvent::Pending { position },
            gpui::FileDropEvent::Submit { position },
            gpui::FileDropEvent::Ended,
        ] {
            window.dispatch_event(event.to_platform_input(), cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn file_drop_validates_admission_and_opens_one_image_without_output(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-drop-image-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("original.webp");
    image::RgbaImage::from_pixel(3, 2, image::Rgba([12, 34, 56, 78]))
        .save(&path)
        .unwrap();
    let original = std::fs::read(&path).unwrap();
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(root.clone());
            this.capturing = true;
            this.capture_status = "Existing capture".into();
        })
        .unwrap();
    drop_paths(handle, std::slice::from_ref(&path), cx);
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.capture_status, "Existing capture");
            assert!(this.editor.is_none());
            this.capturing = false;
        })
        .unwrap();
    drop_paths(handle, &[path.clone(), path.clone()], cx);
    handle
        .update(cx, |this, _, _| {
            assert!(this.capture_status.starts_with("Drop exactly one"));
            assert!(!this.capturing && this.editor.is_none());
        })
        .unwrap();
    drop_paths(handle, &[root.join("missing.png")], cx);
    handle
        .update(cx, |this, _, _| {
            assert!(this.capture_status.starts_with("Could not load image:"));
            assert!(!this.capturing && this.editor.is_none());
        })
        .unwrap();
    drop_paths(handle, std::slice::from_ref(&root), cx);
    handle
        .update(cx, |this, _, _| {
            assert!(this.capture_status.starts_with("Could not load image:"));
            assert!(!this.capturing && this.editor.is_none());
        })
        .unwrap();
    drop_paths(handle, std::slice::from_ref(&path), cx);
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(state.editor.is_some(), "{}", state.capture_status);
        assert!(!state.capturing && state.last_capture.is_none() && state.last_saved.is_none());
        let editor = state.editor.unwrap().read(cx).unwrap();
        assert_eq!(editor.source.pixels.dimensions(), (3, 2));
        assert_eq!(editor.source.pixels.get_pixel(0, 0).0, [12, 34, 56, 78]);
    });
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&root).unwrap();
}

#[gpui::test]
fn output_profile_failure_preserves_active_choice_and_rejects_multi_image_output(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let blocker = std::env::temp_dir().join(format!(
        "shotlet-profile-blocker-{}",
        std::process::id()
    ));
    std::fs::write(&blocker, b"not a directory").unwrap();
    cx.update(|cx| {
        handle
            .update(cx, |this, _, _| {
                this.output_directory = Some(blocker.clone());
            })
            .unwrap()
    });
    show_settings(handle, workspace::SettingsSection::Capture, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window
            .within("capture-output-profile")
            .click(CaptureOutputProfile::LABELS[0], cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = handle.read(cx).unwrap();
        assert!(!view.settings_saving);
        assert_eq!(view.output_profile, CaptureOutputProfile::SaveAndCopy);
        assert!(
            view.settings_status
                .starts_with("Capture output unchanged:")
        );
    });
    cx.update(|cx| {
        handle
            .update(cx, |this, _, cx| {
                this.output_profile = CaptureOutputProfile::CopyOnly;
                this.start_capture(
                    vec![
                        CaptureJob::Display("first".into()),
                        CaptureJob::Display("second".into()),
                    ],
                    cx,
                );
                assert!(!this.capturing);
                assert!(this.capture_status.starts_with("Choose one display"));
                assert!(this.last_capture.is_none());
                assert!(!this.copying && !this.saving);
            })
            .unwrap()
    });
    std::fs::remove_file(blocker).unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn repeat_without_a_region_shows_capture_guidance_without_output(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |state, _, cx| {
            state.output_directory = Some(std::env::temp_dir());
            state.show_page(ControlPage::Settings, cx);
            state.repeat_last_region(cx);
            assert_eq!(state.page, ControlPage::History);
            assert!(state.capture_status.starts_with("Select a region"));
            assert!(state.last_region.is_none() && state.last_capture.is_none());
            assert!(!state.capturing && !state.copying && !state.saving);
        })
        .unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn active_window_countdown_can_cancel_without_starting_capture(cx: &mut TestAppContext) {
    for target in [DelayedCapture::ActiveWindow, DelayedCapture::ActiveDisplay] {
        let handle = open_workspace(cx);
        cx.update(|cx| {
            handle
                .update(cx, |this, _, cx| {
                    this.output_directory = Some(std::env::temp_dir());
                    this.capture_delay_seconds = 10;
                    this.start_delayed_capture(target, cx);
                    assert!(this.capture_delay.is_some());
                    assert!(this.capture_status.contains("in 10 s"));
                    assert!(this.capture_status.contains("Focus the target window"));
                    this.cancel_capture_delay(cx);
                })
                .unwrap()
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(11));
        cx.run_until_parked();
        cx.update(|cx| {
            let view = handle.read(cx).unwrap();
            assert!(view.capture_delay.is_none());
            assert!(!view.capturing && !view.copying && !view.saving);
            assert!(view.last_capture.is_none() && view.editor.is_none());
            assert_eq!(view.capture_status, "Delayed capture canceled");
        });
    }
}

#[gpui::test]
fn capture_delay_validates_applies_snapshots_and_releases_input(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    // High enough for the whole page: a click does not reach what is scrolled away.
    cx.simulate_window_resize(handle.into(), size(px(1060.), px(1600.)));
    let blocker =
        std::env::temp_dir().join(format!("shotlet-delay-blocker-{}", std::process::id()));
    std::fs::write(&blocker, b"not a folder").unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.show_settings(workspace::SettingsSection::Capture, cx);
            this.output_directory = Some(blocker.clone())
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    handle
        .update(cx, |this, window, cx| {
            assert_eq!(this.capture_delay_seconds, 3);
            let input = this.capture_delay_input.clone().unwrap();
            for value in ["", "0", "61", "99"] {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
                this.apply_capture_delay(cx);
                assert_eq!(this.capture_delay_seconds, 3);
                assert!(this.capture_delay.is_none());
            }
            input.update(cx, |input, cx| input.set_value("5", window, cx));
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("capture-delay-seconds", cx);
        window.press("enter", cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert!(this.settings_saving);
            assert_eq!(this.capture_delay_seconds, 3);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.settings_saving);
            assert_eq!(this.capture_delay_seconds, 3);
            assert!(this.settings_status.starts_with("Capture delay unchanged:"));
            this.capture_delay_seconds = 5;
            this.output_directory = Some(std::env::temp_dir());
        })
        .unwrap();
    handle
        .update(cx, |this, window, cx| {
            this.start_delayed_region(cx);
            assert!(this.capture_status.contains("in 5 s"));
            this.capture_delay_input
                .as_ref()
                .unwrap()
                .update(cx, |input, cx| input.set_value("1", window, cx));
            this.apply_capture_delay(cx);
            assert_eq!(this.capture_delay_seconds, 5);
            // Changing a later preference cannot alter the duration captured by the running job.
            this.capture_delay_seconds = 1;
        })
        .unwrap();
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.capture_delay.is_some());
            assert!(this.capture_status.contains("in 4 seconds"));
            this.cancel_capture_delay(cx);
        })
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(60));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.capture_delay.is_none());
            assert!(!this.capturing && this.last_capture.is_none());
            assert_eq!(this.capture_status, "Delayed capture canceled");
            this.show_page(ControlPage::Sources, cx);
            assert!(this.capture_delay_input.is_none());
        })
        .unwrap();
    std::fs::remove_file(blocker).unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn shortcut_fields_record_pressed_keys(cx: &mut TestAppContext) {
    use crate::ui::test::TestWindowExt;
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    show_settings(handle, workspace::SettingsSection::Shortcuts, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for (index, expected) in app_core::CaptureHotkeys::default().0.iter().enumerate() {
            let expected = if expected.is_empty() { "Off" } else { expected };
            let field = window.find(("capture-hotkey", index));
            assert!(field.label().unwrap().ends_with(expected));
            // Isolated UI tests own no native hotkey manager or settings destination.
            assert_eq!(field.disabled(), Some(true));
        }
    })
    .unwrap();
    // Focus changes are only reported in the active window.
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let record = |task: usize, cx: &mut TestAppContext| {
        handle
            .update(cx, |this, window, cx| this.record_shortcut(task, window, cx))
            .unwrap();
        cx.run_until_parked();
    };
    let press = |keys: &str, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert_eq!(this.page, ControlPage::Settings, "{keys} must not navigate");
                this.shortcut_test_state()
            })
            .unwrap()
    };
    // A key of this window is recorded instead of switching pages.
    record(3, cx);
    assert_eq!(press(&shortcut("1"), cx), (None, Some((3, None))));

    // Refused keys explain themselves and leave the field waiting.
    record(1, cx);
    let (recording, note) = press("ctrl-shift-s", cx);
    assert_eq!(recording, Some(1));
    assert!(note.unwrap().1.unwrap().contains("Primary display"));
    let (recording, note) = press("q", cx);
    assert_eq!(recording, Some(1));
    assert!(note.unwrap().1.unwrap().contains("need Ctrl"));
    assert_eq!(press("escape", cx), (None, None));

    // An active global shortcut arrives as a command and must not start a capture.
    record(3, cx);
    handle
        .update(cx, |this, _, cx| {
            assert!(this.record_active_shortcut(app_core::CaptureCommand::Region, cx));
            assert!(this.shortcut_test_state().1.unwrap().1.unwrap().contains("Region"));
            assert!(!this.capturing);
        })
        .unwrap();
    assert_eq!(press("backspace", cx), (None, None));

    // Windows sends Print Screen only as a release.
    record(4, cx);
    cx.update_window(window, |_, window, cx| window.key_up("printscreen", cx))
        .unwrap();
    handle
        .update(cx, |this, window, cx| {
            assert_eq!(this.shortcut_test_state(), (None, Some((4, None))));
            assert!(!this.record_active_shortcut(app_core::CaptureCommand::Region, cx));
            // Leaving the field ends recording.
            this.record_shortcut(2, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    handle
        .update(cx, |this, window, cx| window.focus(&this.focus_handle.clone(), cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.press(&shortcut("1"), cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.shortcut_test_state(), (None, None));
            assert_eq!(this.page, ControlPage::History);
        })
        .unwrap();
}

#[gpui::test]
fn kit_root_preserves_native_window_content_and_navigation(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("workspace-heading").label(),
            Some("Images")
        );
        assert_eq!(window.find("new-capture").disabled(), Some(true));
        window.click("new-capture", cx);
        assert_eq!(
            window.find("workspace-heading").label(),
            Some("Images")
        );
        window.press(&shortcut(","), cx);
        assert_eq!(window.find("workspace-heading").label(), Some("Settings"));
        window.press(&shortcut("3"), cx);
        assert_eq!(
            window.find("workspace-heading").label(),
            Some("Exact region")
        );
    })
    .unwrap();
    cx.update(|cx| {
        assert!(WindowHandle::<CaptureWorkspace>::from_handle(window, cx).is_some());
        assert!(WindowHandle::<RedactionEditor>::from_handle(window, cx).is_none());
        assert_eq!(handle.read(cx).unwrap().page, ControlPage::Sources);
    });
    cx.update(|cx| {
        let content = window
            .downcast::<gpui_base::Root>()
            .unwrap()
            .read(cx)
            .unwrap()
            .view()
            .clone()
            .downcast::<CaptureWorkspace>()
            .unwrap();
        content.update(cx, |_, cx| {
            assert!(WindowHandle::<CaptureWorkspace>::from_handle(window, cx).is_some());
        });
    });
}

#[gpui::test]
fn kit_search_keeps_bounds_and_releases_state_on_page_change(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    cx.update_window(window, |_, window, cx| window.press(&shortcut("1"), cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("library-search", cx);
        window.input("Grüße 😀", cx);
        assert_eq!(window.find("library-search").value(), Some("Grüße 😀"));
        window.input(&"x".repeat(513), cx);
        assert!(window.find("library-search").value().unwrap().len() <= 512);
        window.press("escape", cx);
        assert_eq!(window.find("library-search").value(), Some(""));
        window.press(&shortcut("3"), cx);
        assert_eq!(
            window.find("workspace-heading").label(),
            Some("Exact region")
        );
    })
    .unwrap();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(state.history_search_input.is_none());
        assert!(state.history_search_subscription.is_none());
        assert!(state.history_query.is_empty());
    });
}

#[gpui::test]
fn stale_library_menu_cannot_mutate_a_new_page(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    cx.update_window(window, |_, window, cx| window.press(&shortcut("1"), cx))
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |state, _, _| {
            state.history_status.clear();
            state.history_action_status.clear();
            state.history_entries = vec![app_core::HistoryEntry {
                id: 42,
                path: PathBuf::from("Synthetic.png"),
                width: 2,
                height: 3,
                created_at: "2026-11-11".into(),
                mime_type: "image/png".into(),
                bytes: 2048,
                details: Default::default(),
            }];
        })
        .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("history-more-actions", cx);
        assert!(window.find_by_label("Remove from library").visible());
    })
    .unwrap();
    handle
        .update(cx, |state, _, _| {
            state.history_revision = state.history_revision.wrapping_add(1)
        })
        .unwrap();
    cx.update_window(window, |_, window, cx| {
        let item = window.find_by_label("Remove from library");
        let bounds = item.bounds();
        // Popup items expose semantic labels rather than caller-assigned IDs.
        use crate::ui::test::TestWindowExt;
        window.pointer_down(bounds.center(), gpui::MouseButton::Left, cx);
        window.pointer_up(bounds.center(), gpui::MouseButton::Left, cx);
    })
    .unwrap();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert_eq!(state.history_entries.len(), 1);
        assert!(state.history_action_status.is_empty());
        assert!(!state.history_mutating);
    });
}

#[gpui::test]
fn library_decodes_visible_page_thumbnails_and_releases_them(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-gallery-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("history.sqlite3");
    let mut paths = Vec::new();
    for index in 0..21 {
        let path = root.join(format!("shot-{index:02}.png"));
        image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 20, 110, 255]))
            .save(&path)
            .unwrap();
        app_core::record_saved_capture(&database, &path).unwrap();
        paths.push(path);
    }
    std::fs::remove_file(paths.last().unwrap()).unwrap();
    handle
        .update(cx, |this, _, _| {
            this.history_database = Some(database);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    cx.run_until_parked();
    let newest = handle
        .update(cx, |this, _, cx| {
            assert!(!this.history_loading);
            assert!(this.history_thumb_loading.is_none());
            assert_eq!(this.history_entries.len(), 20);
            assert!(this.history_has_more);
            assert_eq!(this.history_thumbs.len(), 19);
            assert_eq!(this.history_thumb_failed.len(), 1);
            let missing = this.history_entries[0].id;
            assert!(this.history_thumb_failed.contains(&missing));
            assert!(!this.history_thumbs.contains_key(&missing));
            let cached = this.history_entries[1].id;
            let render = this.history_thumbs.get(&cached).cloned().unwrap();
            let bytes = render.as_bytes(0).unwrap();
            assert_eq!(bytes.len(), 2 * 3 * 4);
            assert_eq!(&bytes[..4], &[110, 20, 7, 255]);
            this.preview_history_image(cached, this.history_revision, cx);
            assert!(!this.capturing);
            assert!(
                this.history_preview
                    .as_ref()
                    .is_some_and(|(id, _)| *id == cached)
            );
            this.preview_history_image(cached, this.history_revision, cx);
            assert!(this.history_preview.is_none());
            assert!(this.history_thumbs.contains_key(&cached));
            // Reading on keeps what is there.
            this.load_more_history(cx);
            this.load_more_history(cx);
            cached
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert_eq!(this.history_entries.len(), 21);
            assert!(!this.history_has_more && this.history_append.is_none());
            assert!(this.history_thumbs.len() <= 20);
            assert!(this.history_thumbs.contains_key(&newest));
            // Scrolled to the end: the first pictures leave, the last one comes.
            this.library_grid.scroll_to_end();
            cx.notify();
        })
        .unwrap();
    for _ in 0..3 {
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        cx.run_until_parked();
    }
    handle
        .update(cx, |this, _, cx| {
            let older = this.history_entries[20].id;
            assert!(this.history_thumbs.contains_key(&older));
            assert!(!this.history_thumbs.contains_key(&newest));
            assert!(this.history_thumbs.len() <= 20);
            this.show_page(ControlPage::Sources, cx);
            assert!(this.history_thumbs.is_empty());
            assert!(this.history_thumb_failed.is_empty());
            assert!(this.history_thumb_loading.is_none());
        })
        .unwrap();
    let extra = root.join("preview-miss.png");
    image::RgbaImage::from_pixel(3, 2, image::Rgba([11, 22, 33, 255]))
        .save(&extra)
        .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.history_visible = true;
            this.history_entries = vec![app_core::HistoryEntry {
                id: 99,
                path: extra.clone(),
                width: 3,
                height: 2,
                created_at: "2026-11-14".into(),
                mime_type: "image/png".into(),
                bytes: 2048,
                details: Default::default(),
            }];
            this.preview_history_image(99, this.history_revision, cx);
            assert!(this.capturing);
            assert!(this.history_preview_cancel.is_some());
            this.preview_history_image(99, this.history_revision, cx);
            assert!(this.capturing);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.capturing);
            let (id, render) = this.history_preview.as_ref().unwrap();
            assert_eq!(*id, 99);
            let bytes = render.as_bytes(0).unwrap();
            assert_eq!(bytes.len(), 3 * 2 * 4);
            assert_eq!(&bytes[..4], &[33, 22, 11, 255]);
            assert!(this.history_thumbs.contains_key(&99));
            this.hide_history(cx);
            assert!(this.history_thumbs.is_empty());
            assert!(this.history_preview.is_none());
        })
        .unwrap();
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn library_thumbnail_admission_survives_refresh_hide_and_reopen(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-thumbnail-admission-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let database = root.join("history.sqlite3");
    for name in ["first.png", "second.png"] {
        let path = root.join(name);
        image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 20, 110, 255]))
            .save(&path)
            .unwrap();
        app_core::record_saved_capture(&database, &path).unwrap();
    }
    let entries = app_core::capture_history_page(&database, None).unwrap();
    let first = entries
        .iter()
        .find(|entry| entry.path.ends_with("first.png"))
        .unwrap()
        .clone();
    let second = entries
        .iter()
        .find(|entry| entry.path.ends_with("second.png"))
        .unwrap()
        .clone();
    // No scheduler ticks: the real thumbnail request remains queued throughout these changes.
    let cancel = handle
        .update(cx, |this, _, cx| {
            this.history_database = Some(database);
            this.history_visible = true;
            this.history_entries = vec![first.clone()];
            this.request_history_thumbs(cx);
            let cancel = this.history_thumb_cancel.clone().unwrap();
            for _ in 0..3 {
                this.clear_history_thumbs(cx);
                this.request_history_thumbs(cx);
                assert_eq!(this.history_thumb_loading, Some(first.id));
                assert!(Arc::ptr_eq(
                    this.history_thumb_cancel.as_ref().unwrap(),
                    &cancel
                ));
            }
            this.set_history_query("first".into(), cx);
            this.set_history_query("second".into(), cx);
            this.hide_history(cx);
            this.history_visible = true;
            this.set_history_query("second".into(), cx);
            this.request_history_thumbs(cx);
            assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
            assert_eq!(this.history_thumb_loading, Some(first.id));
            assert!(Arc::ptr_eq(
                this.history_thumb_cancel.as_ref().unwrap(),
                &cancel
            ));
            cancel
        })
        .unwrap();
    let mut saw_next = false;
    for _ in 0..1000 {
        if !cx.dispatcher.tick(false) {
            break;
        }
        handle
            .update(cx, |this, _, _| {
                assert!(!this.history_thumbs.contains_key(&first.id));
                if this.history_thumb_loading == Some(second.id) {
                    saw_next = true;
                    assert!(!Arc::ptr_eq(
                        this.history_thumb_cancel.as_ref().unwrap(),
                        &cancel
                    ));
                }
            })
            .unwrap();
    }
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(
                saw_next,
                "The canceled completion did not admit the latest thumbnail"
            );
            assert!(this.history_thumb_loading.is_none());
            assert!(this.history_thumb_cancel.is_none());
            assert_eq!(
                this.history_thumbs.keys().copied().collect::<Vec<_>>(),
                vec![second.id]
            );
            assert!(this.history_thumb_failed.is_empty());
            assert_eq!(this.history_entries.len(), 1);
            assert_eq!(this.history_entries[0].id, second.id);
            this.hide_history(cx);
        })
        .unwrap();
    cx.run_until_parked();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn library_thumbnail_quit_cancels_and_waits_for_the_queued_worker(cx: &mut TestAppContext) {
    for resident in [false, true] {
        let handle = open_workspace(cx);
        let path = std::env::temp_dir().join(format!(
            "shotlet-thumbnail-quit-{}-{}-{resident}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 20, 110, 255]))
            .save(&path)
            .unwrap();
        let cancel = handle
            .update(cx, |this, _, cx| {
                this.history_visible = true;
                this.history_entries = vec![app_core::HistoryEntry {
                    id: 42,
                    path: path.clone(),
                    width: 2,
                    height: 3,
                    created_at: "fixture".into(),
                    mime_type: "image/png".into(),
                    bytes: 2048,
                    details: Default::default(),
                }];
                this.request_history_thumbs(cx);
                this.history_thumb_cancel.clone().unwrap()
            })
            .unwrap();
        if resident {
            cx.update_window(handle.into(), |view, _, cx| {
                let view = view.downcast::<gpui_base::Root>().unwrap();
                let controller = view
                    .read(cx)
                    .view()
                    .clone()
                    .downcast::<CaptureWorkspace>()
                    .unwrap();
                cx.set_global(ResidentController(controller));
            })
            .unwrap();
        }
        cx.update(close_application);
        handle
            .update(cx, |this, _, _| {
                assert!(this.quitting);
                assert!(
                    this.capture_status
                        .starts_with("Quitting: waiting for active work")
                );
                assert_eq!(this.history_thumb_loading, Some(42));
                assert!(Arc::ptr_eq(
                    this.history_thumb_cancel.as_ref().unwrap(),
                    &cancel
                ));
                assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, window, _| {
                assert!(this.history_thumb_loading.is_none());
                assert!(this.history_thumb_cancel.is_none());
                assert!(this.history_thumbs.is_empty());
                assert!(this.history_thumb_failed.is_empty());
                window.remove_window();
            })
            .unwrap();
        if resident {
            cx.update(|cx| {
                cx.remove_global::<ResidentController>();
            });
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[gpui::test]
fn upload_setup_validates_without_network_and_discards_closed_form_results(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("setup-upload-destination", cx);
        window.render_frame(cx);
        assert_eq!(window.find("upload-setup-url").value(), Some(""));
    })
    .unwrap();
    handle
        .update(cx, |this, window, cx| {
            assert!(!this.upload_form_allow_http);
            let inputs = this.upload_form_inputs.clone().unwrap();
            inputs[0].update(cx, |input, cx| {
                input.set_value("http://127.0.0.1:12345/upload", window, cx)
            });
            this.use_upload_form(cx);
            assert!(this.upload_config_loading);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            this.use_upload_form(cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.starts_with("Destination unchanged:"));
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            this.upload_form_allow_http = true;
            this.upload_form_method = app_core::UploadMethod::Put;
            this.upload_form_json = true;
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "setup-upload-destination",
            gpui::ScrollDelta::Pixels(point(px(0.), px(-250.))),
            cx,
        );
        window.render_frame(cx);
        window.click("use-upload-setup", cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "http://127.0.0.1:12345");
            assert_eq!(destination.request_method(), "PUT");
            assert!(!this.upload_form_open && this.upload_form_inputs.is_none());
            assert!(this.upload_cancel.is_none() && this.upload_generation == 0);
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_form_open = true;
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    handle
        .update(cx, |this, window, cx| {
            this.upload_form_inputs.as_ref().unwrap()[0].update(cx, |input, cx| {
                input.set_value("https://new.invalid/upload", window, cx)
            });
            this.use_upload_form(cx);
            this.show_page(ControlPage::Sources, cx);
            assert!(this.upload_form_inputs.is_none() && !this.upload_form_open);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.upload_config_loading);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "http://127.0.0.1:12345"
            );
            assert!(this.upload_cancel.is_none() && this.upload_generation == 0);
        })
        .unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn upload_credential_form_validates_without_writing_secrets(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "http://127.0.0.1:1/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    true,
                )
                .unwrap(),
            );
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("save-upload-credential", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("upload-credential-reference").value(),
            Some("main")
        );
        assert!(window.try_find("upload-setup-url").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, window, cx| {
            assert_eq!(
                this.upload_credential_auth,
                app_core::UploadAuthentication::Bearer
            );
            let inputs = this.upload_credential_inputs.clone().unwrap();
            inputs[2].update(cx, |input, cx| {
                input.set_value("synthetic-token_123.abc==", window, cx)
            });
            this.save_upload_credential(cx);
            assert!(this.upload_config_loading);
            assert!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference()
                    .is_none()
            );
            this.save_upload_credential(cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.starts_with("Credential unchanged:"));
            assert!(!this.upload_status.contains("synthetic-token"));
            assert!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference()
                    .is_none()
            );
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_credential_open = true;
            this.upload_credential_inputs = None;
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    handle
        .update(cx, |this, window, cx| {
            this.upload_credential_inputs.as_ref().unwrap()[2]
                .update(cx, |input, cx| input.set_value("", window, cx));
            this.save_upload_credential(cx);
            this.show_page(ControlPage::Sources, cx);
            assert!(this.upload_credential_inputs.is_none() && !this.upload_credential_open);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.upload_config_loading);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            assert!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference()
                    .is_none()
            );
            assert!(this.upload_cancel.is_none() && this.upload_generation == 0);
        })
        .unwrap();
}

#[gpui::test]
fn named_upload_destinations_switch_in_session_without_writing_catalog(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("save-named-upload-destination").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("save-named-upload-destination", cx);
        window.render_frame(cx);
        assert_eq!(window.find("upload-named-name").value(), Some(""));
        assert!(window.try_find("upload-setup-url").is_none());
        window.click("use-named-upload-save", cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            this.save_named_upload_destination(cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(
                this.upload_status
                    .starts_with("Named destinations unchanged:")
            );
            assert!(this.upload_named.is_empty());
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            this.upload_named = vec![
                app_core::NamedUploadDestination::new(
                    "Host".into(),
                    app_core::UploadDestination::manual(
                        "https://named.invalid/upload".into(),
                        app_core::UploadMethod::Post,
                        "file".into(),
                        None,
                        false,
                    )
                    .unwrap(),
                )
                .unwrap(),
            ];
            this.use_named_upload_destination("Missing", cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/kept")
            );
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.use_named_upload_destination("Host", cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            this.upload_cancel = None;
            this.use_named_upload_destination("Host", cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://named.invalid"
            );
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.show_page(ControlPage::Sources, cx);
            assert!(!this.upload_named_open && this.upload_named_input.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn upload_task_defaults_apply_on_capture_without_uploading_or_persisting(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.show_settings(workspace::SettingsSection::Shortcuts, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("upload-task-default", 0usize)).is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.upload_named = vec![
                app_core::NamedUploadDestination::new(
                    "Host".into(),
                    app_core::UploadDestination::manual(
                        "https://named.invalid/upload".into(),
                        app_core::UploadMethod::Post,
                        "file".into(),
                        None,
                        false,
                    )
                    .unwrap(),
                )
                .unwrap(),
            ];
            this.show_settings(workspace::SettingsSection::Shortcuts, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("upload-task-default", 0usize)).is_some());
        assert!(window.try_find("use-named-upload-save").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_task_defaults[0] = "Host".into();
            this.upload_named_open = true;
            this.capture_primary(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://named.invalid"
            );
            assert!(this.upload_url.is_none());
            assert!(this.upload_cancel.is_none() && this.upload_generation == 0);
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            assert!(!this.capturing);
            assert!(this.upload_named_open);
            this.upload_url = Some("https://named.invalid/share/kept".into());
            this.upload_task_defaults[0].clear();
            this.capture_primary(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://named.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://named.invalid/share/kept")
            );
            this.upload_task_defaults[0] = "Missing".into();
            this.capture_primary(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://named.invalid"
            );
            this.upload_task_defaults[0] = "Host".into();
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            // A running upload has its own destination; only its links and status stay.
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.upload_url = Some("https://old.invalid/share/running".into());
            this.capture_primary(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://named.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/running")
            );
            this.upload_cancel = None;
            this.settings_saving = true;
            this.choose_upload_task_default(0, 0, cx);
            assert!(this.settings_saving);
            this.settings_saving = false;
            this.show_page(ControlPage::Sources, cx);
            this.capture_primary(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://named.invalid"
            );
            assert!(this.upload_url.is_none());
            assert!(this.upload_cancel.is_none() && this.upload_generation == 0);
        })
        .unwrap();
}

#[gpui::test]
fn output_task_profiles_apply_on_capture_without_persisting_the_session_profile(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let blocker = std::env::temp_dir().join(format!(
        "shotlet-output-task-blocker-{}",
        std::process::id()
    ));
    std::fs::write(&blocker, b"not a directory").unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(blocker.clone());
            this.show_settings(workspace::SettingsSection::Shortcuts, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let _ = window.find("capture-output-task-profiles");
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.settings_saving = false;
            this.output_profile = CaptureOutputProfile::SaveAndCopy;
            this.output_task_profiles[0] = Some(CaptureOutputProfile::CopyOnly);
            this.start_capture_task(
                0,
                vec![
                    CaptureJob::Display("first".into()),
                    CaptureJob::Display("second".into()),
                ],
                cx,
            );
            assert!(!this.capturing, "{}", this.capture_status);
            assert!(
                this.capture_status.starts_with("Choose one display"),
                "{}",
                this.capture_status
            );
            assert_eq!(this.output_profile, CaptureOutputProfile::SaveAndCopy);
            assert_eq!(
                this.output_task_profiles[0],
                Some(CaptureOutputProfile::CopyOnly)
            );
            this.output_profile = CaptureOutputProfile::CopyOnly;
            this.output_task_profiles[0] = Some(CaptureOutputProfile::SaveAndCopy);
            this.capture_status.clear();
            this.start_capture(
                vec![
                    CaptureJob::Display("first".into()),
                    CaptureJob::Display("second".into()),
                ],
                cx,
            );
            assert!(!this.capturing, "{}", this.capture_status);
            assert!(
                this.capture_status.starts_with("Choose one display"),
                "{}",
                this.capture_status
            );
            assert_eq!(this.output_profile, CaptureOutputProfile::CopyOnly);
            this.output_task_profiles[0] = None;
            this.capture_status.clear();
            this.start_capture_task(
                0,
                vec![
                    CaptureJob::Display("first".into()),
                    CaptureJob::Display("second".into()),
                ],
                cx,
            );
            assert!(!this.capturing, "{}", this.capture_status);
            assert!(
                this.capture_status.starts_with("Choose one display"),
                "{}",
                this.capture_status
            );
            this.settings_saving = true;
            this.choose_output_task_profile(0, 1, cx);
            assert!(this.settings_saving);
            assert!(this.output_task_profiles[0].is_none());
            this.settings_saving = false;
            this.show_page(ControlPage::Sources, cx);
            this.choose_output_task_profile(0, 1, cx);
            assert!(this.output_task_profiles[0].is_none());
            assert_eq!(this.output_profile, CaptureOutputProfile::CopyOnly);
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
        })
        .unwrap();
    std::fs::remove_file(blocker).unwrap();
}

#[gpui::test]
fn upload_configuration_export_writes_a_chosen_file_without_importing(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-upload-config-ui-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        scroll_to_control("export-upload-configuration", window, cx);
        window.click("export-upload-configuration", cx);
        window.click("import-upload-configuration", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_new_path());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            this.export_upload_configuration(cx);
            this.import_upload_configuration(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("Configuration export canceled"));
            assert!(this.upload_destination.is_none() && this.upload_named.is_empty());
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap()
                .with_authentication("main".into(), app_core::UploadAuthentication::Bearer)
                .unwrap(),
            );
            this.upload_named = vec![
                app_core::NamedUploadDestination::new(
                    "Host".into(),
                    app_core::UploadDestination::manual(
                        "https://named.invalid/upload".into(),
                        app_core::UploadMethod::Post,
                        "file".into(),
                        None,
                        false,
                    )
                    .unwrap(),
                )
                .unwrap(),
            ];
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.export_upload_configuration(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(root.join("backup")));
    cx.run_until_parked();
    let exported = std::fs::read_to_string(root.join("backup.json")).unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("Configuration exported"));
            assert!(!exported.contains("secret"));
            assert!(
                exported.contains("old.invalid")
                    && exported.contains("Host")
                    && exported.contains("main")
            );
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/kept")
            );
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.import_upload_configuration(cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| this.import_upload_configuration(cx))
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("Configuration import canceled"));
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            assert_eq!(this.upload_named[0].name(), "Host");
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.export_upload_configuration(cx);
            this.import_upload_configuration(cx);
            assert!(this.upload_cancel.is_some());
            this.show_page(ControlPage::Sources, cx);
            assert!(!this.upload_named_open);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn sharex_import_applies_a_session_destination_without_writing_settings(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-sharex-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("host.sxcu");
    std::fs::write(
        &profile,
        r#"{
        "Name": "Host",
        "DestinationType": "ImageUploader",
        "RequestURL": "https://sharex.invalid/upload",
        "URL": "{json:url}"
    }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("import-sharex-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            this.import_sharex_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("ShareX import canceled"));
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://old.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/kept")
            );
            this.import_sharex_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://sharex.invalid"
            );
            assert!(this.upload_status.contains("ShareX Host"));
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            assert!(this.upload_named.is_empty());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.import_sharex_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://sharex.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn sharex_export_writes_a_chosen_file_without_secrets(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-sharex-export-ui-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("export-sharex-destination").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://sharex.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    Some("/url".into()),
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://sharex.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        scroll_to_control("export-sharex-destination", window, cx);
        window.click("export-sharex-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_new_path());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            this.export_sharex_destination(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("ShareX export canceled"));
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://sharex.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://sharex.invalid/share/kept")
            );
            this.export_sharex_destination(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(root.join("host")));
    cx.run_until_parked();
    let exported = std::fs::read_to_string(root.join("host.sxcu")).unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("ShareX profile exported"));
            assert!(this.upload_status.contains("secrets were not written"));
            assert!(!exported.contains("secret"));
            assert!(!exported.contains("credential"));
            assert!(exported.contains("sharex.invalid") && exported.contains("{json:url}"));
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://sharex.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://sharex.invalid/share/kept")
            );
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.export_sharex_destination(cx);
            assert!(this.upload_cancel.is_some());
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_custom_headers_without_uploading_or_persisting(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-headers-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://headers.invalid/upload",
            "field": "file",
            "json_pointer": "/url",
            "headers": { "X-Client": "Shotlet" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://headers.invalid");
            assert_eq!(
                destination
                    .request_headers()
                    .get("X-Client")
                    .map(String::as_str),
                Some("Shotlet")
            );
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://headers.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_query_parameters_without_uploading_or_persisting(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-query-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://query.invalid/upload",
            "field": "file",
            "json_pointer": "/url",
            "query": { "format": "json" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://query.invalid");
            assert_eq!(
                destination
                    .request_query()
                    .get("format")
                    .map(String::as_str),
                Some("json")
            );
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://query.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_form_fields_without_uploading_or_persisting(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-form-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://form.invalid/upload",
            "field": "file",
            "json_pointer": "/url",
            "form": { "title": "screenshot" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://form.invalid");
            assert_eq!(
                destination.request_form().get("title").map(String::as_str),
                Some("screenshot")
            );
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://form.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_json_body_without_uploading_or_persisting(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root =
        std::env::temp_dir().join(format!("shotlet-json-body-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://json.invalid/upload",
            "field": "file",
            "json_pointer": "/url",
            "json": { "image": "{base64}", "type": "file" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://json.invalid");
            assert_eq!(
                destination.request_json().get("image").map(String::as_str),
                Some("{base64}")
            );
            assert_eq!(
                destination.request_json().get("type").map(String::as_str),
                Some("file")
            );
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://json.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_composed_result_link_without_uploading_or_persisting(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-composed-link-ui-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://composed.invalid/upload",
            "field": "file",
            "json_pointer": "/id",
            "link_prefix": "https://cdn.composed.invalid/",
            "link_suffix": ".png"
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://composed.invalid");
            assert_eq!(destination.link_prefix(), "https://cdn.composed.invalid/");
            assert_eq!(destination.link_suffix(), ".png");
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://composed.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_extra_result_urls_without_uploading_or_persisting(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let root =
        std::env::temp_dir().join(format!("shotlet-extra-links-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://extras.invalid/upload",
            "field": "file",
            "json_pointer": "/url",
            "thumbnail": { "json_pointer": "/thumbnail_url" },
            "deletion": { "json_pointer": "/delete" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.upload_thumbnail = Some("https://old.invalid/t.png".into());
            this.upload_deletion = Some("https://old.invalid/delete".into());
            this.show_page(ControlPage::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("copy-upload-thumbnail").is_some());
        assert!(window.try_find("copy-upload-deletion").is_some());
    })
    .unwrap();
    show_settings(handle, workspace::SettingsSection::Uploads, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://extras.invalid");
            assert_eq!(
                destination.thumbnail_template().as_deref(),
                Some("{json:thumbnail_url}")
            );
            assert_eq!(
                destination.deletion_template().as_deref(),
                Some("{json:delete}")
            );
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.upload_thumbnail.is_none());
            assert!(this.upload_deletion.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://extras.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_regex_result_without_uploading_or_persisting(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root =
        std::env::temp_dir().join(format!("shotlet-regex-link-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://regex.invalid/upload",
            "field": "file",
            "response": { "type": "regex", "pattern": "href=\"([^\"]+)\"", "group": "1" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://regex.invalid");
            assert_eq!(destination.regex_pattern(), Some(r#"href="([^"]+)""#));
            assert_eq!(destination.regex_group(), Some("1"));
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://regex.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn load_destination_applies_xml_result_without_uploading_or_persisting(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-xml-link-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = root.join("destination.json");
    std::fs::write(
        &profile,
        r#"{
            "url": "https://xml.invalid/upload",
            "field": "file",
            "response": { "type": "xml", "path": "/files/file[1]/url" }
        }"#,
    )
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("load-upload-destination", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.upload_config_loading);
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            assert!(this.upload_status.contains("canceled"));
            assert!(this.upload_destination.is_none());
            this.load_upload_destination(cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![profile.clone()]));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.upload_config_loading);
            let destination = this.upload_destination.as_ref().unwrap();
            assert_eq!(destination.origin(), "https://xml.invalid");
            assert_eq!(destination.xml_path(), Some("/files/file[1]/url"));
            assert!(this.upload_status.contains("Session only"));
            assert!(this.upload_url.is_none());
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.load_upload_destination(cx);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://xml.invalid"
            );
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn upload_image_accepts_unsaved_capture_without_writing_library(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.last_capture = Some(CapturedImage {
                desktop_layout: None,
                width: 1,
                height: 1,
                pixels: Arc::new(image::RgbaImage::new(1, 1)),
                png_path: PathBuf::from("unsaved.png"),
                display_id: "fixture".into(),
                window_id: None,
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            });
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("strip-upload-metadata").checked(), Some(false));
        assert_ne!(window.find("strip-upload-metadata").disabled(), Some(true));
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://memory.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.show_page(ControlPage::History, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(window.find("upload-saved-png").disabled(), Some(true));
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.saving = true;
            this.start_upload(cx);
            assert!(this.upload_cancel.is_none());
            this.saving = false;
            this.editor_closing = true;
            this.start_upload(cx);
            assert!(this.upload_cancel.is_none());
            this.editor_closing = false;
            this.settings_saving = true;
            this.persist_strip_metadata_on_upload(true, cx);
            assert!(!this.strip_metadata_on_upload);
            this.settings_saving = false;
            assert!(this.last_saved.is_none());
            assert!(this.last_capture.is_some());
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
}

#[gpui::test]
fn settings_backup_export_writes_a_chosen_file_without_importing(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-settings-backup-ui-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.jpeg_quality = 73;
            this.filename_template = "Shot-{date}".into();
            this.strip_metadata_on_upload = true;
            this.output_profile = CaptureOutputProfile::CopyOnly;
            this.output_task_profiles[0] = Some(CaptureOutputProfile::SaveOnly);
            this.capture_delay_seconds = 7;
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://kept.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://kept.invalid/share".into());
            this.show_settings(workspace::SettingsSection::System, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        scroll_to_control("export-settings", window, cx);
        window.click("export-settings", cx);
        window.click("import-settings", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_new_path());
    handle
        .update(cx, |this, _, cx| {
            assert!(this.settings_saving);
            this.export_settings(cx);
            this.import_settings(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.settings_saving);
            assert!(this.settings_status.contains("Export canceled"));
            assert_eq!(this.jpeg_quality, 73);
            assert_eq!(this.output_profile, CaptureOutputProfile::CopyOnly);
            this.export_settings(cx);
        })
        .unwrap();
    cx.simulate_new_path_selection(|_| Some(root.join("backup")));
    cx.run_until_parked();
    let exported = std::fs::read_to_string(root.join("backup.json")).unwrap();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.settings_saving);
            assert!(this.settings_status.contains("Settings exported"));
            assert!(!exported.contains("secret"));
            assert!(!exported.contains("kept.invalid"));
            assert!(exported.contains("Shot-{date}") && exported.contains("copy_only"));
            assert!(exported.contains("save_only"));
            assert!(exported.contains("\"strip_metadata_on_upload\": true"));
            assert_eq!(this.jpeg_quality, 73);
            assert_eq!(
                this.upload_destination.as_ref().unwrap().origin(),
                "https://kept.invalid"
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://kept.invalid/share")
            );
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.import_settings(cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    handle
        .update(cx, |this, _, cx| this.import_settings(cx))
        .unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.settings_saving);
            assert!(this.settings_status.contains("Import canceled"));
            assert_eq!(this.jpeg_quality, 73);
            assert_eq!(this.output_profile, CaptureOutputProfile::CopyOnly);
            this.settings_saving = true;
            this.export_settings(cx);
            this.import_settings(cx);
            assert!(this.settings_saving);
            this.settings_saving = false;
            this.show_page(ControlPage::Sources, cx);
        })
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn upload_remove_credential_stays_idle_without_an_attached_reference(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("remove-upload-credential").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.remove_upload_credential(cx);
            assert!(!this.upload_config_loading);
            assert_eq!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference(),
                None
            );
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("remove-upload-credential").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_destination = Some(
                this.upload_destination
                    .take()
                    .unwrap()
                    .with_authentication("main".into(), app_core::UploadAuthentication::Bearer)
                    .unwrap(),
            );
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.remove_upload_credential(cx);
            assert!(!this.upload_config_loading);
            assert_eq!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference(),
                Some("main")
            );
            this.upload_cancel = None;
            this.upload_config_loading = true;
            this.remove_upload_credential(cx);
            assert_eq!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference(),
                Some("main")
            );
            this.upload_config_loading = false;
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        scroll_to_control("remove-upload-credential", window, cx);
        assert_ne!(
            window.find("remove-upload-credential").disabled(),
            Some(true)
        );
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/kept")
            );
            assert_eq!(
                this.upload_destination
                    .as_ref()
                    .unwrap()
                    .credential_reference(),
                Some("main")
            );
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            assert!(!this.upload_config_loading);
        })
        .unwrap();
}

#[gpui::test]
fn upload_destination_probe_stays_idle_without_a_destination_or_saved_image(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("test-upload-destination").is_none());
        assert!(window.try_find("cancel-upload").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_url = Some("https://old.invalid/share/kept".into());
            this.start_destination_probe(cx);
            assert!(
                this.upload_cancel.is_none() && this.upload_generation == 0 && !this.upload_probe
            );
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/kept")
            );
            this.upload_destination = Some(
                app_core::UploadDestination::manual(
                    "https://old.invalid/upload".into(),
                    app_core::UploadMethod::Post,
                    "file".into(),
                    None,
                    false,
                )
                .unwrap(),
            );
            this.saving = true;
            this.start_destination_probe(cx);
            assert!(
                this.upload_cancel.is_none() && this.upload_generation == 0 && !this.upload_probe
            );
            this.saving = false;
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.upload_generation = 4;
            this.start_destination_probe(cx);
            assert_eq!(this.upload_generation, 4);
            assert!(!this.upload_probe);
            this.upload_cancel = None;
            this.upload_generation = 0;
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(
            window.find("test-upload-destination").disabled(),
            Some(true)
        );
        assert!(window.try_find("cancel-upload").is_none());
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.upload_probe = true;
            this.upload_cancel = Some(app_core::UploadCancellation::default());
            this.show_settings(workspace::SettingsSection::Uploads, cx);
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("test-upload-destination").disabled(),
            Some(true)
        );
        assert_ne!(window.find("cancel-upload").disabled(), Some(true));
        window.click("cancel-upload", cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert!(this.upload_cancel_requested);
            assert!(this.upload_status.starts_with("Canceling test"));
            assert_eq!(
                this.upload_url.as_deref(),
                Some("https://old.invalid/share/kept")
            );
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            assert!(this.upload_history_entries.is_empty());
            this.upload_cancel = None;
            this.upload_probe = false;
            this.upload_generation = 0;
            this.upload_cancel_requested = false;
        })
        .unwrap();
}

#[gpui::test]
fn library_copy_path_routes_menu_and_discards_stale_status(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            this.history_entries = vec![app_core::HistoryEntry {
                id: 42,
                path: PathBuf::from("C:/Saved captures/Grüße.png"),
                width: 2,
                height: 3,
                created_at: "2026-11-12".into(),
                mime_type: "image/png".into(),
                bytes: 2048,
                details: Default::default(),
            }];
            let revision = this.history_revision;
            this.run_history_command(42, revision.wrapping_add(1), HistoryCommand::CopyPath, cx);
            this.run_history_command(43, revision, HistoryCommand::CopyPath, cx);
            this.history_loading = true;
            this.run_history_command(42, revision, HistoryCommand::CopyPath, cx);
            this.history_loading = false;
            assert!(!this.copying);
            let clipboard = this.clipboard.clone();
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _guard = clipboard.lock().unwrap();
                    panic!("synthetic clipboard state failure");
                }))
                .is_err()
            );
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("history-more-actions", cx);
        let item = window.find_by_label("Copy file path");
        assert!(item.visible());
        use crate::ui::test::TestWindowExt;
        let bounds = item.bounds();
        window.pointer_down(bounds.center(), gpui::MouseButton::Left, cx);
        window.pointer_up(bounds.center(), gpui::MouseButton::Left, cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert!(this.copying);
            assert_eq!(this.history_action_status, "Copying file path…");
            this.history_revision = this.history_revision.wrapping_add(1);
            this.history_action_status = "New page status".into();
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.copying);
            assert_eq!(this.history_action_status, "New page status");
            assert!(this.last_saved.is_none() && this.last_capture.is_none());
            this.run_history_command(42, this.history_revision, HistoryCommand::CopyPath, cx);
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(!this.copying);
            assert_eq!(
                this.history_action_status,
                "Could not copy file path: Clipboard state is unavailable"
            );
            assert_eq!(this.history_entries.len(), 1);
        })
        .unwrap();
}

#[gpui::test]
fn quit_waits_for_work_inside_a_kit_root(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |state, _, _| state.saving = true)
        .unwrap();
    show_settings(handle, workspace::SettingsSection::System, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        scroll_to_control("sidebar-quit", window, cx);
        window.click("sidebar-quit", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(state.quitting);
        assert!(state.saving);
    });
}

#[gpui::test]
fn escape_releases_an_overlay_inside_its_kit_root(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.update(|cx| cx.bind_keys([KeyBinding::new("escape", CloseOverlay, Some("Overlay"))]));
    handle
        .update(cx, |state, _, cx| {
            let source = CapturedImage {
                desktop_layout: None,
                display_id: if cfg!(target_os = "macos") {
                    "4294967295"
                } else {
                    "fixture"
                }
                .into(),
                window_id: None,
                width: 4,
                height: 3,
                pixels: Arc::new(image::RgbaImage::new(4, 3)),
                png_path: PathBuf::from("unused-source.png"),
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: Some(app_core::DisplayGeometry {
                    mac_coordinates: {
                        #[cfg(target_os = "macos")]
                        {
                            Some(mac_geometry_fixture(4, 3, -4, 0, 1.25))
                        }
                        #[cfg(not(target_os = "macos"))]
                        {
                            None
                        }
                    },
                    x: -4,
                    y: 0,
                    width: 4,
                    height: 3,
                    scale_factor: 1.25,
                    rotation: 0.0,
                }),
            };
            state.set_last_region(Some(
                app_core::RememberedRegion::from_snapshot(
                    &source,
                    app_core::PixelRegion {
                        x: 1,
                        y: 1,
                        width: 2,
                        height: 2,
                    },
                )
                .unwrap(),
            ));
            state.show_overlays(
                OverlayMode::Probe,
                &[],
                &HashMap::new(),
                SelectionSetup::default(),
                cx,
            );
        })
        .unwrap();
    let overlay = cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert_eq!(state.live_overlay_count(cx), 1);
        state.overlays[0]
    });
    cx.update_window(overlay.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert_eq!(state.live_overlay_count(cx), 0);
        assert!(state.overlays.is_empty());
        assert!(state.last_saved.is_none());
        assert!(state.last_capture.is_none());
        assert_eq!(
            state.last_region.as_ref().unwrap().area(),
            app_core::PixelRegion {
                x: 1,
                y: 1,
                width: 2,
                height: 2
            }
        );
    });
}

#[gpui::test]
fn library_checkbox_keeps_controlled_selection_and_disabled_state(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    cx.update_window(window, |_, window, cx| window.press(&shortcut("1"), cx))
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |state, _, _| {
            state.history_entries = vec![app_core::HistoryEntry {
                id: 42,
                path: PathBuf::from("Synthetic.png"),
                width: 2,
                height: 3,
                created_at: "2026-11-11".into(),
                mime_type: "image/png".into(),
                bytes: 2048,
                details: Default::default(),
            }];
        })
        .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("select-history-entry", cx);
        assert_eq!(window.find("select-history-entry").checked(), Some(true));
    })
    .unwrap();
    cx.update(|cx| assert_eq!(handle.read(cx).unwrap().history_selected, vec![42]));
    handle
        .update(cx, |state, _, _| state.history_mutating = true)
        .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("select-history-entry").disabled(), Some(true));
        window.click("select-history-entry", cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(handle.read(cx).unwrap().history_selected, vec![42]));
}

fn synthetic_clipboard_image() -> gpui::Image {
    let source = image::RgbaImage::from_raw(2, 1, vec![11, 23, 37, 0, 43, 59, 71, 128]).unwrap();
    let mut bytes = std::io::Cursor::new(Vec::new());
    source
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    gpui::Image {
        format: gpui::ImageFormat::Png,
        bytes: bytes.into_inner(),
        id: 19,
    }
}

#[gpui::test]
fn bounded_clipboard_offer_opens_existing_editor_without_clipboard_or_disk_output(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-ui-offer-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(root.clone());
            this.open_redaction_source_with_read(
                EditorImage::Clipboard(app_core::NativeClipboardBackend::Automatic),
                Some(gpui::Task::ready(Ok(synthetic_clipboard_image()))),
                cx,
            );
            assert!(this.capturing);
            let generation = this.capture_generation;
            this.paste_image(cx);
            assert_eq!(this.capture_generation, generation);
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing);
        assert!(state.last_capture.is_none() && state.last_saved.is_none());
        assert_eq!(state.clipboard_status, "No capture yet");
        let editor = state.editor.unwrap().read(cx).unwrap();
        assert_eq!(
            editor.source.pixels.as_raw(),
            &[11, 23, 37, 0, 43, 59, 71, 128]
        );
    });
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(root).unwrap();
}

#[gpui::test]
fn clipboard_offer_failures_release_the_same_input_admission(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    for error in [
        gpui::ClipboardReadError::TooLarge,
        gpui::ClipboardReadError::TimedOut,
        gpui::ClipboardReadError::Canceled,
    ] {
        handle
            .update(cx, |this, _, cx| {
                this.output_directory = Some(std::env::temp_dir());
                this.open_redaction_source_with_read(
                    EditorImage::Clipboard(app_core::NativeClipboardBackend::Automatic),
                    Some(gpui::Task::ready(Err(error))),
                    cx,
                );
                assert!(this.capturing);
            })
            .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let state = handle.read(cx).unwrap();
            assert!(!state.capturing && state.editor.is_none());
            assert!(state.capture_status.starts_with("Could not load image:"));
            assert!(state.last_capture.is_none() && state.last_saved.is_none());
        });
    }
}

#[gpui::test]
fn stale_clipboard_offer_cannot_finish_a_later_input_or_open_an_editor(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let executor = cx.background_executor.clone();
    let timer = executor.clone();
    let read = executor.spawn(async move {
        timer.timer(std::time::Duration::from_secs(1)).await;
        Ok(synthetic_clipboard_image())
    });
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(std::env::temp_dir());
            this.open_redaction_source_with_read(
                EditorImage::Clipboard(app_core::NativeClipboardBackend::Automatic),
                Some(read),
                cx,
            );
        })
        .unwrap();
    cx.run_until_parked();
    let current = handle
        .update(cx, |this, _, cx| {
            this.native_capture_cancel.as_ref().unwrap().cancel();
            this.finish_capturing(cx);
            this.begin_capturing(cx);
            this.native_capture_cancel.as_ref().unwrap().clone()
        })
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(this.capturing && this.editor.is_none());
            assert!(current.check().is_ok());
            this.finish_capturing(cx);
        })
        .unwrap();
}

#[gpui::test]
fn native_encoded_drop_negotiates_without_decode_then_opens_exact_pixels(cx: &mut TestAppContext) {
    use gpui::InputEvent as _;
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-ui-raw-drop-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    handle
        .update(cx, |this, _, _| this.output_directory = Some(root.clone()))
        .unwrap();
    let bytes = Arc::new(synthetic_clipboard_image().bytes);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_event(
            gpui::FileDropEvent::ImageEntered {
                position: point(px(600.), px(350.)),
                image: gpui::ExternalImageDrop {
                    format: gpui::ImageFormat::Png,
                    bytes: None,
                },
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing && state.editor.is_none());
    });
    cx.update_window(handle.into(), |_, window, cx| {
        let position = point(px(600.), px(350.));
        for event in [
            gpui::FileDropEvent::ImageEntered {
                position,
                image: gpui::ExternalImageDrop {
                    format: gpui::ImageFormat::Png,
                    bytes: Some(bytes.clone()),
                },
            },
            gpui::FileDropEvent::Submit { position },
            gpui::FileDropEvent::Ended,
        ] {
            window.dispatch_event(event.to_platform_input(), cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(
            !state.capturing && state.editor.is_some(),
            "{}",
            state.capture_status
        );
        assert!(state.last_capture.is_none() && state.last_saved.is_none());
        let editor = state.editor.unwrap().read(cx).unwrap();
        assert_eq!(
            editor.source.pixels.as_raw(),
            &[11, 23, 37, 0, 43, 59, 71, 128]
        );
    });
    assert_eq!(Arc::strong_count(&bytes), 1);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(root).unwrap();
}

#[gpui::test]
fn native_url_drop_rejects_unbounded_or_unsupported_references_before_a_worker(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(std::env::temp_dir());
            for url in [
                Arc::<str>::from("data:image/png,invalid"),
                Arc::from("https://example.invalid/".to_owned() + &"x".repeat(4096)),
            ] {
                this.open_dropped_url(&gpui::ExternalUrlDrop { url }, cx);
                assert!(!this.capturing && this.editor.is_none());
                assert!(this.capture_status.starts_with("Drop one supported"));
            }
        })
        .unwrap();
}

#[gpui::test]
fn same_generation_cancel_after_render_cannot_open_or_finish_an_editor(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.output_directory = Some(std::env::temp_dir());
            this.begin_capturing(cx);
            let generation = this.capture_generation;
            let token = this.native_capture_cancel.as_ref().unwrap().clone();
            let pixels = image::RgbaImage::from_pixel(2, 1, image::Rgba([11, 23, 37, 128]));
            let source = CapturedImage {
                desktop_layout: None,
                display_id: "private synthetic input".into(),
                window_id: None,
                width: 2,
                height: 1,
                png_path: PathBuf::new(),
                pixels: Arc::new(pixels),
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            };
            let render = render_frame(&source);
            assert!(token.check().is_ok());
            // Represents Escape arriving after the worker rendered but before its callback.
            this.close_overlays(cx);
            assert!(token.check().is_err());
            assert_eq!(this.capture_generation, generation);
            this.deliver_image_input(generation, &token, Ok((source, render)), cx);
            assert!(!this.capturing && this.native_capture_cancel.is_none());
            assert!(this.editor.is_none());
            assert_eq!(this.capture_status, "Image opening canceled.");
            assert!(this.last_capture.is_none() && this.last_saved.is_none());
        })
        .unwrap();
    cx.run_until_parked();
}

fn delayed_native_drop_cancellation(cx: &mut TestAppContext, admit_newer_input: bool) {
    use gpui::InputEvent as _;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(std::env::temp_dir())
        })
        .unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let cancel_adapter = canceled.clone();
    cx.on_cancel_pending_native_drop(move || cancel_adapter.store(true, Ordering::Release));
    let position = point(px(600.), px(350.));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_event(
            gpui::FileDropEvent::ImageEntered {
                position,
                image: gpui::ExternalImageDrop {
                    format: gpui::ImageFormat::Png,
                    bytes: None,
                },
            }
            .to_platform_input(),
            cx,
        );
        assert!(cx.has_active_drag());
    })
    .unwrap();
    // Private native adapter: acquire bytes first, retaining cancellation until
    // foreground delivery, just as the native transfer's generation guard does.
    let executor = cx.background_executor.clone();
    let timer = executor.clone();
    let read = executor.spawn(async move {
        timer.timer(std::time::Duration::from_secs(1)).await;
        synthetic_clipboard_image()
    });
    let delivered = Arc::new(AtomicUsize::new(0));
    let counted = delivered.clone();
    let mut delivery = cx.clone();
    cx.foreground_executor
        .spawn(async move {
            let image = read.await;
            if canceled.load(Ordering::Acquire) {
                return;
            }
            counted.fetch_add(1, Ordering::Release);
            delivery
                .update_window(handle.into(), |_, window, cx| {
                    for event in [
                        gpui::FileDropEvent::ImageEntered {
                            position,
                            image: gpui::ExternalImageDrop {
                                format: image.format,
                                bytes: Some(Arc::new(image.bytes)),
                            },
                        },
                        gpui::FileDropEvent::Submit { position },
                        gpui::FileDropEvent::Ended,
                    ] {
                        window.dispatch_event(event.to_platform_input(), cx);
                    }
                })
                .unwrap();
        })
        .detach();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, cx| {
            assert!(!this.capturing);
            if admit_newer_input {
                this.begin_capturing(cx);
                this.finish_capturing(cx);
            } else {
                this.close_overlays(cx);
            }
            assert!(!this.capturing && !cx.has_active_drag());
        })
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(delivered.load(Ordering::Acquire), 0);
    cx.update(|cx| {
        let state = handle.read(cx).unwrap();
        assert!(!state.capturing && state.editor.is_none());
        assert!(state.last_capture.is_none() && state.last_saved.is_none());
    });
}

#[gpui::test]
fn escape_cancels_native_drop_before_application_image_admission(cx: &mut TestAppContext) {
    delayed_native_drop_cancellation(cx, false);
}

#[gpui::test]
fn newer_image_input_finishing_cannot_resurrect_an_old_native_drop(cx: &mut TestAppContext) {
    delayed_native_drop_cancellation(cx, true);
}

#[gpui::test]
fn history_previews_preserve_all_failed_capture_sources(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!(
        "shotlet-unsaved-preview-{}",
        app_core::cuid2(24)
    ));
    std::fs::create_dir(&root).unwrap();
    let preview = root.join("preview.png");
    image::RgbaImage::from_pixel(3, 2, image::Rgba([71, 73, 79, 255]))
        .save(&preview)
        .unwrap();
    let shots: Vec<_> = [11, 29]
        .into_iter()
        .enumerate()
        .map(|(index, red)| CapturedImage {
            desktop_layout: None,
            display_id: format!("failed-{index}"),
            window_id: None,
            width: 3,
            height: 2,
            pixels: Arc::new(image::RgbaImage::from_pixel(
                3,
                2,
                image::Rgba([red, 3, 5, 255]),
            )),
            png_path: root.join(format!("unsaved-{index}.png")),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        })
        .collect();
    let weak: Vec<_> = shots
        .iter()
        .map(|shot| Arc::downgrade(&shot.pixels))
        .collect();
    handle
        .update(cx, |this, _, _| {
            this.last_capture = shots.last().cloned();
            this.failed_capture_saves = shots;
            this.history_visible = true;
            this.history_entries = vec![
                app_core::HistoryEntry {
                    id: 1,
                    path: preview,
                    width: 3,
                    height: 2,
                    created_at: "fixture".into(),
                    mime_type: "image/png".into(),
                    bytes: 2048,
                    details: Default::default(),
                },
                app_core::HistoryEntry {
                    id: 2,
                    path: root.join("missing.png"),
                    width: 3,
                    height: 2,
                    created_at: "fixture".into(),
                    mime_type: "image/png".into(),
                    bytes: 2048,
                    details: Default::default(),
                },
            ];
            this.clipboard_status = "Clipboard: prior completed copy".into();
            assert!(this.history_thumbs.is_empty());
        })
        .unwrap();
    for id in [1, 2] {
        handle
            .update(cx, |this, _, cx| {
                this.preview_history_image(id, this.history_revision, cx);
                assert!(this.capturing);
                assert_eq!(this.failed_capture_saves.len(), 2);
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert!(!this.capturing);
                assert_eq!(this.failed_capture_saves.len(), 2);
                assert!(weak.iter().all(|source| source.upgrade().is_some()));
                assert_eq!(this.last_capture.as_ref().unwrap().display_id, "failed-1");
                assert_eq!(this.clipboard_status, "Clipboard: prior completed copy");
                if id == 1 {
                    assert!(this.history_preview.is_some());
                } else {
                    assert!(
                        this.history_preview_status
                            .starts_with("Preview unavailable:")
                    );
                }
            })
            .unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn desktop_topology_cancels_owned_native_work_without_releasing_admission_or_previous_output(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            let previous = PathBuf::from("previous-confirmed-output.png");
            this.last_saved = Some(previous.clone());
            this.clipboard_status = "Previous clipboard ownership".into();
            this.begin_capturing(cx);
            this.capture_display_generation = Some(this.topology_generation);
            let cancel = this.native_capture_cancel.as_ref().unwrap().clone();
            this.invalidate_capture_topology(cx);
            assert!(cancel.check().is_err());
            assert!(
                this.capturing,
                "admission stays owned until the worker retires"
            );
            assert_eq!(this.last_saved.as_ref(), Some(&previous));
            assert_eq!(this.clipboard_status, "Previous clipboard ownership");
            this.finish_capturing(cx);
            this.begin_capturing(cx);
            let image_load = this.native_capture_cancel.as_ref().unwrap().clone();
            this.invalidate_capture_topology(cx);
            assert!(
                image_load.check().is_ok(),
                "frozen image/file operations survive display changes"
            );
            this.finish_capturing(cx);
        })
        .unwrap();
}

#[gpui::test]
fn topology_change_discards_completed_native_pixels_before_output(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.begin_capturing(cx);
            this.capture_display_generation = Some(this.topology_generation);
            this.invalidate_capture_topology(cx);
            this.finish_capture_work(
                CaptureCompletion {
                    outlines: None,
                    result: Ok((vec![], HashMap::new())),
                    preview: true,
                    profile: CaptureOutputProfile::CopyOnly,
                    preset_region: None,
                    repeating_region: false,
                },
                cx,
            );
            assert!(!this.capturing && !this.preview_active);
            assert!(this.last_capture.is_none() && this.last_saved.is_none());
            assert!(this.capture_status.contains("canceled"));
        })
        .unwrap();
}

#[gpui::test]
fn new_overlay_survives_settling_onto_its_display_but_not_leaving_it(cx: &mut TestAppContext) {
    let control = open_workspace(cx);
    let owner = control
        .update(cx, |this, _, cx| {
            this.preview_active = true;
            cx.entity().downgrade()
        })
        .unwrap();
    let (display, bounds) = cx.update(|cx| {
        let display = cx.primary_display().unwrap();
        (display.id(), display.bounds())
    });
    let shot = CapturedImage {
        desktop_layout: None,
        display_id: u64::from(display).to_string(),
        window_id: None,
        width: 2,
        height: 2,
        pixels: Arc::new(image::RgbaImage::new(2, 2)),
        png_path: PathBuf::from("synthetic-settling.png"),
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
    };
    // Windows creates the overlay slightly off its display and applies fullscreen afterwards.
    let overlay = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                bounds.origin,
                bounds.size - size(px(16.), px(9.)),
            ))),
            ..overlay_options(OverlayMode::Fullscreen, display, bounds)
        };
        cx.open_kit_window(options, |window, cx| {
            let generation = owner
                .read_with(cx, |this, _| (this.capture_generation, this.topology_generation))
                .unwrap();
            cx.new(|cx| {
                let render = render_frame(&shot);
                let mut overlay = Overlay::new(
                    display,
                    bounds,
                    OverlayMode::Fullscreen,
                    generation,
                    owner,
                    window,
                    cx,
                );
                overlay.present(shot, render, &SelectionSetup::default(), false, window, cx);
                overlay
            })
        })
        .unwrap()
    });
    cx.simulate_window_resize(overlay.into(), bounds.size);
    cx.run_until_parked();
    overlay
        .update(cx, |overlay, _, _| {
            assert!(overlay.active, "settling is not a display change");
            assert!(overlay.editor.is_some());
        })
        .unwrap();
    control
        .update(cx, |this, _, _| assert!(this.preview_active))
        .unwrap();
    cx.simulate_window_resize(overlay.into(), bounds.size - size(px(100.), px(0.)));
    cx.run_until_parked();
    overlay
        .update(cx, |overlay, _, _| {
            assert!(!overlay.active && overlay.editor.is_none());
        })
        .unwrap();
    control
        .update(cx, |this, _, _| {
            assert!(!this.preview_active);
            assert!(this.capture_status.contains("display geometry changed"));
        })
        .unwrap();
}

#[gpui::test]
fn resized_overlay_drops_frozen_pixels_and_stale_cancel_cannot_close_later_preview(
    cx: &mut TestAppContext,
) {
    let handle = open_workspace(cx);
    let overlay = handle
        .update(cx, |this, _, cx| {
            let shot = CapturedImage {
                desktop_layout: None,
                display_id: u64::from(cx.primary_display().unwrap().id()).to_string(),
                window_id: None,
                width: 2,
                height: 2,
                pixels: Arc::new(image::RgbaImage::from_pixel(
                    2,
                    2,
                    image::Rgba([9, 17, 33, 255]),
                )),
                png_path: PathBuf::from("synthetic-selection.png"),
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            };
            let mut renders = HashMap::new();
            renders.insert(shot.png_path.clone(), render_frame(&shot));
            let setup = SelectionSetup {
                tool: Some(tools::ScreenTool::Measure),
                ..Default::default()
            };
            this.show_overlays(OverlayMode::Fullscreen, &[shot], &renders, setup, cx);
            this.overlays[0]
        })
        .unwrap();
    overlay
        .update(cx, |overlay, window, cx| {
            overlay.drag_start = Some(point(px(0.), px(0.)));
            window.set_scale_factor(window.scale_factor() + 0.25);
            overlay.finish_drag(point(px(1.), px(1.)), window, cx);
            assert!(!overlay.active);
            assert!(overlay.snapshot.is_none() && overlay.render_image.is_none());
            assert!(overlay.drag_start.is_none());
            // Queued geometry cancellation belongs only to the previous selection.
            overlay
                .owner
                .update(cx, |this, _| {
                    this.capture_generation = this.capture_generation.wrapping_add(1);
                    this.capture_status = "Later preview".into();
                })
                .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(this.preview_active);
            assert_eq!(this.capture_status, "Later preview");
            assert!(this.last_capture.is_none() && this.last_saved.is_none());
        })
        .unwrap();
}

/// A measured area stays until it is copied, and a color is written the way it was chosen.
#[gpui::test]
fn measured_areas_can_be_adjusted_and_colors_change_their_format(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let open = |cx: &mut TestAppContext, tool| {
        handle
            .update(cx, |this, _, cx| {
                let shot = CapturedImage {
                    desktop_layout: None,
                    display_id: u64::from(cx.primary_display().unwrap().id()).to_string(),
                    window_id: None,
                    width: 400,
                    height: 300,
                    pixels: Arc::new(image::RgbaImage::from_pixel(400, 300, image::Rgba([255, 128, 0, 255]))),
                    png_path: PathBuf::from("synthetic-selection.png"),
                    elapsed_ms: 0,
                    source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                    display_geometry: None,
                };
                let renders = HashMap::from([(shot.png_path.clone(), render_frame(&shot))]);
                let setup = SelectionSetup { tool: Some(tool), ..Default::default() };
                this.show_overlays(OverlayMode::Fullscreen, &[shot], &renders, setup, cx);
                this.overlays[0]
            })
            .unwrap()
    };
    let overlay = open(cx, tools::ScreenTool::Measure);
    overlay
        .update(cx, |overlay, window, cx| {
            let viewport = window.viewport_size();
            let at = |x: f32, y: f32| {
                point(viewport.width * (x / 400.), viewport.height * (y / 300.))
            };
            let size = |overlay: &Overlay| overlay.ruler.map(|area| [area.width, area.height]);
            overlay.drag_start = Some(at(100., 100.));
            overlay.finish_drag(at(200., 180.), window, cx);
            assert_eq!(size(overlay), Some([100, 80]));
            // The lower right corner moves, the other one stays.
            overlay.grab_ruler(at(200., 180.), viewport);
            assert_eq!(overlay.ruler_grip, Some([1, 1]));
            overlay.drag_start = Some(at(200., 180.));
            overlay.drag_end = at(203., 184.);
            assert_eq!(overlay.measured(viewport).map(|area| area.width), Some(103));
            overlay.finish_drag(at(203., 184.), window, cx);
            assert_eq!(size(overlay), Some([103, 84]));
            assert!(overlay.ruler_grip.is_none() && overlay.drag_start.is_none());
            overlay.finish_tool_with(overlay.ruler.unwrap(), [0.; 2], cx);
        })
        .unwrap();
    cx.run_until_parked();
    let copied = |cx: &mut TestAppContext| cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied(cx).as_deref(), Some("103 × 84"));

    let overlay = open(cx, tools::ScreenTool::Color);
    overlay.update(cx, |overlay, _, cx| overlay.next_color_format(cx)).unwrap();
    cx.run_until_parked();
    overlay
        .update(cx, |overlay, window, cx| {
            assert_eq!(overlay.color_format, app_core::ColorFormat::Rgb);
            overlay.drag_start = Some(point(px(5.), px(5.)));
            overlay.finish_drag(point(px(5.), px(5.)), window, cx);
            assert!(overlay.ruler.is_none());
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(copied(cx).as_deref(), Some("rgb(255, 128, 0)"));
}

#[gpui::test]
fn deferred_topology_retirement_cannot_close_a_new_selection(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, cx| {
            this.preview_active = true;
            this.invalidate_capture_topology(cx);
            this.capture_generation = this.capture_generation.wrapping_add(1);
            this.capture_status = "Later topology selection".into();
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert!(this.preview_active);
            assert_eq!(this.capture_status, "Later topology selection");
        })
        .unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn selection_topology_cancel_after_render_restores_the_same_hidden_control(
    cx: &mut TestAppContext,
) {
    let control = open_workspace(cx);
    let (overlay, source_pixels) = control
        .update(cx, |this, window, cx| {
            let source = CapturedImage {
                desktop_layout: None,
                display_id: u64::from(cx.primary_display().unwrap().id()).to_string(),
                window_id: None,
                width: 4,
                height: 4,
                pixels: Arc::new(image::RgbaImage::from_pixel(
                    4,
                    4,
                    image::Rgba([9, 17, 33, 255]),
                )),
                png_path: PathBuf::from("synthetic-topology-selection.png"),
                elapsed_ms: 0,
                source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                display_geometry: None,
            };
            let source_pixels = Arc::downgrade(&source.pixels);
            let mut renders = HashMap::new();
            renders.insert(source.png_path.clone(), render_frame(&source));
            this.show_overlays(
                OverlayMode::Fullscreen,
                &[source],
                &renders,
                SelectionSetup::default(),
                cx,
            );
            this.test_selection_topology_after_prepare = true;
            window.minimize_window();
            (this.overlays[0], source_pixels)
        })
        .unwrap();
    cx.run_until_parked();
    control
        .update(cx, |this, window, _| {
            assert!(
                !window.is_visible(),
                "fixture must own a hidden existing control"
            );
            assert!(this.preview_active && !this.capturing);
            assert_eq!(this.control, Some(control.into()));
        })
        .unwrap();
    cx.update_window(overlay.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click_at("editor-image-area", point(px(400.), px(400.)), cx);
    })
    .unwrap();
    // Exercises release -> real crop/render -> topology event -> rejected delivery,
    // followed by the native test-window activation/visibility event.
    cx.run_until_parked();
    control
        .update(cx, |this, window, _| {
            assert_eq!(this.control, Some(control.into()));
            assert!(
                window.is_visible(),
                "canceled selection must restore the existing control"
            );
            assert!(!this.capturing && !this.preview_active);
            assert!(this.native_capture_cancel.is_none() && this.editor.is_none());
            assert!(this.capture_status.to_lowercase().contains("cancel"));
            assert!(this.last_capture.is_none() && this.last_saved.is_none());
            assert!(!this.copying && !this.saving);
            assert!(source_pixels.upgrade().is_none());
        })
        .unwrap();
}

fn library_entries(count: i64) -> Vec<app_core::HistoryEntry> {
    (0..count)
        .map(|index| app_core::HistoryEntry {
            id: 100 - index,
            path: PathBuf::from(format!("C:/Saved captures/{index}.png")),
            width: 2,
            height: 3,
            created_at: "2026-11-11".into(),
            mime_type: "image/png".into(),
            bytes: 2048,
            details: Default::default(),
        })
        .collect()
}

#[gpui::test]
fn wide_pictures_and_long_names_keep_the_cards_inside_the_library(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.simulate_window_resize(handle.into(), size(px(1060.), px(760.)));
    handle
        .update(cx, |this, _, cx| {
            this.history_entries = library_entries(7);
            for entry in &mut this.history_entries {
                let name = format!("{} A window with a long title.png", entry.id);
                entry.path.set_file_name(name);
            }
            for id in 94..=100 {
                let frame = image::Frame::new(image::RgbaImage::new(480, 60 + id));
                this.history_thumbs.insert(
                    i64::from(id),
                    Arc::new(gpui::RenderImage::new(vec![frame])),
                );
            }
            cx.notify();
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let card = |id: i64| {
            window.find(gpui::SharedString::from(format!("history-entry-{id}"))).bounds()
        };
        let detail = window.find("add-image-tag").bounds();
        for id in 94..=100 {
            assert!((card(id).size.width - card(100).size.width).abs() <= px(1.));
            assert!(card(id).right() <= detail.left(), "{:?} {detail:?}", card(id));
        }
    })
    .unwrap();
}

#[gpui::test]
fn removed_images_come_back_and_tags_are_changed_one_by_one(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let root = std::env::temp_dir().join(format!("shotlet-undo-ui-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let database = root.join("history.sqlite3");
    for index in 0..3 {
        let path = root.join(format!("shot-{index}.png"));
        image::RgbaImage::new(2, 3).save(&path).unwrap();
        app_core::record_saved_capture(&database, &path).unwrap();
    }
    handle.update(cx, |this, _, _| this.history_database = Some(database.clone())).unwrap();
    cx.update_window(handle.into(), |_, window, cx| window.press(&shortcut("1"), cx)).unwrap();
    cx.run_until_parked();
    let ids = handle
        .update(cx, |this, _, _| {
            this.history_entries.iter().map(|entry| entry.id).collect::<Vec<_>>()
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("history-entry-{}", ids[1]), cx);
        window.render_frame(cx);
        window.click("add-image-tag", cx);
        window.render_frame(cx);
        window.input("tax, 2026", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("remove-image-tag", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let revision = handle
        .update(cx, |this, _, cx| {
            assert_eq!(&*this.history_entries[1].details.tags, "2026");
            this.remove_history_capture(ids[1], cx);
            this.history_revision
        })
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.history_entries.len(), 2);
            assert_eq!(this.history_revision, revision, "the list is not read again");
            assert_eq!(this.history_focus, Some(ids[2]), "the neighbor is chosen");
        })
        .unwrap();
    for _ in 0..2 {
        // The message slides in from the side.
        cx.executor().advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
    }
    cx.update_window(handle.into(), |_, window, cx| window.click("notification-action", cx))
        .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            let now: Vec<_> = this.history_entries.iter().map(|entry| entry.id).collect();
            assert_eq!(now, ids);
            assert_eq!(&*this.history_entries[1].details.tags, "2026");
        })
        .unwrap();
    std::fs::remove_dir_all(root).ok();
}

#[gpui::test]
fn choosing_an_image_by_mouse_and_keys_changes_the_detail_panel(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| this.history_entries = library_entries(20))
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.find("edit-history-file");
        window.click("history-entry-99", cx);
        window.press("right", cx);
    })
    .unwrap();
    let columns = handle
        .update(cx, |this, _, _| {
            assert_eq!(this.history_focus, Some(98));
            this.grid_columns
        })
        .unwrap();
    assert!(columns > 1);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press("down", cx);
        window.press("left", cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.history_focus, Some(99 - columns as i64));
            // Without a folder nothing may start, neither by key nor by double click.
            assert!(this.editor.is_none() && !this.capturing);
        })
        .unwrap();
    // The same keys belong to the text while someone is typing.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("library-search", cx);
        window.press("right", cx);
        window.press("delete", cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.history_focus, Some(99 - columns as i64));
            assert!(!this.history_mutating && this.history_entries.len() == 20);
        })
        .unwrap();
}

#[gpui::test]
fn cards_show_uploads_and_recordings_only_offer_what_works(cx: &mut TestAppContext) {
    use upload_source::UploadTarget;
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    cx.run_until_parked();
    let target = handle
        .update(cx, |this, _, _| {
            this.history_entries = library_entries(2);
            let clip = &mut this.history_entries[0];
            clip.path = PathBuf::from("C:/Saved captures/Demo.mp4");
            clip.mime_type = "video/mp4".into();
            this.history_lengths.insert(100, std::time::Duration::from_secs(75));
            let target = UploadTarget::File(clip.path.clone());
            this.card_uploads.start(Some(target.clone()));
            this.card_uploads
                .progress(app_core::UploadProgress { prepared: 42, total: 100 });
            target
        })
        .unwrap();
    let shown = |cx: &mut TestAppContext| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("card-upload").label().map(|label| label.to_string())
        })
        .unwrap()
    };
    assert_eq!(shown(cx).as_deref(), Some("Uploading 42 %"));
    handle
        .update(cx, |this, _, cx| {
            this.card_uploads.end(Some("The server is offline"));
            cx.notify();
        })
        .unwrap();
    assert_eq!(shown(cx).as_deref(), Some("Upload failed"));
    handle
        .update(cx, |this, _, cx| {
            this.card_uploads.start(Some(target));
            this.card_uploads.end(None);
            // Image tools must not start for a video.
            let revision = this.history_revision;
            for command in [
                HistoryCommand::ReadText,
                HistoryCommand::ReadQr,
                HistoryCommand::Pin,
                HistoryCommand::Export,
                HistoryCommand::Relink,
            ] {
                this.run_history_command(100, revision, command, cx);
            }
            assert!(!this.tool_busy && !this.saving && !this.history_mutating);
            assert!(this.editor.is_none() && this.history_selected.is_empty());
        })
        .unwrap();
}

#[gpui::test]
fn the_first_capture_fills_the_empty_library_and_offers_to_save(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let shot = CapturedImage {
        desktop_layout: None,
        width: 40,
        height: 30,
        pixels: Arc::new(image::RgbaImage::new(40, 30)),
        png_path: "unsaved.png".into(),
        display_id: "fixture".into(),
        window_id: None,
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
    };
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(std::env::temp_dir());
            this.output_profile = CaptureOutputProfile::CopyOnly;
            this.last_render = Some(render_thumbnail(&shot));
            this.last_capture = Some(shot);
        })
        .unwrap();
    for (width, height, low) in [(1060., 760., false), (900., 700., false), (900., 480., true)] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(height)));
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let bounds = |id: &'static str| window.find(id).bounds();
            let tile = bounds("new-capture");
            assert_eq!(tile.size.height, px(if low { 34. } else { 60. }));
            // The main way is the widest, and the menu ends inside the window.
            assert!(tile.size.width > bounds("capture-region").size.width);
            assert!(bounds("more-captures").right() <= px(width));
            assert!(bounds("after-capture-copy").top() >= tile.bottom());
            let edit = bounds("redact-last-capture");
            assert!(edit.left() > px(width / 2.) && edit.right() <= px(width));
            assert!(edit.top() >= bounds("after-capture-copy").bottom() || low);
            assert!(window.try_find("add-image").is_none());
            if !low {
                assert!(bounds("save-from-now-on").bottom() < bounds("status-bar").top());
            }
        })
        .unwrap();
    }
    // With the smallest window the capture is a card as before.
    cx.simulate_window_resize(handle.into(), size(px(680.), px(480.)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("more-captures").bounds().right() <= px(680.));
        window.find("redact-last-capture");
        window.find("add-image");
        let status = window.find("status-bar").bounds();
        for id in ["nav-images", "nav-tools", "sidebar-folder", "nav-settings"] {
            let entry = window.find(id).bounds();
            assert!(entry.bottom() <= status.top(), "{id}: {entry:?} {status:?}");
        }
    })
    .unwrap();
}

#[gpui::test]
fn after_capture_switches_never_turn_everything_off(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    handle
        .update(cx, |this, _, _| {
            this.output_directory = Some(std::env::temp_dir());
            this.output_profile = CaptureOutputProfile::CopyOnly;
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("after-capture-copy").checked(), Some(true));
        assert_eq!(window.find("after-capture-copy").disabled(), Some(true));
        assert_eq!(window.find("after-capture-save").checked(), Some(false));
        assert_ne!(window.find("after-capture-save").disabled(), Some(true));
    })
    .unwrap();
}

#[gpui::test]
fn status_bar_shows_the_version_and_the_title_bar_opens_the_bug_reports(cx: &mut TestAppContext) {
    use crate::ui::test::TestWindowExt;
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let version = format!("v{}", app_core::version());
        assert_eq!(window.find("app-version").label(), Some(version.as_str()));
        // The version keeps the left edge, what happens keeps the right one.
        let bar = window.find("status-bar").bounds();
        let version = window.find("app-version").bounds();
        let message = window.find("status-message").bounds();
        let folder = window.find("status-folder").bounds();
        assert!(version.left() - bar.left() < px(12.));
        assert!(message.left() > bar.center().x);
        assert!(message.right() < folder.left());
        assert!(folder.right() <= bar.right() && bar.right() - folder.right() < px(12.));
        let target = window.find("report-bug").bounds().center();
        let moved = target + gpui::point(px(2.), px(0.));
        window.pointer_move(target, None, cx);
        window.pointer_down(target, gpui::MouseButton::Left, cx);
        // The test window panics when asked to move.
        window.pointer_move(moved, Some(gpui::MouseButton::Left), cx);
        window.pointer_up(moved, gpui::MouseButton::Left, cx);
    })
    .unwrap();
    assert_eq!(cx.opened_url(), Some(app_core::issues_page()));
}

/// A page chosen at the side needs the same data as one opened directly.
#[gpui::test]
fn settings_pages_load_their_values_however_they_are_opened(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    show_settings(handle, workspace::SettingsSection::General, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        click_label("Files", window, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.settings_section, workspace::SettingsSection::Files);
            assert!(this.capture_format.is_some());
        })
        .unwrap();
}

/// Opening the settings must not move the column at the side, and nothing may be cut off.
#[gpui::test]
fn settings_keep_the_columns_of_the_main_window(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    for width in [680., 1060., 1800.] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(900.)));
        handle.update(cx, |this, _, cx| this.show_page(ControlPage::History, cx)).unwrap();
        let entry = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.find("nav-images").bounds()
            })
            .unwrap();
        show_settings(handle, workspace::SettingsSection::Shortcuts, cx);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let page = window.find("settings-page-shortcuts").bounds();
            assert_eq!(page.left(), entry.left());
            assert_eq!(page.size, entry.size);
            let keys = window.find(("capture-hotkey", 0usize)).bounds();
            let result = window.find(("capture-output-task", 0usize)).bounds();
            assert!(result.right() <= px(width));
            assert!(result.right() - page.right() < px(820.));
            for task in 1usize..4 {
                assert_eq!(window.find(("capture-hotkey", task)).bounds().left(), keys.left());
                assert_eq!(
                    window.find(("capture-output-task", task)).bounds().left(),
                    result.left()
                );
            }
        })
        .unwrap();
    }
}

#[gpui::test]
fn a_typed_number_is_saved_when_its_field_or_page_is_left(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    // High enough for the whole page: a click does not reach what is scrolled away.
    cx.simulate_window_resize(handle.into(), size(px(1060.), px(1600.)));
    let blocker =
        std::env::temp_dir().join(format!("shotlet-number-blocker-{}", std::process::id()));
    std::fs::write(&blocker, b"not a folder").unwrap();
    handle.update(cx, |this, _, _| this.output_directory = Some(blocker.clone())).unwrap();
    cx.update_window(handle.into(), |_, window, _| window.activate_window()).unwrap();
    let write = |text: &'static str, cx: &mut TestAppContext| {
        show_settings(handle, workspace::SettingsSection::Capture, cx);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("capture-delay-seconds", cx);
            window.press("secondary-a", cx);
            window.input(text, cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        handle.update(cx, |this, _, _| assert!(!this.settings_saving)).unwrap();
    };
    write("7", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press("tab", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let failed = |cx: &mut TestAppContext| {
        handle
            .update(cx, |this, _, _| {
                assert!(this.settings_status.starts_with("Capture delay unchanged:"));
                this.settings_status.clear();
            })
            .unwrap();
    };
    failed(cx);
    write("8", cx);
    handle.update(cx, |this, _, cx| this.show_page(ControlPage::History, cx)).unwrap();
    cx.run_until_parked();
    failed(cx);
    std::fs::remove_file(blocker).unwrap();
}

#[gpui::test]
fn settings_search_finds_rows_by_the_words_on_screen(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.simulate_window_resize(handle.into(), size(px(1060.), px(1600.)));
    for (words, control) in [
        ("one folder per month", "folder-template"),
        ("remove metadata", "strip-upload-metadata"),
        ("nightly", "update-nightlies"),
        // The titles of a group and of a page show everything below them.
        ("language and start", "start-with-system"),
        ("troubleshooting", "toggle-diagnostics"),
    ] {
        show_settings(handle, workspace::SettingsSection::Shortcuts, cx);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(control).is_none(), "{control}");
            click_label("Search…", window, cx);
            window.input(words, cx);
            window.render_frame(cx);
            assert!(window.try_find(control).is_some(), "{words}");
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_nightly_switch_can_be_turned_on_and_off(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    // Tall enough to show the whole page without scrolling.
    cx.simulate_window_resize(handle.into(), size(px(1060.), px(1600.)));
    show_settings(handle, workspace::SettingsSection::System, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("update-nightlies").checked(), Some(false));
        window.click("update-nightlies", cx);
        window.render_frame(cx);
        assert_eq!(window.find("update-nightlies").checked(), Some(true));
        window.click("update-nightlies", cx);
        window.render_frame(cx);
        assert_eq!(window.find("update-nightlies").checked(), Some(false));
    })
    .unwrap();
}

#[gpui::test]
fn status_line_names_only_shortcuts_that_do_not_work(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let mut shown = |status: &str| {
        handle
            .update(cx, |this, _, cx| {
                this.hotkey_status = status.into();
                cx.notify();
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("status-message").label().unwrap().to_owned()
        })
        .unwrap()
    };
    let before = shown("");
    assert_eq!(shown("Ctrl+Shift+S: Primary display | Ctrl+Shift+R: Region"), before);
    assert_eq!(
        shown("Ctrl+Shift+S: Primary display | Region: Ctrl+Shift+R unavailable: in use"),
        "Region: Ctrl+Shift+R unavailable: in use"
    );
}

/// On Windows the title bar around the button is a drag area that swallows clicks.
#[gpui::test]
fn title_bar_search_takes_the_click_instead_of_moving_the_window(cx: &mut TestAppContext) {
    use crate::ui::WindowExt as _;
    use crate::ui::test::TestWindowExt;
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let target = window.find("search-commands").bounds().center();
        // In the middle of the window, not of what the window buttons leave free.
        assert!((target.x - window.viewport_size().width / 2.).abs() <= px(1.), "{target:?}");
        let moved = target + gpui::point(px(2.), px(0.));
        window.pointer_move(target, None, cx);
        window.pointer_down(target, gpui::MouseButton::Left, cx);
        // The test window panics when asked to move.
        window.pointer_move(moved, Some(gpui::MouseButton::Left), cx);
        window.pointer_up(moved, gpui::MouseButton::Left, cx);
        assert!(window.has_active_dialog(cx));
    })
    .unwrap();
}

#[gpui::test]
fn sidebar_menus_follow_the_pointer(cx: &mut TestAppContext) {
    use crate::ui::WindowExt as _;
    use crate::ui::test::TestWindowExt;
    use std::time::Duration;
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    let go = |cx: &mut TestAppContext, to: gpui::Point<gpui::Pixels>, wait: u64| {
        cx.update_window(window, |_, window, cx| window.pointer_move(to, None, cx))
            .unwrap();
        cx.executor().advance_clock(Duration::from_millis(wait));
        cx.run_until_parked();
    };
    let entry = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().center()
        })
        .unwrap()
    };
    let item = |cx: &mut TestAppContext, label: &str| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find_by_label(label)
                .map(|item| item.bounds().center())
        })
        .unwrap()
    };
    let click = |cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>| {
        cx.update_window(window, |_, window, cx| {
            window.pointer_down(at, gpui::MouseButton::Left, cx);
            window.pointer_up(at, gpui::MouseButton::Left, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    const UPLOAD: &str = "Upload clipboard";
    const TOOLS: &str = "Edit image from clipboard";
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let (upload, tools) = (entry(cx, "nav-upload"), entry(cx, "nav-tools"));
    let outside = gpui::point(px(800.), px(500.));

    // Crossing an entry opens nothing, resting on it does, the next entry takes over.
    go(cx, upload, 50);
    go(cx, outside, 1000);
    assert!(item(cx, UPLOAD).is_none());
    go(cx, upload, 200);
    assert!(item(cx, UPLOAD).is_some());
    go(cx, tools, 200);
    assert!(item(cx, UPLOAD).is_none());
    let inside = item(cx, TOOLS).unwrap();

    // The menu stays while the pointer is in it, and goes once it has left.
    go(cx, inside, 2000);
    assert!(item(cx, TOOLS).is_some());
    go(cx, outside, 100);
    assert!(item(cx, TOOLS).is_some());
    go(cx, outside, 400);
    assert!(item(cx, TOOLS).is_none());
    handle
        .update(cx, |this, window, _| {
            assert!(this.focus_handle.is_focused(window), "shortcuts must keep working");
        })
        .unwrap();

    // A click right after hovering keeps the menu, the next click closes it.
    go(cx, tools, 200);
    click(cx, tools);
    assert!(item(cx, TOOLS).is_some());
    go(cx, outside, 1000);
    assert!(item(cx, TOOLS).is_some());
    go(cx, tools, 0);
    click(cx, tools);
    assert!(item(cx, TOOLS).is_none());

    // Escape closes it for good, although the pointer still rests on the entry.
    go(cx, outside, 1000);
    go(cx, tools, 200);
    cx.update_window(window, |_, window, cx| window.press("escape", cx))
        .unwrap();
    go(cx, tools + gpui::point(px(1.), px(0.)), 1000);
    assert!(item(cx, TOOLS).is_none());

    // The search closes an open menu and gives focus back to the window afterwards.
    go(cx, outside, 1000);
    go(cx, upload, 200);
    assert!(item(cx, UPLOAD).is_some());
    cx.update_window(window, |_, window, cx| window.press(&shortcut("k"), cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
    })
    .unwrap();
    handle
        .update(cx, |this, _, _| assert!(this.flyouts_closed()))
        .unwrap();
}

#[gpui::test]
fn command_search_runs_the_chosen_command_and_closes(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("k"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.input("sxcu", cx);
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("k"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.input("hotkeys", cx);
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| {
            assert_eq!(this.page, ControlPage::Settings);
            assert_eq!(this.settings_section, workspace::SettingsSection::Shortcuts);
        })
        .unwrap();
}

#[gpui::test]
fn shortcuts_keep_working_when_the_focused_grid_disappears(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("1"), cx)
    })
    .unwrap();
    cx.run_until_parked();
    handle
        .update(cx, |this, _, _| this.history_entries = library_entries(1))
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("history-entry-100", cx);
    })
    .unwrap();
    handle
        .update(cx, |this, _, cx| {
            this.history_entries.clear();
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(&shortcut("3"), cx)
    })
    .unwrap();
    cx.update(|cx| assert_eq!(handle.read(cx).unwrap().page, ControlPage::Sources));
}

/// A 192 × 108 frozen display, so one source pixel covers ten window pixels.
fn frozen_display(cx: &App, folder: &std::path::Path) -> CapturedImage {
    let (width, height) = (192, 108);
    CapturedImage {
        desktop_layout: None,
        display_id: u64::from(cx.primary_display().unwrap().id()).to_string(),
        window_id: None,
        width,
        height,
        pixels: Arc::new(image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([x as u8, y as u8, 7, 255])
        })),
        png_path: folder.join("selection.png"),
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: Some(app_core::DisplayGeometry {
            x: 0,
            y: 0,
            width,
            height,
            scale_factor: 1.,
            rotation: 0.,
            mac_coordinates: {
                #[cfg(target_os = "macos")]
                {
                    // A Mac display is only valid with coordinates for its own ID.
                    let mut mac = mac_geometry_fixture(width, height, 0, 0, 1.);
                    mac.display_id = u64::from(cx.primary_display().unwrap().id()) as u32;
                    Some(mac)
                }
                #[cfg(not(target_os = "macos"))]
                {
                    None
                }
            },
        }),
    }
}

struct Selection {
    control: WindowHandle<CaptureWorkspace>,
    overlay: WindowHandle<Overlay>,
    folder: PathBuf,
}

impl Selection {
    /// Save only: these tests must never touch the real clipboard.
    fn open(name: &str, setup: SelectionSetup, cx: &mut TestAppContext) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "shotlet-selection-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        cx.update(redaction_editor::bind_keys);
        let control = open_workspace(cx);
        let overlay = control
            .update(cx, |this, _, cx| {
                this.output_directory = Some(folder.clone());
                this.history_database = Some(folder.join("history.sqlite3"));
                let shot = frozen_display(cx, &folder);
                let renders = HashMap::from([(shot.png_path.clone(), render_frame(&shot))]);
                let setup = SelectionSetup {
                    profile: if setup.profile == CaptureOutputProfile::AnnotateFirst {
                        setup.profile
                    } else {
                        CaptureOutputProfile::SaveOnly
                    },
                    ..setup
                };
                this.show_overlays(OverlayMode::Fullscreen, &[shot], &renders, setup, cx);
                assert!(this.preview_active);
                this.overlays[0]
            })
            .unwrap();
        cx.run_until_parked();
        let selection = Self {
            control,
            overlay,
            folder,
        };
        selection.editor(cx, |editor, _| assert!(editor.leads()));
        selection
    }

    fn editor<R>(
        &self,
        cx: &mut TestAppContext,
        read: impl FnOnce(&mut RedactionEditor, &mut Context<RedactionEditor>) -> R,
    ) -> R {
        self.overlay
            .update(cx, |overlay, _, cx| {
                overlay.editor.clone().unwrap().update(cx, read)
            })
            .unwrap()
    }

    fn key(&self, cx: &mut TestAppContext, key: &str) {
        cx.update_window(self.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn drag(
        &self,
        cx: &mut TestAppContext,
        from: [f32; 2],
        to: [f32; 2],
        modifiers: gpui::Modifiers,
    ) {
        self.drag_after(cx, std::time::Duration::ZERO, from, to, modifiers);
    }

    fn drag_after(
        &self,
        cx: &mut TestAppContext,
        held: std::time::Duration,
        from: [f32; 2],
        to: [f32; 2],
        modifiers: gpui::Modifiers,
    ) {
        use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
        cx.update_window(self.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            let scale = f32::from(window.viewport_size().width) / 192.;
            let at = |source: [f32; 2]| point(px(source[0] * scale), px(source[1] * scale));
            let moved = |position, pressed_button| {
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button,
                    modifiers,
                })
            };
            window.dispatch_event(moved(at(from), None), cx);
            window.render_frame(cx);
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: at(from),
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            window.render_frame(cx);
            std::thread::sleep(held);
            window.dispatch_event(moved(at(to), Some(MouseButton::Left)), cx);
            window.render_frame(cx);
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: at(to),
                    modifiers,
                    click_count: 1,
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
    }

    // The test platform has one display; a second overlay window stands in for another one.
    fn second_display(&self, cx: &mut TestAppContext, x: i32) -> WindowHandle<Overlay> {
        self.control
        .update(cx, |this, _, cx| {
            let generation = (this.capture_generation, this.topology_generation);
            let owner = cx.entity().downgrade();
            let display = cx.primary_display().unwrap();
            let mut shot = frozen_display(cx, &self.folder);
            shot.display_geometry.as_mut().unwrap().x = x;
            let handle = cx
                .open_kit_window(
                    overlay_options(OverlayMode::Fullscreen, display.id(), display.bounds()),
                    |window, cx| {
                        cx.new(|cx| {
                            let mut overlay = Overlay::new(
                                display.id(),
                                display.bounds(),
                                OverlayMode::Fullscreen,
                                generation,
                                owner,
                                window,
                                cx,
                            );
                            let render = render_frame(&shot);
                            overlay.present(
                                shot,
                                render,
                                &SelectionSetup::default(),
                                false,
                                window,
                                cx,
                            );
                            overlay
                        })
                    },
                )
                .unwrap();
            this.overlays.push(handle);
            handle
        })
        .unwrap()
    }

    fn right_click(&self, cx: &mut TestAppContext, at: [f32; 2]) {
        self.right_button(cx, at, true);
        self.right_button(cx, at, false);
    }

    fn right_button(&self, cx: &mut TestAppContext, at: [f32; 2], down: bool) {
        cx.update_window(self.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            let scale = f32::from(window.viewport_size().width) / 192.;
            let position = point(px(at[0] * scale), px(at[1] * scale));
            let (button, modifiers) = (gpui::MouseButton::Right, Default::default());
            let event = if down {
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                })
            } else {
                gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                    button,
                    position,
                    modifiers,
                    click_count: 1,
                })
            };
            window.dispatch_event(event, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn is_open(&self, cx: &mut TestAppContext) -> bool {
        self.control
            .update(cx, |this, _, _| this.preview_active)
            .unwrap()
    }

    /// The finished image, after checking that nothing of the session is left.
    fn saved(self, cx: &mut TestAppContext) -> image::RgbaImage {
        cx.run_until_parked();
        let path = self
            .control
            .update(cx, |this, _, cx| {
                assert!(!this.preview_active && !this.saving && !this.capturing);
                assert!(this.editor.is_none());
                assert_eq!(this.live_overlay_count(cx), 0);
                assert_eq!(this.clipboard_status, "Clipboard unchanged (Save only)", "{}", this.capture_status);
                this.last_saved.clone().expect("selection was saved")
            })
            .unwrap();
        let image = image::open(path).unwrap().into_rgba8();
        std::fs::remove_dir_all(self.folder).unwrap();
        image
    }
}

#[gpui::test]
fn region_finishes_on_release(cx: &mut TestAppContext) {
    let none = gpui::Modifiers::default();
    let selection = Selection::open("instant", SelectionSetup::default(), cx);
    cx.update_window(selection.overlay.into(), |_, window, cx| {
        window.render_frame(cx);
        window.find("tool-crop");
        window.find("tool-pen");
        window.find("redaction-undo");
    })
    .unwrap();
    let control = selection.control;
    selection.drag(cx, [20., 30.], [120., 80.], none);
    let image = selection.saved(cx);
    assert_eq!(image.dimensions(), (100, 50));
    assert_eq!(image.get_pixel(0, 0).0, [20, 30, 7, 255]);
    control
        .update(cx, |this, _, _| assert!(this.last_region.is_some()))
        .unwrap();
}

#[gpui::test]
fn choosing_the_area_after_drawing_runs_the_configured_action(cx: &mut TestAppContext) {
    let none = gpui::Modifiers::default();
    let selection = Selection::open("drawn", SelectionSetup::default(), cx);
    selection.key(cx, "x");
    selection.drag(cx, [30., 40.], [40., 50.], none);
    assert!(selection.is_open(cx), "a drawing alone finishes nothing");
    selection.key(cx, "c");
    selection.drag(cx, [20., 30.], [120., 80.], none);
    let image = selection.saved(cx);
    assert_eq!(image.dimensions(), (100, 50));
    assert_eq!(image.get_pixel(0, 0).0, [20, 30, 7, 255]);
    assert_eq!(image.get_pixel(35 - 20, 45 - 30).0, [0, 0, 0, 255]);
}

#[gpui::test]
fn drawing_works_before_and_after_the_region_which_stays_adjustable(cx: &mut TestAppContext) {
    let none = gpui::Modifiers::default();
    let keep = cx.update(|cx| gpui::Modifiers::secondary_key(cx));
    let selection = Selection::open("annotate", SelectionSetup::default(), cx);
    selection.key(cx, "x");
    selection.drag(cx, [30., 40.], [40., 50.], none);
    selection.key(cx, "c");
    selection.drag(cx, [20., 30.], [120., 80.], keep);
    assert!(selection.is_open(cx), "Ctrl keeps the selection open");
    selection.key(cx, "x");
    selection.drag(cx, [60., 60.], [70., 70.], none);
    selection.key(cx, "c");
    // Move the area, then pull its right edge.
    selection.drag(cx, [100., 40.], [105., 42.], none);
    selection.drag(cx, [125., 57.], [135., 57.], none);
    selection.key(cx, "enter");
    let image = selection.saved(cx);
    assert_eq!(image.dimensions(), (110, 50));
    // The area starts at 25, 32 now; both marks kept their place on the display.
    assert_eq!(image.get_pixel(0, 0).0, [25, 32, 7, 255]);
    assert_eq!(image.get_pixel(35 - 25, 45 - 32).0, [0, 0, 0, 255]);
    assert_eq!(image.get_pixel(65 - 25, 65 - 32).0, [0, 0, 0, 255]);
    assert_eq!(image.get_pixel(50 - 25, 65 - 32).0, [50, 65, 7, 255]);
}

#[gpui::test]
fn enlarged_details_and_inserted_images_are_exported(cx: &mut TestAppContext) {
    let none = gpui::Modifiers::default();
    let selection = Selection::open("callouts", SelectionSetup::default(), cx);
    selection.key(cx, "u");
    selection.drag(cx, [20., 90.], [60., 70.], none);
    let tip = selection.editor(cx, |editor, _| editor.writes_balloon());
    assert_eq!(tip, Some([20, 90]), "the text entry opens for the balloon");
    selection.key(cx, "escape");
    assert!(selection.is_open(cx), "Esc closes the entry only");
    // 20 x 20 pixels, shown again as 40 x 40 around the same center.
    selection.key(cx, "m");
    selection.drag(cx, [40., 40.], [60., 60.], none);
    let red = image::RgbaImage::from_pixel(20, 10, image::Rgba([255, 0, 0, 255]));
    selection.editor(cx, |editor, cx| editor.insert_for_test(red, cx));
    assert_eq!(selection.editor(cx, |editor, _| editor.contents().0), 2);
    selection.key(cx, "c");
    selection.key(cx, "space");
    let image = selection.saved(cx);
    assert_eq!(image.dimensions(), (192, 108));
    assert_eq!(image.get_pixel(96, 54).0, [255, 0, 0, 255], "in the middle");
    assert_eq!(image.get_pixel(86, 54).0, [255, 0, 0, 255]);
    assert_eq!(image.get_pixel(85, 54).0, [85, 54, 7, 255], "at its own size");
    let [x, y, ..] = image.get_pixel(35, 40).0;
    assert!(x.abs_diff(42) <= 1 && y.abs_diff(45) <= 1, "{x} {y}");
}

#[gpui::test]
fn a_cut_leaves_out_its_strip_only_in_the_finished_picture(cx: &mut TestAppContext) {
    let none = gpui::Modifiers::default();
    let keep = cx.update(|cx| gpui::Modifiers::secondary_key(cx));
    let selection = Selection::open("cut", SelectionSetup::default(), cx);
    selection.drag(cx, [20., 10.], [120., 90.], keep);
    selection.key(cx, "o");
    // More down than sideways: rows 40 to 60 go, over the whole width.
    selection.drag(cx, [50., 40.], [55., 60.], none);
    selection.key(cx, "enter");
    let image = selection.saved(cx);
    assert_eq!(image.dimensions(), (100, 60));
    assert_eq!(image.get_pixel(0, 29).0, [20, 39, 7, 255]);
    assert_eq!(image.get_pixel(99, 30).0, [119, 60, 7, 255]);
}

#[gpui::test]
fn ctrl_and_annotate_first_keep_the_selection_open(cx: &mut TestAppContext) {
    for annotate in [false, true] {
        let setup = SelectionSetup {
            profile: if annotate {
                CaptureOutputProfile::AnnotateFirst
            } else {
                CaptureOutputProfile::SaveOnly
            },
            ..Default::default()
        };
        let selection = Selection::open(if annotate { "annotate-first" } else { "ctrl" }, setup, cx);
        let modifiers = if annotate {
            gpui::Modifiers::default()
        } else {
            cx.update(|cx| gpui::Modifiers::secondary_key(cx))
        };
        selection.drag(cx, [20., 30.], [120., 80.], modifiers);
        assert!(selection.is_open(cx));
        cx.update_window(selection.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("export-save-only", cx);
        })
        .unwrap();
        assert_eq!(selection.saved(cx).dimensions(), (100, 50));
    }
}

#[gpui::test]
fn enter_takes_the_outlined_window_and_space_the_whole_display(cx: &mut TestAppContext) {
    for (key, expected) in [("enter", (60, 40)), ("space", (192, 108))] {
        let selection = Selection::open(key, SelectionSetup::default(), cx);
        selection.editor(cx, |editor, cx| {
            editor.set_pick_targets(
                &[WindowInfo {
                    id: "1".into(),
                    pid: 1,
                    title: "Report".into(),
                    app_name: "Writer".into(),
                    x: 50,
                    y: 40,
                    width: 60,
                    height: 40,
                    is_minimized: false,
                }],
                None,
                cx,
            )
        });
        // Nothing is outlined before the pointer is over the image.
        cx.update_window(selection.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            let scale = f32::from(window.viewport_size().width) / 192.;
            window.dispatch_event(
                gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                    position: point(px(70. * scale), px(60. * scale)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        selection.key(cx, key);
        assert_eq!(selection.saved(cx).dimensions(), expected, "{key}");
    }
}

#[gpui::test]
fn a_click_right_after_opening_takes_the_listed_menu(cx: &mut TestAppContext) {
    let mut selection = Selection::open("first-click", SelectionSetup::default(), cx);
    selection.overlay = selection
        .control
        .update(cx, |this, _, cx| {
            this.cancel_overlays(cx);
            let shot = frozen_display(cx, &selection.folder);
            let renders = HashMap::from([(shot.png_path.clone(), render_frame(&shot))]);
            this.begin_capturing(cx);
            this.finish_capture_work(
                CaptureCompletion {
                    result: Ok((vec![shot], renders)),
                    // Menus have no title.
                    outlines: Some(vec![WindowInfo {
                        id: "1".into(),
                        pid: 1,
                        title: String::new(),
                        app_name: String::new(),
                        x: 50,
                        y: 40,
                        width: 60,
                        height: 40,
                        is_minimized: false,
                    }]),
                    preview: true,
                    profile: CaptureOutputProfile::SaveOnly,
                    preset_region: None,
                    repeating_region: false,
                },
                cx,
            );
            assert!(this.pick_targets_cancel.is_none(), "nothing is listed a second time");
            *this.overlays.iter().find(|handle| handle.read(cx).is_ok_and(|o| o.active)).unwrap()
        })
        .unwrap();
    selection.drag(cx, [70., 60.], [70., 60.], Default::default());
    assert_eq!(selection.saved(cx).dimensions(), (60, 40));
}

#[gpui::test]
fn a_click_that_slips_takes_the_whole_display(cx: &mut TestAppContext) {
    let selection = Selection::open("slip", SelectionSetup::default(), cx);
    let scale = cx
        .update_window(selection.overlay.into(), |_, window, _| {
            f32::from(window.viewport_size().width) / 192.
        })
        .unwrap();
    let to = [70. + 13. / scale, 60. + 7. / scale];
    selection.drag(cx, [70., 60.], to, Default::default());
    assert_eq!(selection.saved(cx).dimensions(), (192, 108));
}

#[gpui::test]
fn a_small_area_drawn_on_purpose_is_taken_at_once(cx: &mut TestAppContext) {
    let selection = Selection::open("small", SelectionSetup::default(), cx);
    let scale = cx
        .update_window(selection.overlay.into(), |_, window, _| {
            f32::from(window.viewport_size().width) / 192.
        })
        .unwrap();
    let to = [70. + 13. / scale, 60. + 7. / scale];
    let held = std::time::Duration::from_millis(420);
    selection.drag_after(cx, held, [70., 60.], to, Default::default());
    assert!(selection.saved(cx).width() < 24);
}

#[gpui::test]
fn right_click_removes_mark_then_area_then_cancels(cx: &mut TestAppContext) {
    let none = gpui::Modifiers::default();
    let selection = Selection::open("right", SelectionSetup::default(), cx);
    selection.key(cx, "x");
    selection.drag(cx, [30., 40.], [40., 50.], none);
    selection.key(cx, "c");
    let keep = cx.update(|cx| gpui::Modifiers::secondary_key(cx));
    selection.drag(cx, [20., 30.], [120., 80.], keep);
    selection.right_click(cx, [35., 45.]);
    let area = app_core::PixelRegion {
        x: 20,
        y: 30,
        width: 100,
        height: 50,
    };
    assert_eq!(selection.editor(cx, |editor, _| editor.contents()), (0, Some(area)));
    selection.right_click(cx, [35., 45.]);
    assert_eq!(selection.editor(cx, |editor, _| editor.contents()), (0, None));
    // Closing before the release would hand the release to the program below.
    selection.right_button(cx, [35., 45.], true);
    assert!(selection.is_open(cx));
    selection.right_button(cx, [35., 45.], false);
    assert!(!selection.is_open(cx));
    selection
        .control
        .update(cx, |this, _, _| {
            assert!(this.last_saved.is_none() && this.last_capture.is_none())
        })
        .unwrap();
    std::fs::remove_dir_all(selection.folder).unwrap();
}

#[gpui::test]
fn typing_a_label_works_inside_the_overlay_and_escape_leaves_only_the_label(
    cx: &mut TestAppContext,
) {
    let selection = Selection::open("label", SelectionSetup::default(), cx);
    selection.key(cx, "t");
    let place = |cx: &mut TestAppContext| {
        selection.drag(cx, [60., 60.], [60., 60.], Default::default());
        cx.update_window(selection.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            window.input("Hello", cx);
            assert_eq!(window.find("caption-input").value(), Some("Hello"));
        })
        .unwrap();
    };
    place(cx);
    // The test platform cannot rasterize; reaching that error proves Enter found the editor.
    selection.key(cx, "enter");
    selection.editor(cx, |editor, _| {
        assert_eq!(
            editor.notice().as_deref(),
            Some("Native text renderer is unavailable")
        )
    });
    selection.key(cx, "escape");
    selection.editor(cx, |editor, _| assert!(editor.notice().is_none()));
    assert!(selection.is_open(cx));
    cx.update_window(selection.overlay.into(), |_, window, cx| {
        window.dispatch_action(Box::new(CloseOverlay), cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!selection.is_open(cx));
    std::fs::remove_dir_all(selection.folder).unwrap();
}

#[gpui::test]
fn known_area_opens_preselected_and_a_stale_one_is_refused(cx: &mut TestAppContext) {
    let area = app_core::PixelRegion {
        x: 10,
        y: 20,
        width: 80,
        height: 40,
    };
    let display = cx.update(|cx| u64::from(cx.primary_display().unwrap().id()).to_string());
    let setup = SelectionSetup {
        area: Some((display, area)),
        ..Default::default()
    };
    let selection = Selection::open("known", setup, cx);
    assert_eq!(selection.editor(cx, |editor, _| editor.contents()), (0, Some(area)));
    let (control, folder) = (selection.control, selection.folder.clone());
    selection.key(cx, "enter");
    assert_eq!(selection.saved(cx).dimensions(), (80, 40));

    control
        .update(cx, |this, _, cx| {
            let shot = frozen_display(cx, &folder);
            let region = app_core::RememberedRegion::from_snapshot(&shot, area).unwrap();
            this.set_last_region(Some(region.clone()));
            let mut changed = shot;
            changed.display_geometry.as_mut().unwrap().scale_factor = 1.5;
            let renders = HashMap::from([(changed.png_path.clone(), render_frame(&changed))]);
            this.begin_capturing(cx);
            this.finish_capture_work(
                CaptureCompletion {
                    outlines: None,
                    result: Ok((vec![changed], renders)),
                    preview: true,
                    profile: CaptureOutputProfile::SaveOnly,
                    preset_region: Some(region),
                    repeating_region: true,
                },
                cx,
            );
            assert!(!this.preview_active && this.last_region.is_none());
            assert!(this.capture_status.starts_with("capture failed"));
        })
        .unwrap();
}

#[gpui::test]
fn captured_window_follows_the_configured_action(cx: &mut TestAppContext) {
    let selection = Selection::open("window", SelectionSetup::default(), cx);
    let control = selection.control;
    let (shot, render) = control
        .update(cx, |this, _, cx| {
            this.cancel_overlays(cx);
            let mut shot = frozen_display(cx, &selection.folder);
            shot.window_id = Some("42".into());
            shot.display_geometry = None;
            let render = render_frame(&shot);
            this.finish_quick_capture(
                vec![shot.clone()],
                render.clone(),
                CaptureOutputProfile::SaveOnly,
                cx,
            );
            assert!(this.editor.is_none(), "a configured action asks nothing");
            (shot, render)
        })
        .unwrap();
    cx.run_until_parked();
    let editor = control
        .update(cx, |this, _, cx| {
            assert!(this.last_region.is_none());
            assert_eq!(this.clipboard_status, "Clipboard unchanged (Save only)");
            let path = this.last_saved.take().expect("window was saved");
            assert_eq!(image::image_dimensions(path).unwrap(), (192, 108));
            this.last_capture = None;
            this.finish_quick_capture(vec![shot], render, CaptureOutputProfile::AnnotateFirst, cx);
            assert!(this.last_capture.is_none(), "nothing is output before the user decides");
            this.editor.unwrap()
        })
        .unwrap();
    cx.update_window(editor.into(), |_, window, cx| {
        window.render_frame(cx);
        window.find("tool-arrow");
        assert_ne!(window.find("export-copy-only").disabled(), Some(true));
    })
    .unwrap();
    std::fs::remove_dir_all(selection.folder).unwrap();
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn a_normal_selection_reaches_over_the_next_display(cx: &mut TestAppContext) {
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    let selection = Selection::open("spanning", SelectionSetup::default(), cx);
    let second = selection.second_display(cx, 192);
    let send = |cx: &mut TestAppContext, at: [f32; 2], event: &dyn Fn(gpui::Point<Pixels>) -> PlatformInput| {
        cx.update_window(selection.overlay.into(), |_, window, cx| {
            window.render_frame(cx);
            let scale = f32::from(window.viewport_size().width) / 192.;
            window.dispatch_event(event(point(px(at[0] * scale), px(at[1] * scale))), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let moved = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Default::default(),
        })
    };
    let shown = |cx: &mut TestAppContext| {
        second
            .update(cx, |overlay, _, cx| overlay.editor.as_ref().unwrap().read(cx).reached())
            .unwrap()
    };
    send(cx, [150., 20.], &|position| {
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        })
    });
    send(cx, [232., 60.], &moved);
    let part = |width, height| {
        Some(app_core::PixelRegion { x: 0, y: 20, width, height })
    };
    assert_eq!(shown(cx), part(40, 40));
    send(cx, [180., 60.], &moved);
    assert_eq!(shown(cx), None, "back on its own display");
    send(cx, [222., 50.], &moved);
    assert_eq!(shown(cx), part(30, 30));
    send(cx, [222., 50.], &|position| {
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Default::default(),
            click_count: 1,
        })
    });
    let image = selection.saved(cx);
    assert_eq!(image.dimensions(), (72, 30));
    assert_eq!(image.get_pixel(0, 0).0, [150, 20, 7, 255]);
    assert_eq!(image.get_pixel(41, 29).0, [191, 49, 7, 255]);
    assert_eq!(image.get_pixel(42, 0).0, [0, 20, 7, 255], "the next display starts here");
}

#[gpui::test]
fn tools_follow_the_pointer_until_one_display_is_being_edited(cx: &mut TestAppContext) {
    let selection = Selection::open("displays", SelectionSetup::default(), cx);
    let second = selection.second_display(cx, 0);
    let enter = |cx: &mut TestAppContext, window: WindowHandle<Overlay>, x: f32| {
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_event(
                gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                    position: point(px(x), px(600.)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
    };
    let tools = |cx: &mut TestAppContext| {
        [selection.overlay, second].map(|handle| {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.try_find("tool-pen").is_some()
            })
            .unwrap()
        })
    };
    assert_eq!(tools(cx), [true, false]);
    selection.key(cx, "x");
    enter(cx, second, 700.);
    assert_eq!(tools(cx), [false, true], "an unused display gives the tools away");
    enter(cx, selection.overlay, 700.);
    assert_eq!(tools(cx), [true, false]);
    // The chosen tool came back with them.
    selection.drag(cx, [30., 40.], [40., 50.], Default::default());
    assert_eq!(selection.editor(cx, |editor, _| editor.contents()), (1, None));
    enter(cx, second, 710.);
    assert_eq!(tools(cx), [true, false], "a drawing holds its display");
    second
        .update(cx, |overlay, _, cx| {
            assert!(overlay.editor.as_ref().unwrap().read(cx).elsewhere)
        })
        .unwrap();
    cx.update_window(second.into(), |_, window, cx| {
        window.dispatch_action(Box::new(CloseOverlay), cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!selection.is_open(cx));
    std::fs::remove_dir_all(selection.folder).unwrap();
}

#[gpui::test]
fn pointing_at_one_part_leaves_the_others_as_drawn(cx: &mut TestAppContext) {
    let handle = open_workspace(cx);
    let window: AnyWindowHandle = handle.into();
    let entries = cx
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            ["nav-settings", "nav-images"].map(|id| window.find(id).bounds().center())
        })
        .unwrap();
    cx.run_until_parked();
    // How often the column, the tiles and the page were drawn.
    let drawn = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
        handle
            .update(cx, |this, _, cx| {
                let parts = this.parts.as_ref().unwrap();
                [&parts.nav, &parts.tiles, &parts.page].map(|part| part.read(cx).drawn)
            })
            .unwrap()
    };
    let before = drawn(cx);
    for position in entries {
        cx.update_window(window, |_, window, cx| {
            let event = gpui::MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Default::default(),
            };
            window.dispatch_event(gpui::PlatformInput::MouseMove(event), cx);
        })
        .unwrap();
        drawn(cx);
    }
    let after = drawn(cx);
    assert!(after[0] > before[0]);
    assert_eq!(after[1..], before[1..]);
    // A change of the app reaches every part.
    handle.update(cx, |_, _, cx| cx.notify()).unwrap();
    cx.run_until_parked();
    let changed = drawn(cx);
    assert!((0..3).all(|part| changed[part] > after[part]), "{after:?} {changed:?}");
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn the_recording_page_asks_once_what_this_computer_can(cx: &mut TestAppContext) {
    use crate::screen_jobs::H265;
    let window = open_workspace(cx);
    window
        .update(cx, |app, _, cx| {
            assert!(app.h265 == H265::Unknown, "nothing runs before");
            app.show_settings(crate::workspace::SettingsSection::Recording, cx);
        })
        .unwrap();
    let any: AnyWindowHandle = window.into();
    // The row lies further down; nothing is asked before it is seen.
    cx.simulate_window_resize(any, size(px(1060.), px(1600.)));
    for _ in 0..3 {
        any.update(cx, |_, window, cx| window.render_frame(cx)).unwrap();
        cx.run_until_parked();
    }
    window
        .update(cx, |app, _, _| {
            // Tests have no process to ask, which counts as a no.
            assert!(app.h265 == H265::Known(false));
            assert!(!app.preferences.recording.h265);
        })
        .unwrap();
}
