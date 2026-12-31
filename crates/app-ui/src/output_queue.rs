//! Copies and saves finished captures one after the other, so the next capture does not wait.
use super::*;
use std::collections::VecDeque;

/// Finished captures that may wait behind the running one.
const MOST_WAITING: usize = 2;
/// Uploads that may wait; each keeps the destination that was chosen for its capture.
const MOST_UPLOADS: usize = 32;

#[derive(Default)]
pub(super) struct Outputs {
    active: Option<u64>,
    waiting: VecDeque<Output>,
    /// Failed while another selection was open; shown and only then discardable.
    unseen: Option<Unseen>,
    uploads: VecDeque<WaitingUpload>,
}

struct Output {
    saves: Vec<CapturedImage>,
    copy: Option<(Option<CapturedImage>, PathBuf)>,
    bytes: u64,
    origin: CaptureOrigin,
    /// Decided when the capture was made; later settings belong to later captures.
    remember_window: bool,
    naming: app_core::CaptureNaming,
    folder: Option<PathBuf>,
    /// The folder was chosen for a shortcut and may be gone by now.
    own_folder: bool,
    /// Chosen by a shortcut; replaces the general format.
    policy: Option<app_core::CaptureFormatPolicy>,
    retry: bool,
    follow_up: Option<desktop_message::FollowUp>,
}

#[derive(Default)]
struct Unseen {
    save_status: Option<String>,
    render: Option<Arc<gpui::RenderImage>>,
}

pub(super) enum FollowUpSource {
    File(PathBuf),
    Pixels(Box<CapturedImage>),
}

struct WaitingUpload {
    source: FollowUpSource,
    destination: app_core::UploadDestination,
    from_editor: bool,
}

struct Saved {
    results: Vec<CaptureSaveAttempt>,
    failed_render: Option<Arc<gpui::RenderImage>>,
}

fn bytes(captures: &[CapturedImage]) -> u64 {
    captures
        .iter()
        .map(|capture| capture.pixels.as_raw().capacity() as u64)
        .fold(0, u64::saturating_add)
}

impl CaptureWorkspace {
    /// Work on files or the clipboard that a new capture has to wait for. Outputs of earlier
    /// captures do not count until their queue is full.
    pub(super) fn output_blocks_capture(&self) -> bool {
        if !self.copying && !self.saving {
            return false;
        }
        let Some(active) = self.outputs.active else {
            return true;
        };
        let held = self
            .outputs
            .waiting
            .iter()
            .map(|output| output.bytes)
            .fold(active, u64::saturating_add)
            .saturating_add(bytes(&self.failed_capture_saves));
        self.outputs.waiting.len() >= MOST_WAITING || held >= app_core::MAX_CAPTURE_BYTES
    }

    /// The same for a command that starts a capture; says why nothing happens.
    pub(super) fn capture_waits_for_output(&mut self, cx: &mut Context<Self>) -> bool {
        let blocked = self.output_blocks_capture();
        if blocked && self.outputs.active.is_some() {
            tracing::warn!("capture refused: earlier outputs are still running");
            self.capture_status = "Not captured · Earlier screenshots are still being saved".into();
            cx.notify();
        }
        blocked
    }

    pub(super) fn output_captures(
        &mut self,
        saves: Vec<CapturedImage>,
        copy: bool,
        cx: &mut Context<Self>,
    ) {
        self.output_captures_with_names(saves, copy, false, cx);
    }

