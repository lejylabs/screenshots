//! Own-window pictures of every page with synthetic data; no capture, clipboard or settings writes.
use super::*;
use crate::ui::test::TestWindowExt;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{path::Path, time::Duration};

async fn pause(cx: &mut gpui::AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

async fn snapshot(
    handle: AnyWindowHandle,
    root: &Path,
    name: String,
    cx: &mut gpui::AsyncApp,
) -> Result<(), String> {
    handle
        .update(cx, |_, window, _| window.refresh())
        .map_err(|e| e.to_string())?;
    pause(cx, 180).await;
    let id = handle
        .update(cx, |_, window, _| {
            match HasWindowHandle::window_handle(window).unwrap().as_raw() {
                RawWindowHandle::Win32(handle) => handle.hwnd.get().to_string(),
                _ => unreachable!(),
            }
        })
        .map_err(|e| e.to_string())?;
    let root = root.to_path_buf();
    cx.background_executor()
        .spawn(async move { crate::tests::save_ui_probe_window(&root, &name, &id) })
        .await
}

fn synthetic(index: u32, width: u32, height: u32) -> image::RgbaImage {
    let accents = [
        [79, 110, 247],
        [16, 160, 120],
        [230, 120, 40],
        [190, 70, 160],
    ];
    let accent = accents[index as usize % accents.len()];
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (u, v) = (x * 1280 / width, y * 720 / height);
        let color = if v < 64 {
            accent
        } else if u < 220 {
            [238, 241, 246]
        } else if u > 270 && u < 1200 && v > 110 && v < 260 {
            accent.map(|c: i32| (c + 3 * 255) / 4)
        } else if u > 270 && u < 1200 && v > 300 && v % 60 < 14 && u < 700 + (v * 7) % 500 {
            [205, 212, 224]
        } else {
            [252, 253, 255]
        };
        image::Rgba([color[0] as u8, color[1] as u8, color[2] as u8, 255])
    })
}

/// The folder with sample pictures for the images in the guide and on the website, see
/// website/README.md.
pub(super) fn samples() -> Option<PathBuf> {
    std::env::var_os("UI_GALLERY_PICTURES").map(PathBuf::from)
}

/// Program and window of the sample pictures.
const SHOWN: [(&str, &str); 11] = [
    ("Energy", "Power at home"),
    ("Recipes", "Tomato tart"),
    ("Notes", "Garden"),
    ("Calendar", "This week"),
    ("Photos", "Morning"),
    ("Trains", "Next train"),
    ("Editor", "places.rs"),
    ("Colors", "Palette"),
    ("Reading", "A year of reading"),
    ("", ""),
    ("Maps", "Trail map"),
];

/// The sample picture `<index>.png`; without samples the plain one above.
fn sample(index: u32, width: u32, height: u32) -> image::RgbaImage {
    match samples() {
        Some(folder) => image::open(folder.join(format!("{index}.png")))
            .unwrap()
            .into_rgba8(),
        None => synthetic(index, width, height),
    }
}

