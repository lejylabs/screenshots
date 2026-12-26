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
    /// Whatever is copied right now: one file, a picture or text.
    Clipboard,
}

impl UploadSource {
    pub(super) fn name(&self) -> String {
        match self {
            Self::Test => "Test image".into(),
            Self::Clipboard => "Clipboard".into(),
            Self::Image(path) | Self::File(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "File".into()),
        }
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
    cancel: app_core::UploadCancellation,
    progress: app_core::UploadProgressReporter,
) -> anyhow::Result<(app_core::UploadOutcome, PathBuf)> {
    let path = match source {
        UploadSource::Test => {
            let outcome = app_core::probe_upload(destination, cancel, Some(progress))?;
            return Ok((outcome, "test.png".into()));
        }
        UploadSource::Image(path) | UploadSource::File(path) => path,
        UploadSource::Clipboard => match read_clipboard(&cancel)? {
            Copied::File(path) => path,
            Copied::Picture(png) => {
                let outcome = app_core::upload_png_bytes_with_progress(
                    destination,
                    png,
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
    let outcome = if strip_metadata && is_image(&path) {
        let png = app_core::saved_image_png_without_metadata(&path, || cancel.is_canceled())?;
        app_core::upload_png_bytes_with_progress(destination, png, cancel, Some(progress))?
    } else {
        app_core::upload_any_file(destination, &path, cancel, progress)?
    };
    Ok((outcome, path))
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