    /// `retry`: screenshots whose save failed keep the paths they have now.
    pub(super) fn output_captures_with_names(
        &mut self,
        saves: Vec<CapturedImage>,
        copy: bool,
        retry: bool,
        cx: &mut Context<Self>,
    ) {
        let saves = Vec::from(saves.into_boxed_slice());
        // Another attempt only uses pixels that are in memory already.
        if !retry && (saves.len() > 32 || bytes(&saves) > app_core::MAX_CAPTURE_BYTES) {
            self.save_status =
                "Save rejected: capture group exceeds the 32-image or 256 MiB source limit.".into();
            cx.notify();
            return;
        }
        if self.capture_delay.is_some() || self.quitting || (saves.is_empty() && !copy) {
            return;
        }
        let copy = if copy {
            let Some(path) = self
                .last_capture
                .as_ref()
                .map(|shot| shot.png_path.clone())
                .or_else(|| self.last_saved.clone())
            else {
                return;
            };
            Some((self.last_capture.clone(), path))
        } else {
            None
        };
        if retry {
            self.failed_capture_saves = Vec::new();
        }
        if !saves.is_empty() {
            self.save_status = if copy.is_some() {
                "Save: pending clipboard completion"
            } else {
                "Saving image…"
            }
            .into();
        }
        // Without a save the copy itself is what keeps the pixels.
        let held = if saves.is_empty() {
            copy.as_ref()
                .and_then(|(shot, _)| shot.as_ref())
                .map_or(0, |shot| bytes(std::slice::from_ref(shot)))
        } else {
            bytes(&saves)
        };
        let mut follow_up = self.take_follow_up();
        let place = follow_up.as_mut().map(|next| std::mem::take(&mut next.place)).unwrap_or_default();
        let output = Output {
            // One window cannot describe several displays.
            origin: if saves.len() == 1 {
                self.capture_origin.clone()
            } else {
                CaptureOrigin::Unknown
            },
            remember_window: self.preferences.remember_window,
            naming: self.naming(),
            own_folder: place.folder.is_some(),
            folder: place.folder.or_else(|| self.output_directory.clone()),
            policy: place.format.map(|format| tools::format_policy(format, self.jpeg_quality)),
            follow_up,
            bytes: held,
            saves,
            copy,
            retry,
        };
        self.outputs.waiting.push_back(output);
        self.start_next_output(cx);
        cx.notify();
    }

