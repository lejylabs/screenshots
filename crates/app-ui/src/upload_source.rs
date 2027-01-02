//! What one upload sends. Files and the clipboard are read on the upload worker.
use super::*;

#[derive(Clone)]
pub(super) enum UploadSource {
    /// A 1×1 picture that only checks the destination.
    Test,
    /// A picture from the library.
    Image(PathBuf),
    /// Any file the user picked.
    File(PathBuf),
    /// A folder, sent as one ZIP file.
    Folder(PathBuf),
    /// A file or a folder; only the worker looks which.
    #[cfg(target_os = "windows")]
    Any(PathBuf),
    /// Whatever is copied right now: one file, a picture or text.
    Clipboard,
}

impl UploadSource {
    pub(super) fn name(&self) -> String {
        match self {
            Self::Test => "Test image".into(),
            Self::Clipboard => "Clipboard".into(),
            Self::Folder(path) => path
                .file_name()
                .map(|name| format!("{}.zip", name.to_string_lossy()))
                .unwrap_or_else(|| "Folder.zip".into()),
            #[cfg(target_os = "windows")]
            Self::Any(path) => Self::File(path.clone()).name(),
            Self::Image(path) | Self::File(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "File".into()),
        }
    }
}

/// Which library card an upload belongs to.
#[derive(Clone)]
pub(super) enum UploadTarget {
    File(PathBuf),
    /// A capture that is not saved; the pixels may go away while it is sent.
    Pixels(std::sync::Weak<image::RgbaImage>),
}

impl UploadTarget {
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File(a), Self::File(b)) => a == b,
            (Self::Pixels(a), Self::Pixels(b)) => a.ptr_eq(b),
            _ => false,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum CardUpload<'a> {
    Running(app_core::UploadProgress),
    Failed(&'a str),
}

/// What the library cards show about uploads of this session.
#[derive(Default)]
pub(super) struct CardUploads {
    running: Option<(UploadTarget, app_core::UploadProgress)>,
    failed: Vec<(UploadTarget, String)>,
    /// Of the upload that runs or ran last, also of one without a card.
    pub(super) latest: app_core::UploadProgress,
}

impl CardUploads {
    /// A new attempt replaces the failure of the last one.
    pub(super) fn start(&mut self, target: Option<UploadTarget>) {
        if let Some(target) = &target {
            self.failed.retain(|(failed, _)| !failed.is(target));
        }
        self.latest = Default::default();
        self.running = target.map(|target| (target, Default::default()));
    }

    pub(super) fn progress(&mut self, now: app_core::UploadProgress) {
        self.latest = now;
        if let Some((_, progress)) = &mut self.running {
            *progress = now;
        }
    }

    pub(super) fn end(&mut self, failure: Option<&str>) {
        let running = self.running.take();
        if let (Some((target, _)), Some(error)) = (running, failure) {
            if self.failed.len() == 20 {
                self.failed.remove(0);
            }
            self.failed.push((target, error.to_owned()));
        }
    }

    pub(super) fn of(&self, target: &UploadTarget) -> Option<CardUpload<'_>> {
        if let Some((running, progress)) = &self.running
            && running.is(target)
        {
            return Some(CardUpload::Running(*progress));
        }
        self.failed
            .iter()
            .find(|(failed, _)| failed.is(target))
            .map(|(_, error)| CardUpload::Failed(error))
    }
}