/// Overlay and frozen editor in ordinary windows; never covers the desktop.
async fn direct_pictures(
    shot: &CapturedImage,
    workspace: WindowHandle<CaptureWorkspace>,
    root: &Path,
    prefix: &str,
    cx: &mut gpui::AsyncApp,
) -> Result<(), String> {
    let mut shot = shot.clone();
    shot.display_geometry = Some(app_core::DisplayGeometry {
        x: 0,
        y: 0,
        width: shot.width,
        height: shot.height,
        scale_factor: 1.,
        rotation: 0.,
        mac_coordinates: None,
    });
    let windows = [WindowInfo {
        id: "window".into(),
        pid: 1,
        title: "Report".into(),
        app_name: "Writer".into(),
        x: 270,
        y: 110,
        width: 930,
        height: 480,
        is_minimized: false,
    }];
    let options = |cx: &gpui::App| WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1280.), px(720.)),
            cx,
        ))),
        titlebar: None,
        ..Default::default()
    };
    let owner = workspace
        .update(cx, |_, _, cx| cx.entity().downgrade())
        .map_err(|e| e.to_string())?;
    let overlay = cx
        .update(|cx| {
            let display = cx.primary_display().unwrap().id();
            cx.open_window_sync(options(cx), |window, cx| {
                cx.new(|cx| {
                    let mut overlay = Overlay::new(
                        display,
                        Bounds::default(),
                        OverlayMode::Fullscreen,
                        (0, 0),
                        owner.clone(),
                        window,
                        cx,
                    );
                    let setup = SelectionSetup {
                        tool: Some(tools::ScreenTool::Measure),
                        ..Default::default()
                    };
                    overlay.present(shot.clone(), render_frame(&shot), &setup, false, window, cx);
                    overlay.targets = selection::window_targets(&windows, &shot, None);
                    overlay
                })
            })
        })
        .map_err(|e| e.to_string())?;
    for (name, start, pointer) in [
        ("9-overlay-window", None, (700., 330.)),
        ("9-overlay-desktop", None, (100., 400.)),
        ("9-overlay-drag", Some((330., 180.)), (1010., 520.)),
    ] {
        overlay
            .update(cx, |overlay, _, cx| {
                let pointer = point(px(pointer.0), px(pointer.1));
                overlay.pointer = Some(pointer);
                overlay.drag_start = start.map(|(x, y)| point(px(x), px(y)));
                overlay.drag_end = pointer;
                cx.notify();
            })
            .map_err(|e| e.to_string())?;
        snapshot(overlay.into(), root, format!("{prefix}-{name}.png"), cx).await?;
    }
    overlay
        .update(cx, |_, window, _| window.remove_window())
        .map_err(|e| e.to_string())?;
    let editor = cx
        .update(|cx| {
            cx.open_window_sync(options(cx), |window, cx| {
                cx.new(|cx| {
                    RedactionEditor::new(
                        shot.clone(),
                        render_frame(&shot),
                        owner.clone(),
                        EditorOrigin::Overlay(redaction_editor::OverlaySession {
                            generation: (0, 0),
                            profile: CaptureOutputProfile::default(),
                            instant: true,
                            lead: true,
                        }),
                        false,
                        window,
                        cx,
                    )
                })
            })
        })
        .map_err(|e| e.to_string())?;
    for (stage, name) in ["pick", "selected", "annotate", "text", "toolbar", "other", "waiting", "reach", "callouts", "balloon", "lens"].into_iter().enumerate() {
        editor
            .update(cx, |editor, window, cx| {
                editor.set_pick_targets(&windows, None, cx);
                editor.prepare_direct_probe(stage, window, cx);
            })
            .map_err(|e| e.to_string())?;
        snapshot(editor.into(), root, format!("{prefix}-10-frozen-{name}.png"), cx).await?;
    }
    editor
        .update(cx, |_, window, _| window.remove_window())
        .map_err(|e| e.to_string())
}

async fn ready(
    handle: WindowHandle<CaptureWorkspace>,
    cx: &mut gpui::AsyncApp,
    predicate: impl Fn(&CaptureWorkspace) -> bool,
) -> Result<(), String> {
    for _ in 0..400 {
        if handle
            .update(cx, |state, _, _| predicate(state))
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        pause(cx, 25).await;
    }
    Err("page did not settle".into())
}