    /// Called again whenever other work with files or the clipboard has ended.
    pub(super) fn start_next_output(&mut self, cx: &mut Context<Self>) {
        if self.copying || self.saving {
            return;
        }
        let Some(output) = self.outputs.waiting.pop_front() else {
            return;
        };
        self.outputs.active = Some(output.bytes);
        self.copying = output.copy.is_some();
        self.saving = !output.saves.is_empty();
        if let Some((_, path)) = &output.copy {
            tracing::info!(path = %path.display(), "copying capture to clipboard");
            self.clipboard_status = "Clipboard: copying…".into();
        }
        let Output {
            saves,
            copy,
            origin,
            remember_window,
            naming,
            folder,
            own_folder,
            policy,
            retry,
            follow_up,
            ..
        } = output;
        let shown = saves.last().map(|shot| shot.pixels.clone());
        let copied_shot = copy
            .as_ref()
            .filter(|_| saves.is_empty())
            .and_then(|(shot, _)| shot.clone());
        let clipboard = self.clipboard.clone();
        let backend = self.backend.clone();
        let format_catalog = self.format_catalog.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut copy_failed = false;
            if let Some((shot, path)) = copy {
                let result = cx
                    .background_spawn(async move {
                        let mut clipboard = clipboard.lock().map_err(|error| error.to_string())?;
                        match shot {
                            Some(shot) => clipboard.copy_shared_image(shot.pixels),
                            None => clipboard.copy_saved_image(&path),
                        }
                        .map_err(|error| format!("{error:#}"))
                    })
                    .await;
                copy_failed = result.is_err();
                this.update(cx, |this, cx| {
                    this.copying = false;
                    this.clipboard_status = match result {
                        Ok((width, height)) => {
                            tracing::info!(width, height, "clipboard image copied");
                            // It replaces the copy that failed before.
                            if !this.has_unseen_failure() {
                                this.outputs.unseen = None;
                            }
                            format!("Clipboard: {width}×{height} copied")
                        }
                        Err(error) => {
                            tracing::error!(%error, "clipboard copy failed");
                            format!("Clipboard failed: {error}")
                        }
                    };
                    cx.notify();
                })
                .ok();
            }
            let saved = if saves.is_empty() {
                None
            } else {
                let database = this
                    .update(cx, |this, _| this.history_database.clone())
                    .ok()
                    .flatten();
                let work = SaveWork {
                    saves,
                    database,
                    format_catalog,
                    backend,
                    origin,
                    remember_window,
                    naming,
                    folder,
                    own_folder,
                    policy,
                    retry,
                };
                Some(cx.background_spawn(async move { work.run() }).await)
            };
            this.update(cx, |this, cx| {
                this.saving = false;
                this.outputs.active = None;
                this.finish_output(saved, shown, copied_shot, copy_failed, follow_up, cx);
                this.start_next_output(cx);
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn finish_output(
        &mut self,
        saved: Option<Saved>,
        shown: Option<Arc<image::RgbaImage>>,
        copied_shot: Option<CapturedImage>,
        copy_failed: bool,
        follow_up: Option<desktop_message::FollowUp>,
        cx: &mut Context<Self>,
    ) {
        // A newer capture owns the message, the clipboard and what the window shows as latest.
        let newest = self.outputs.waiting.is_empty();
        if copy_failed && newest {
            self.outputs.unseen.get_or_insert_default();
        }
        let mut source = copied_shot.map(|shot| FollowUpSource::Pixels(Box::new(shot)));
        let mut failed = false;
        let mut pixels = match &source {
            Some(FollowUpSource::Pixels(shot)) => Some(shot.pixels.clone()),
            _ => None,
        };
        if let Some(saved) = saved {
            let current = self.last_capture.as_ref().is_none_or(|latest| {
                shown.as_ref().is_some_and(|shown| Arc::ptr_eq(&latest.pixels, shown))
            });
            pixels = shown;
            source = saved
                .results
                .last()
                .map(|attempt| FollowUpSource::File(attempt.capture.png_path.clone()));
            failed = self.finish_saves(saved, current && newest, cx);
        }
        self.show_unseen_failure(cx);
        if self.page == ControlPage::Settings {
            self.load_capture_number(cx);
        }
        if !failed {
            self.follow_up_capture(follow_up, source, pixels, newest && !copy_failed, cx);
        }
    }

    /// The result of a save that failed, without a worker.
    #[cfg(test)]
    pub(super) fn fail_save(
        &mut self,
        capture: CapturedImage,
        failed_render: Option<Arc<gpui::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let saved = Saved {
            results: vec![CaptureSaveAttempt {
                capture,
                result: Err("fixture save failure".into()),
                history_warning: None,
            }],
            failed_render,
        };
        self.finish_output(Some(saved), None, None, false, None, cx);
    }

    /// Whether a screenshot could not be saved. Those stay in memory for another attempt.
    fn finish_saves(&mut self, saved: Saved, current: bool, cx: &mut Context<Self>) -> bool {
        let total = saved.results.len();
        let warnings: Vec<_> = saved
            .results
            .iter()
            .filter_map(|attempt| attempt.history_warning.clone())
            .collect();
        let errors: Vec<_> = saved
            .results
            .iter()
            .filter_map(|attempt| {
                let error = attempt.result.as_ref().err()?;
                Some(format!("{}: {error}", attempt.capture.png_path.display()))
            })
            .collect();
        if errors.is_empty() {
            tracing::info!(count = total, "capture outputs saved");
            if current {
                self.last_saved = saved
                    .results
                    .last()
                    .map(|attempt| attempt.capture.png_path.clone());
                self.last_capture = None;
                self.save_status = format!("Save: {total} image(s) saved");
            }
        } else {
            let mut kept = std::mem::take(&mut self.failed_capture_saves);
            kept.extend(
                saved
                    .results
                    .into_iter()
                    .filter(|attempt| attempt.result.is_err())
                    .map(|attempt| attempt.capture),
            );
            self.failed_capture_saves = Vec::from(kept.into_boxed_slice());
            tracing::error!(errors = %errors.join("; "), "capture output save failed");
            let status = format!(
                "Save failed: {} · {}/{total} image(s) saved; {} unsaved screenshot(s) kept in memory. Save as PNG at Original size retries all.",
                errors.join("; "),
                total - errors.len(),
                self.failed_capture_saves.len()
            );
            let unseen = self.outputs.unseen.get_or_insert_default();
            unseen.save_status = Some(status);
            unseen.render = saved.failed_render;
        }
        if !warnings.is_empty() {
            if current && errors.is_empty() {
                self.save_status.push_str(" · History update failed");
            }
            self.history_status = format!(
                "Image saved, but history was not updated: {}",
                warnings.join("; ")
            );
        } else if errors.len() < total && self.history_visible {
            self.refresh_history(None, cx);
        }
        !errors.is_empty()
    }

    /// Never covers a selection, an editor or a later output; asked again when those end.
    pub(super) fn show_unseen_failure(&mut self, cx: &mut Context<Self>) {
        if self.outputs.unseen.is_none()
            || self.outputs.active.is_some()
            || !self.outputs.waiting.is_empty()
            || self.capturing
            || self.switching_graphics
            || self.editor.is_some()
            || self.editor_closing
        {
            return;
        }
        if self.preview_active {
            if !self.quitting {
                return;
            }
            // Quitting must not take the screenshot with it.
            self.close_overlays(cx);
            if self.switching_graphics {
                return;
            }
        }
        let Some(unseen) = self.outputs.unseen.take() else {
            return;
        };
        if let Some(status) = unseen.save_status
            && !self.failed_capture_saves.is_empty()
        {
            self.last_capture = self.failed_capture_saves.last().cloned();
            self.last_saved = None;
            self.save_status = status;
            if let Some(render) = unseen.render {
                self.replace_last_render(render, cx);
            }
            self.abort_quit(cx);
            self.restore_control(cx);
        }
        if self.resident && self.control.is_none() {
            self.show_control(cx);
        }
        cx.notify();
    }

    /// Screenshots that could not be saved end with the next capture, but not before their
    /// failure was shown.
    pub(super) fn discard_failed_capture_saves(&mut self) {
        if self.has_unseen_failure() {
            return;
        }
        if !self.failed_capture_saves.is_empty() {
            self.last_capture = None;
            self.failed_capture_saves = Vec::new();
        }
    }

    pub(super) fn has_unseen_failure(&self) -> bool {
        self.outputs
            .unseen
            .as_ref()
            .is_some_and(|unseen| unseen.save_status.is_some())
    }

    #[cfg(test)]
    pub(super) fn outputs_waiting_for_upload(&self) -> Vec<String> {
        self.outputs
            .uploads
            .iter()
            .map(|upload| upload.destination.origin())
            .collect()
    }

    /// Starts when nothing else needs the network or the file.
    pub(super) fn queue_upload(
        &mut self,
        source: FollowUpSource,
        destination: app_core::UploadDestination,
        from_editor: bool,
        cx: &mut Context<Self>,
    ) {
        let pixels = |source: &FollowUpSource| match source {
            FollowUpSource::File(_) => 0,
            FollowUpSource::Pixels(shot) => shot.pixels.as_raw().capacity() as u64,
        };
        let held = self
            .outputs
            .uploads
            .iter()
            .map(|upload| pixels(&upload.source))
            .fold(pixels(&source), u64::saturating_add);
        if self.outputs.uploads.len() >= MOST_UPLOADS || held > app_core::MAX_CAPTURE_BYTES {
            self.upload_status = "Not uploaded · Too many uploads are waiting".into();
            return;
        }
        self.outputs.uploads.push_back(WaitingUpload {
            source,
            destination,
            from_editor,
        });
        self.upload_next_capture(cx);
    }

    /// One after the other; called again whenever other work has ended.
    pub(super) fn upload_next_capture(&mut self, cx: &mut Context<Self>) {
        if self.outputs.uploads.is_empty()
            || self.upload_cancel.is_some()
            || self.upload_config_loading
        {
            return;
        }
        if self.quitting || self.upload_destination.is_none() {
            self.outputs.uploads.clear();
            return;
        }
        let Some(upload) = self.outputs.uploads.pop_front() else {
            return;
        };
        let destination = Some(upload.destination.clone());
        match &upload.source {
            FollowUpSource::File(path) => {
                self.begin_upload_to(destination, UploadSource::Image(path.clone()), cx)
            }
            FollowUpSource::Pixels(shot) => {
                self.begin_pixel_upload(destination, (**shot).clone(), upload.from_editor, cx)
            }
        }
        // Otherwise something else is running and the upload keeps its place.
        if self.upload_cancel.is_none() {
            self.outputs.uploads.push_front(upload);
        }
    }
}

/// What one more screenshot of a running series needs for its file.
#[cfg(target_os = "windows")]
#[derive(Clone)]
pub(super) struct SeriesFiles {
    database: Option<PathBuf>,
    format_catalog: format_catalog::FormatCatalog,
    backend: XcapBackend,
    origin: CaptureOrigin,
    remember_window: bool,
    naming: app_core::CaptureNaming,
    folder: Option<PathBuf>,
}

#[cfg(target_os = "windows")]
impl SeriesFiles {
    pub(super) fn save(self, shot: CapturedImage) -> Result<PathBuf, String> {
        let work = SaveWork {
            saves: vec![shot],
            database: self.database,
            format_catalog: self.format_catalog,
            backend: self.backend,
            origin: self.origin,
            remember_window: self.remember_window,
            naming: self.naming,
            folder: self.folder,
            own_folder: false,
            policy: None,
            retry: false,
        };
        let saved = work.run().results.pop().ok_or("Nothing was saved")?;
        saved.result.map(|()| saved.capture.png_path)
    }
}

#[cfg(target_os = "windows")]
impl CaptureWorkspace {
    pub(super) fn series_files(&self) -> SeriesFiles {
        SeriesFiles {
            database: self.history_database.clone(),
            format_catalog: self.format_catalog.clone(),
            backend: self.backend.clone(),
            origin: self.capture_origin.clone(),
            remember_window: self.preferences.remember_window,
            naming: self.naming(),
            folder: self.output_directory.clone(),
        }
    }
}

struct SaveWork {
    saves: Vec<CapturedImage>,
    database: Option<PathBuf>,
    format_catalog: format_catalog::FormatCatalog,
    backend: XcapBackend,
    origin: CaptureOrigin,
    remember_window: bool,
    naming: app_core::CaptureNaming,
    folder: Option<PathBuf>,
    own_folder: bool,
    policy: Option<app_core::CaptureFormatPolicy>,
    retry: bool,
}

impl SaveWork {
    fn run(mut self) -> Saved {
        let policy = if self.retry {
            Ok(app_core::CaptureFormatPolicy::Png)
        } else if let Some(policy) = self.policy {
            Ok(policy)
        } else {
            self.format_catalog
                .load()
                .map(|settings| settings.capture)
                .map_err(|error| format!("{error:#}"))
        };
        // One connection for everything this job writes; it closes with the job, on this worker.
        let library = self.database.clone().map(app_core::HistoryLibrary::new);
        if policy.is_ok()
            && let Some(Err(error)) = library.as_ref().map(app_core::HistoryLibrary::keep_open)
        {
            // The save itself reports what went wrong.
            tracing::debug!(%error, "the library could not be opened ahead of the save");
        }
        let results: Vec<_> = std::mem::take(&mut self.saves)
            .into_iter()
            .map(|mut capture| {
                let saved = policy
                    .clone()
                    .map_err(anyhow::Error::msg)
                    .and_then(|policy| self.save(library.as_ref(), &mut capture, policy));
                let (result, history_warning) = match saved {
                    Ok(warning) => (Ok(()), warning),
                    Err(error) => (Err(format!("{error:#}")), None),
                };
                CaptureSaveAttempt {
                    capture,
                    result,
                    history_warning,
                }
            })
            .collect();
        let failed_render = results
            .iter()
            .rfind(|attempt| attempt.result.is_err())
            .map(|attempt| render_thumbnail(&attempt.capture));
        Saved {
            results,
            failed_render,
        }
    }

    fn save(
        &mut self,
        library: Option<&app_core::HistoryLibrary>,
        shot: &mut CapturedImage,
        policy: app_core::CaptureFormatPolicy,
    ) -> anyhow::Result<Option<String>> {
        let library = library.context("History storage is unavailable; image was not saved")?;
        shot.png_path = policy.destination(&shot.png_path);
        if !self.retry {
            if self.naming.needs_window() {
                self.origin = std::mem::take(&mut self.origin).resolve(&self.backend);
            }
            let (title, app) = self.origin.names();
            let details = app_core::NameDetails {
                app,
                title,
                width: shot.width,
                height: shot.height,
                recording: false,
            };
            let extension = app_core::upload_extension(&shot.png_path);
            let folder = self.folder.as_deref().or(shot.png_path.parent());
            let folder = folder.context("Save folder is missing")?;
            let path = self.naming.path(folder, details, &extension, Some(library.database()))?;
            if !self.naming.folder.is_empty() || self.own_folder {
                app_core::CaptureSettings::ensure_output_directory(
                    path.parent().context("Save folder is missing")?,
                )?;
            }
            shot.png_path = path;
        }
        // Only a shortcut of its own is known to want JPEG more than transparent corners.
        // Another try is a PNG, which keeps them.
        if !self.retry
            && matches!(self.policy, Some(app_core::CaptureFormatPolicy::Jpeg { .. }))
            && shot.pixels.pixels().any(|pixel| pixel[3] < 255)
        {
            app_core::flatten_on_white(Arc::make_mut(&mut shot.pixels));
        }
        let report = library.save_capture(shot, &shot.png_path, policy, || false)?;
        shot.png_path = report.path;
        // Without it the library reads the file once more.
        if report.warning.is_none()
            && let Err(error) =
                app_core::record_capture_thumbnail(library, &shot.png_path, &shot.pixels)
        {
            tracing::warn!(%error, "the preview for the library was not stored");
        }
        if self.remember_window {
            self.origin
                .clone()
                .record(&self.backend, library, &shot.png_path);
        }
        Ok(report.warning)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn shot(root: &std::path::Path, name: &str) -> CapturedImage {
        CapturedImage {
            desktop_layout: None,
            display_id: "output-queue-fixture".into(),
            window_id: None,
            width: 3,
            height: 2,
            pixels: Arc::new(image::RgbaImage::from_pixel(3, 2, image::Rgba([9, 8, 7, 255]))),
            png_path: root.join(name),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        }
    }

    #[gpui::test]
    fn a_failed_save_ends_quitting_and_keeps_the_screenshot(cx: &mut TestAppContext) {
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                this.quitting = true;
                this.fail_save(shot(std::path::Path::new("fixture"), "a.png"), None, cx);
                assert!(!this.quitting);
                assert_eq!(this.failed_capture_saves.len(), 1);
                assert!(this.save_status.contains("unsaved screenshot"));
            })
            .unwrap();
        cx.run_until_parked();
    }

    #[gpui::test]
    fn captures_go_on_while_earlier_ones_are_saved(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!(
            "shotlet-output-queue-{}",
            app_core::cuid2(24)
        ));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let handle = crate::ui_tests::open_workspace(cx);
        // A name that was free at the start gets the next number.
        std::fs::write(root.join("Shot (2).png"), b"another file").unwrap();
        let paths = handle
            .update(cx, |this, _, cx| {
                this.format_catalog =
                    crate::format_catalog::FormatCatalog::at(root.join("formats.json"));
                this.filename_template = "Shot".into();
                this.output_directory = Some(root.clone());
                this.history_database = Some(root.join("history.sqlite3"));
                for name in ["a.png", "b.png", "c.png"] {
                    assert!(!this.output_blocks_capture(), "{name}");
                    let shot = shot(&root, name);
                    this.last_capture = Some(shot.clone());
                    this.output_captures(vec![shot], false, cx);
                }
                assert!(this.saving && this.image_input_busy() && !this.capture_input_busy());
                assert!(this.capture_waits_for_output(cx), "the queue is full");
                assert!(this.capture_status.contains("still being saved"));
                ["Shot.png", "Shot (3).png", "Shot (4).png"].map(|name| root.join(name))
            })
            .unwrap();
        cx.run_until_parked();
        for path in &paths {
            assert!(path.is_file(), "{}", path.display());
        }
        assert_eq!(std::fs::read(root.join("Shot (2).png")).unwrap(), b"another file");
        handle
            .update(cx, |this, _, cx| {
                assert!(!this.saving && !this.output_blocks_capture());
                assert_eq!(this.last_saved.as_ref(), Some(&paths[2]));

                // The chosen file exists already, so this save fails while a selection is open.
                this.preview_active = true;
                this.output_captures_with_names(vec![shot(&root, "Shot.png")], false, true, cx);
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, cx| {
                assert!(this.has_unseen_failure() && this.preview_active);
                this.discard_failed_capture_saves();
                assert_eq!(this.failed_capture_saves.len(), 1, "kept until it was shown");
                this.preview_active = false;
                this.show_unseen_failure(cx);
                assert!(!this.has_unseen_failure());
                assert!(this.save_status.contains("Save failed"), "{}", this.save_status);
                assert_eq!(this.failed_capture_saves.len(), 1);
                this.failed_capture_saves = Vec::new();
            })
            .unwrap();
        cx.run_until_parked();
        std::fs::remove_dir_all(root).unwrap();
    }
}