fn is_image(path: &std::path::Path) -> bool {
    matches!(
        app_core::upload_extension(path).as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

/// Sends the source and returns the links with the name for the upload history.
pub(super) fn send(
    source: UploadSource,
    destination: &app_core::UploadDestination,
    strip_metadata: bool,
    name: app_core::UploadName,
    cancel: app_core::UploadCancellation,
    progress: app_core::UploadProgressReporter,
) -> anyhow::Result<(app_core::UploadOutcome, PathBuf)> {
    #[cfg(target_os = "windows")]
    let source = match source {
        UploadSource::Any(path) if path.is_dir() => UploadSource::Folder(path),
        UploadSource::Any(path) => UploadSource::File(path),
        source => source,
    };
    let path = match source {
        UploadSource::Test => {
            let outcome = app_core::probe_upload(destination, cancel, Some(progress))?;
            return Ok((outcome, "test.png".into()));
        }
        UploadSource::Folder(folder) => {
            destination.accepts("zip")?;
            let zip = app_core::zip_folder(&folder, || cancel.is_canceled())?;
            let name = name.stem(|| stem(zip.path()));
            let outcome =
                app_core::upload_any_file(destination, zip.path(), name, cancel, progress)?;
            let name = zip.path().file_name().map(PathBuf::from).unwrap_or_default();
            return Ok((outcome, name));
        }
        UploadSource::Image(path) | UploadSource::File(path) => path,
        #[cfg(target_os = "windows")]
        UploadSource::Any(path) => path,
        UploadSource::Clipboard => match read_clipboard(&cancel)? {
            Copied::File(path) => path,
            Copied::Picture(png) => {
                let outcome = app_core::upload_png_bytes_with_progress(
                    destination,
                    png,
                    name.stem(|| "Clipboard".into()),
                    cancel,
                    Some(progress),
                )?;
                return Ok((outcome, "Clipboard.png".into()));
            }
            Copied::Text(text) => {
                let outcome = app_core::upload_text(destination, &text, cancel, progress)?;
                return Ok((outcome, "Clipboard.txt".into()));
            }
        },
    };
    let name = name.stem(|| stem(&path));
    let outcome = if strip_metadata && is_image(&path) {
        let png = app_core::saved_image_png_without_metadata(&path, || cancel.is_canceled())?;
        app_core::upload_png_bytes_with_progress(destination, png, name, cancel, Some(progress))?
    } else {
        app_core::upload_any_file(destination, &path, name, cancel, progress)?
    };
    Ok((outcome, path))
}

fn stem(path: &std::path::Path) -> String {
    path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

enum Copied {
    File(PathBuf),
    Picture(Vec<u8>),
    Text(String),
}

fn read_clipboard(cancel: &app_core::UploadCancellation) -> anyhow::Result<Copied> {
    use app_core::{ClipboardInspectKind as Kind, ClipboardSnapshot, NativeClipboardBackend};
    let check = || {
        if cancel.is_canceled() {
            Err(app_core::CaptureError::NativeCanceled)
        } else {
            Ok(())
        }
    };
    let inspect =
        |kind| app_core::inspect_clipboard_with_cancel(kind, NativeClipboardBackend::Automatic, &check);
    if let Ok(ClipboardSnapshot::Files { files }) = inspect(Kind::Files)
        && !files.is_empty()
    {
        anyhow::ensure!(files.len() == 1, "Copy one file at a time");
        return Ok(Copied::File(files[0].path()?));
    }
    check()?;
    if let Ok(shot) = app_core::capture_clipboard_image_with_cancel(
        NativeClipboardBackend::Automatic,
        &check,
    ) {
        return Ok(Copied::Picture(shot.png_bytes()?));
    }
    check()?;
    match inspect(Kind::Text) {
        Ok(ClipboardSnapshot::Text { text }) if !text.trim().is_empty() => Ok(Copied::Text(text)),
        _ => anyhow::bail!("The clipboard has no file, picture or text"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_shows_its_own_upload_until_the_next_attempt() {
        let file = |name: &str| UploadTarget::File(name.into());
        let progress = app_core::UploadProgress { prepared: 1, total: 4 };
        let mut uploads = CardUploads::default();
        uploads.start(Some(file("a.png")));
        uploads.progress(progress);
        assert_eq!(uploads.of(&file("a.png")), Some(CardUpload::Running(progress)));
        assert_eq!(uploads.of(&file("b.png")), None);
        uploads.end(Some("offline"));
        assert_eq!(uploads.of(&file("a.png")), Some(CardUpload::Failed("offline")));
        // Something without a card, then the same file again.
        uploads.start(None);
        uploads.progress(progress);
        uploads.end(Some("offline"));
        assert_eq!(uploads.failed.len(), 1);
        uploads.start(Some(file("a.png")));
        uploads.end(None);
        assert_eq!(uploads.of(&file("a.png")), None);
        for index in 0..30 {
            uploads.start(Some(file(&index.to_string())));
            uploads.end(Some("offline"));
        }
        assert_eq!(uploads.failed.len(), 20);

        let (pixels, others) = (Arc::new(image::RgbaImage::new(1, 1)), Arc::default());
        uploads.start(Some(UploadTarget::Pixels(Arc::downgrade(&pixels))));
        assert!(uploads.of(&UploadTarget::Pixels(Arc::downgrade(&pixels))).is_some());
        assert!(uploads.of(&UploadTarget::Pixels(Arc::downgrade(&others))).is_none());
    }
}