#[test]
#[ignore = "opens synthetic pages and the editor, saving only its own windows to target/ui-preview"]
fn gallery() {
    let output = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-preview/gallery");
    std::fs::create_dir_all(&output).unwrap();
    let work = std::env::temp_dir().join(format!("shotlet-ui-gallery-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let database = work.join("history.sqlite3");
    let library = app_core::HistoryLibrary::new(database.clone());
    let sizes = [(1920, 1080), (900, 1200), (1280, 720), (1600, 500)];
    for index in 0..11u32 {
        let (width, height) = sizes[index as usize % sizes.len()];
        if index == 9 {
            let path = work.join("Recording 2026-12-19.gif");
            let mut gif = image::codecs::gif::GifEncoder::new(std::fs::File::create(&path).unwrap());
            for part in 0..2 {
                gif.encode_frame(image::Frame::from_parts(
                    if part == 0 { sample(index, width, height) } else { synthetic(index, width, height) },
                    0,
                    0,
                    image::Delay::from_saturating_duration(std::time::Duration::from_secs(12)),
                ))
                .unwrap();
            }
            drop(gif);
            let bytes = path.metadata().unwrap().len();
            app_core::record_saved_recording(&database, &path, width, height, bytes).unwrap();
            continue;
        }
        let path = work.join(format!("Screenshot 2026-12-{:02} 14-2{}-07.png", 10 + index, index % 10));
        sample(index, width, height).save(&path).unwrap();
        app_core::record_saved_capture(&database, &path).unwrap();
        // Published pictures show what the library knows about a capture.
        if let (Some(_), Some((app, title))) = (samples(), SHOWN.get(index as usize)) {
            app_core::record_capture_window(&library, &path, title, app).unwrap();
        }
    }
    let latest = work.join("Screenshot 2026-12-20 14-20-07.png");
    let shot = CapturedImage {
        desktop_layout: None,
        display_id: "synthetic-ui".into(),
        window_id: None,
        width: 1280,
        height: 720,
        png_path: latest.clone(),
        pixels: Arc::new(sample(10, 1280, 720)),
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
    };
    let themes: Vec<_> = match std::env::var("UI_GALLERY_THEME").as_deref() {
        Ok("all") => app_core::UiTheme::BUILT_IN.to_vec(),
        // For example "Ayu Light,Cobalt".
        Ok(names) => app_core::UiTheme::BUILT_IN
            .iter()
            .copied()
            .filter(|theme| names.split(',').any(|name| theme.label() == Some(name)))
            .collect(),
        _ => vec![app_core::UiTheme::default()],
    };
    let gallery_language = match std::env::var("UI_GALLERY_LANGUAGE").as_deref() {
        Ok("german" | "de") => Some(app_core::Language::German),
        Ok("spanish" | "es") => Some(app_core::Language::Spanish),
        Ok("french" | "fr") => Some(app_core::Language::French),
        Ok("portuguese" | "pt") => Some(app_core::Language::Portuguese),
        Ok("chinese" | "zh-Hans" | "zh") => Some(app_core::Language::SimplifiedChinese),
        Ok("hindi" | "hi") => Some(app_core::Language::Hindi),
        Ok("russian" | "ru") => Some(app_core::Language::Russian),
        Ok("indonesian" | "id") => Some(app_core::Language::Indonesian),
        Ok("bengali" | "bn") => Some(app_core::Language::Bengali),
        Ok("japanese" | "ja") => Some(app_core::Language::Japanese),
        Ok("korean" | "ko") => Some(app_core::Language::Korean),
        _ => None,
    };
    let result = Arc::new(Mutex::new(None));
    let report = result.clone();
    let folder = work.clone();
    let platform = gpui_platform::current_platform(false);
    let fonts = caption::CaptionFonts(platform.text_system());
    gpui::Application::with_platform(platform)
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            cx.set_global(fonts);
            cx.set_quit_mode(gpui::QuitMode::Explicit);
            redaction_editor::bind_keys(cx);
            if let Some(language) = gallery_language {
                language::choose(language);
            }
            let handle = cx
                .open_kit_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(1060.), px(760.)),
                            cx,
                        ))),
                        ..app_window_options("Shotlet")
                    },
                    |window, cx| {
                        let view = cx.new(|cx| CaptureWorkspace::isolated_ui(window, cx));
                        view.update(cx, |state, _| {
                            state.output_directory = Some(match samples() {
                                // Published pictures must not show who made them.
                                Some(_) => r"C:\Users\Alex\Pictures\Shotlet".into(),
                                None => folder.clone(),
                            });
                            state.history_database = Some(database.clone());
                            state.xcap_displays = (0..2)
                                .map(|index| DisplayInfo {
                                    id: format!("display-{index}"),
                                    name: ["Studio Display", "Side Monitor"][index].into(),
                                    x: index as i32 * 2560,
                                    y: 0,
                                    width: [2560, 1920][index],
                                    height: [1440, 1080][index],
                                    scale_factor: 1.,
                                    rotation: 0.,
                                    is_primary: index == 0,
                                    mac_coordinates: None,
                                })
                                .collect();
                            state.xcap_windows = [
                                ("Quarterly report - Writer", "Writer"),
                                ("Inbox - Mail", "Mail"),
                                ("Project board", "Browser"),
                                ("Terminal", "Terminal"),
                                ("A window with a really long title that has to be shortened somewhere", "Editor"),
                            ]
                            .iter()
                            .enumerate()
                            .map(|(index, (title, app))| WindowInfo {
                                id: format!("window-{index}"),
                                pid: 1,
                                title: (*title).into(),
                                app_name: (*app).into(),
                                x: 0,
                                y: 0,
                                width: 1200,
                                height: 800,
                                is_minimized: false,
                            })
                            .collect();
                            state.test_capture_capabilities = Some(app_core::CaptureCapabilities {
                                list_displays: true,
                                list_windows: true,
                                capture_display: true,
                                capture_window: true,
                                capture_region: true,
                            });
                        });
                        let focus = view.read(cx).focus_handle.clone();
                        window.focus(&focus, cx);
                        view
                    },
                )
                .unwrap();
            cx.spawn(async move |cx| {
                let checked = async {
                    let any = AnyWindowHandle::from(handle);
                    let step = |cx: &mut gpui::AsyncApp, keys: &'static str| {
                        any.update(cx, |_, window, cx| window.press(keys, cx))
                            .map_err(|e| e.to_string())
                    };
                    for appearance in themes {
                        let language_prefix = match gallery_language {
                            Some(app_core::Language::German) => "de-",
                            Some(app_core::Language::Spanish) => "es-",
                            Some(app_core::Language::French) => "fr-",
                            Some(app_core::Language::Portuguese) => "pt-",
                            Some(app_core::Language::SimplifiedChinese) => "zh-Hans-",
                            Some(app_core::Language::Hindi) => "hi-",
                            Some(app_core::Language::Russian) => "ru-",
                            Some(app_core::Language::Indonesian) => "id-",
                            Some(app_core::Language::Bengali) => "bn-",
                            Some(app_core::Language::Japanese) => "ja-",
                            Some(app_core::Language::Korean) => "ko-",
                            _ => "",
                        };
                        let prefix = format!(
                            "{language_prefix}{}",
                            appearance.label().unwrap().to_lowercase().replace(' ', "-")
                        );
                        cx.update(|cx| theme::apply(appearance, &[], cx));
                        step(cx, "ctrl-1")?;
                        handle
                            .update(cx, |state, window, cx| {
                                window.resize(size(px(1060.), px(760.)));
                                state.last_capture = None;
                                state.last_saved = None;
                                state.last_render = None;
                                state.refresh_history(None, cx);
                            })
                            .map_err(|e| e.to_string())?;
                        ready(handle, cx, |state| {
                            !state.history_loading && state.history_thumbs.len() == 11
                        })
                        .await?;
                        handle
                            .update(cx, |state, _, _| {
                                let card = |index: usize| {
                                    Some(upload_source::UploadTarget::File(
                                        state.history_entries[index].path.clone(),
                                    ))
                                };
                                if samples().is_some() {
                                    return;
                                }
                                let (failed, running) = (card(3), card(2));
                                state.card_uploads.start(failed);
                                state.card_uploads.end(Some("The server did not answer"));
                                state.card_uploads.start(running);
                                state.card_uploads.progress(app_core::UploadProgress {
                                    prepared: 42,
                                    total: 100,
                                });
                            })
                            .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-1-images.png"), cx).await?;
                        handle
                            .update(cx, |state, _, _| state.card_uploads = Default::default())
                            .map_err(|e| e.to_string())?;
                        handle
                            .update(cx, |state, _, cx| {
                                let source = workspace::StyleSource::File(state.history_entries[2].path.clone());
                                state.open_style_dialog(source, cx)
                            })
                            .map_err(|e| e.to_string())?;
                        pause(cx, 900).await;
                        snapshot(any, &output, format!("{prefix}-2-style.png"), cx).await?;
                        step(cx, "escape")?;
                        pause(cx, 300).await;
                        handle
                            .update(cx, |state, _, cx| {
                                let recording =
                                    state.history_entries.iter().find(|entry| entry.is_recording());
                                let id = recording.unwrap().id;
                                state.open_cut_dialog(id, cx)
                            })
                            .map_err(|e| e.to_string())?;
                        pause(cx, 900).await;
                        snapshot(any, &output, format!("{prefix}-2-cut.png"), cx).await?;
                        step(cx, "escape")?;
                        pause(cx, 300).await;
                        handle
                            .update(cx, |state, window, cx| window.focus(&state.grid_focus, cx))
                            .map_err(|e| e.to_string())?;
                        any.update(cx, |_, window, cx| {
                            for _ in 0..4 {
                                window.press("down", cx);
                            }
                        })
                        .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-1-images-scrolled.png"), cx).await?;
                        for (button, name) in [
                            ("more-captures", "2-menu-capture"),
                            ("nav-upload", "2-menu-upload"),
                            ("nav-tools", "2-menu-tools"),
                            ("nav-destination", "2-menu-destination"),
                            ("image-more", "2-menu-image"),
                        ] {
                            any.update(cx, |_, window, cx| window.click(button, cx))
                                .map_err(|e| e.to_string())?;
                            snapshot(any, &output, format!("{prefix}-{name}.png"), cx).await?;
                            step(cx, "escape")?;
                            pause(cx, 60).await;
                        }
                        step(cx, "ctrl-k")?;
                        snapshot(any, &output, format!("{prefix}-2-palette.png"), cx).await?;
                        step(cx, "escape")?;
                        pause(cx, 250).await;
                        handle
                            .update(cx, |state, window, cx| {
                                state.open_palette(workspace::PaletteMode::Windows, window, cx)
                            })
                            .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-2-windows.png"), cx).await?;
                        step(cx, "escape")?;
                        pause(cx, 250).await;
                        handle
                            .update(cx, |state, _, cx| {
                                state.last_capture = Some(shot.clone());
                                state.last_saved = None;
                                state.last_render = Some(render_thumbnail(&shot));
                                state.capture_status = "Ready".into();
                                state.clipboard_status = "Copied to clipboard".into();
                                state.upload_url = Some("https://images.example/i/4f2a".into());
                                state.upload_status = "Upload complete".into();
                                let revision = state.history_revision;
                                for entry in [3, 5] {
                                    let id = state.history_entries[entry].id;
                                    state.toggle_history_selection(id, revision, cx);
                                }
                                cx.notify();
                            })
                            .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-1-images-latest.png"), cx).await?;
                        handle
                            .update(cx, |state, _, cx| {
                                state.upload_url = None;
                                state.history_selected.clear();
                                state.last_capture = None;
                                state.last_render = None;
                                state.history_entries.clear();
                                cx.notify();
                            })
                            .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-1-images-empty.png"), cx).await?;
                        step(cx, "ctrl-3")?;
                        snapshot(any, &output, format!("{prefix}-3-region.png"), cx).await?;
                        step(cx, "ctrl-2")?;
                        pause(cx, 200).await;
                        handle
                            .update(cx, |state, _, cx| {
                                state.upload_history_entries = (1..4)
                                    .map(|id| app_core::UploadHistoryEntry {
                                        id,
                                        filename: format!("2026-12-1{id}_14-20-07.png").into(),
                                        origin: "https://images.example".into(),
                                        url: format!("https://images.example/i/4f2{id}").into(),
                                        created_at: format!("2026-12-1{id}T14:20:07Z").into(),
                                    })
                                    .collect();
                                cx.notify();
                            })
                            .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-4-uploads.png"), cx).await?;
                        handle
                            .update(cx, |state, _, _| {
                                let host = app_core::UploadDestination::manual(
                                    "https://images.example/upload".into(),
                                    app_core::UploadMethod::Post,
                                    "file".into(),
                                    None,
                                    false,
                                )
                                .unwrap();
                                state.upload_named = vec![
                                    app_core::NamedUploadDestination::new(
                                        "My host".into(),
                                        host.clone(),
                                    )
                                    .unwrap(),
                                ];
                                state.upload_destination = Some(host);
                                state.preferences.shortcuts = vec![
                                    app_core::CustomShortcut {
                                        keys: "Ctrl+Alt+U".into(),
                                        output: Some(CaptureOutputProfile::CopyOnly),
                                        upload: true,
                                        ..app_core::CustomShortcut::new(
                                            app_core::ShortcutAction::Region,
                                        )
                                    },
                                    app_core::CustomShortcut {
                                        keys: "Ctrl+Alt+T".into(),
                                        ..app_core::CustomShortcut::new(
                                            app_core::ShortcutAction::ScreenText,
                                        )
                                    },
                                ];
                            })
                            .map_err(|e| e.to_string())?;
                        for (section, name) in [
                            (workspace::SettingsSection::General, "general"),
                            (workspace::SettingsSection::Capture, "capture"),
                            #[cfg(target_os = "windows")]
                            (workspace::SettingsSection::Recording, "recording"),
                            (workspace::SettingsSection::Files, "files"),
                            (workspace::SettingsSection::Shortcuts, "shortcuts"),
                            (workspace::SettingsSection::Uploads, "uploads"),
                            (workspace::SettingsSection::System, "system"),
                        ] {
                            handle
                                .update(cx, |state, _, cx| state.show_settings(section, cx))
                                .map_err(|e| e.to_string())?;
                            snapshot(any, &output, format!("{prefix}-5-settings-{name}.png"), cx)
                                .await?;
                            handle
                                .update(cx, |_, window, _| {
                                    window.resize(size(px(1060.), px(1380.)))
                                })
                                .map_err(|e| e.to_string())?;
                            let name = format!("{prefix}-5-settings-{name}-long.png");
                            snapshot(any, &output, name, cx).await?;
                            handle
                                .update(cx, |_, window, _| window.resize(size(px(1060.), px(760.))))
                                .map_err(|e| e.to_string())?;
                        }
                        handle
                            .update(cx, |state, window, cx| {
                                state.show_settings(workspace::SettingsSection::General, cx);
                                state.open_theme_dialog(false, window, cx);
                            })
                            .map_err(|e| e.to_string())?;
                        pause(cx, 400).await;
                        snapshot(any, &output, format!("{prefix}-5-theme-dialog.png"), cx).await?;
                        step(cx, "escape")?;
                        pause(cx, 400).await;
                        any.update(cx, |_, window, cx| window.click("appearance", cx))
                            .map_err(|e| e.to_string())?;
                        snapshot(any, &output, format!("{prefix}-5-theme-menu.png"), cx).await?;
                        step(cx, "escape")?;
                        handle
                            .update(cx, |state, _, cx| {
                                state.show_settings(workspace::SettingsSection::Uploads, cx)
                            })
                            .map_err(|e| e.to_string())?;
                        for (kind, name) in [
                            (workspace::StorageKind::S3, "s3"),
                            (
                                workspace::StorageKind::Ftp(app_core::FtpProtocol::Ftps),
                                "ftp",
                            ),
                            (workspace::StorageKind::Cloud, "cloud"),
                        ] {
                            handle
                                .update(cx, |state, window, cx| {
                                    state.open_storage_form(Some(kind), window, cx)
                                })
                                .map_err(|e| e.to_string())?;
                            snapshot(any, &output, format!("{prefix}-5-storage-{name}.png"), cx)
                                .await?;
                        }
                        handle
                            .update(cx, |state, _, _| {
                                state.close_upload_forms();
                                state.upload_named.clear();
                                state.upload_destination = None;
                                state.last_capture = Some(shot.clone());
                                state.last_saved = Some(latest.clone());
                                state.last_render = Some(render_thumbnail(&shot));
                            })
                            .map_err(|e| e.to_string())?;
                        step(cx, "ctrl-1")?;
                        handle
                            .update(cx, |_, window, _| window.resize(size(px(680.), px(480.))))
                            .map_err(|e| e.to_string())?;
                        ready(handle, cx, |state| {
                            !state.history_loading && state.history_thumbs.len() == 11
                        })
                        .await?;
                        snapshot(any, &output, format!("{prefix}-6-compact.png"), cx).await?;
                        handle
                            .update(cx, |state, _, cx| state.open_redaction_editor(cx))
                            .map_err(|e| e.to_string())?;
                        ready(handle, cx, |state| state.editor.is_some() && !state.capturing).await?;
                        let editor = handle
                            .update(cx, |state, _, _| state.editor.unwrap())
                            .map_err(|e| e.to_string())?;
                        for (width, height, name) in [(1060., 760., "7-editor"), (760., 500., "8-editor-compact")] {
                            editor
                                .update(cx, |editor, window, cx| {
                                    window.resize(size(px(width), px(height)));
                                    editor.prepare_toolbar_probe(cx);
                                })
                                .map_err(|e| e.to_string())?;
                            snapshot(editor.into(), &output, format!("{prefix}-{name}.png"), cx).await?;
                        }
                        handle
                            .update(cx, |state, _, cx| state.close_editor(cx))
                            .map_err(|e| e.to_string())?;
                        ready(handle, cx, |state| state.editor.is_none() && !state.editor_closing).await?;
                        direct_pictures(&shot, handle, &output, &prefix, cx).await?;
                    }
                    Ok::<(), String>(())
                }
                .await;
                *report.lock().unwrap() = Some(checked);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    std::fs::remove_dir_all(&work).ok();
    result
        .lock()
        .unwrap()
        .take()
        .expect("gallery result")
        .unwrap();
}
