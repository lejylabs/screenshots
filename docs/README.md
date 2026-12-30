# Documentation

The [guide](https://shotlet.net/guide/) explains how to use the app; its source is in [`book/`](../book/src/SUMMARY.md). Everything below is technical reference: many documents describe the exact contract of one function, including limits and the checks at the date they name. `shotlet --help` lists all commands.

## Using the app

- [Desktop tools](desktop-tools.md): text from screen, scrolling capture, recording, pins, result message
- [Global shortcuts](hotkeys.md)
- [Upload logins](upload-authentication.md) and [ShareX uploader compatibility](sharex-runtime.md)
- [Performance](../book/src/performance.md)

## Command line

These commands do not open the app window. They upload or change files only when told to.

- **Capture:** [one image with processing](capture-task.md) · [whole desktop](desktop-composite.md) · [several regions](capture-regions.md) · [series](capture-sequence.md) · [schedules](capture-scheduling.md) · [defaults and templates](capture-defaults-templates.md) · [scrolling](scroll-capture.md)
- **Record:** [Windows](recording-windows.md) · [Linux and macOS](recording.md) · [audio](audio-recording.md) · [GIF from images](gif-assembly.md)
- **Read:** [OCR](ocr.md) · [OCR on Windows](windows-ocr.md) · [QR](qr.md) · [text and QR in a region](region-analysis.md) · [color and ruler](screen-utilities.md)
- **Images:** [canvas and resizing](image-tools.md) · [combine, compare, split](image-collection.md) · [information](image-info.md) · [metadata](image-metadata.md) · [PNG metadata](png-metadata.md) · [remove a strip](strip-removal.md) · [join scrolled images](scroll-stitch.md) · [editor documents](editor-document.md) · [printing](image-printing.md) · [import from a URL](image-import.md)
- **Automation:** [recipes](workflows.md) · [tasks](tasks.md) · [task shortcuts and host](task-host.md) · [clipboard as input](task-clipboard-input.md) · [clipboard as output](task-clipboard.md)
- **Library:** [queries](history-queries.md) · [management](history-management.md) · [trash and retention](history-lifecycle.md) · [moving files](history-file-moves.md) · [file check](history-audit.md) · [export](sanitized-export.md) · [backup and recovery](storage-recovery.md)
- **Upload:** [files](file-uploads.md) · [image batches](upload-batch.md) · [S3](s3-uploads.md) · [SFTP, FTP and OAuth](sharing-completion.md) · [result formats](upload-results.md)
- **System:** [open with](open-with.md) · [autostart on Windows](autostart-windows.md), [Linux](autostart.md), [macOS](autostart-macos.md) · [file hashes](file-hashes.md)

## File formats

[Capture and library formats](capture-library-formats.md) · [lossy WebP](lossy-webp.md) · [WebP limits](webp-admission.md) · [PNG limits](saved-png-admission.md) · [BMP input](bmp-input.md) · [BMP output](bmp-export.md) · [TIFF input](tiff-input.md) · [TIFF output](tiff-export.md) · [color profiles](color-managed-input.md) · [HDR capture](hdr-capture.md)

Examples for upload profiles are the `upload-destination.*` files in this folder.

## Development

- [Development guide](../book/src/development.md), [engineering rules](../AGENTS.md), [design system](../DESIGN.md), [project plan](../PLAN.md)
- **Website:** [shotlet.net](https://shotlet.net), its source and how it is published are in [`website/`](../website/README.md)
- **Release:** [releases and updates](releasing.md) · [Microsoft Store](store.md) · [packaging](packaging.md) · [signing](native-signing.md) · [desktop integration](desktop-integration.md)
- **Dependencies:** [policy](dependency-policy.md) · [maintenance](dependency-maintenance.md)
- **App:** [UI implementation](ui-redesign.md) · [capture lifecycle](capture-lifecycle.md) · [capture process](native-capture-isolation.md) · [saving safely](capture-save-recovery.md) · [canceling image work](image-cancellation.md) · [clipboard, import and output](clipboard-import-output.md) · [log files](file-logging.md)
- **Windows:** [child processes](windows-child-startup.md) · [display geometry](physical-display-capture.md) · [window policies](native-window-policies.md)
- **Linux:** [Wayland startup](linux-wayland-startup.md) · [Wayland still capture](wayland-still-capture.md) · [Wayland recording and scrolling](wayland-finite-capture.md) · [X11 windows](linux-window-capture.md)
- **macOS:** [native capture](macos-capture-completion.md) · [coordinates](macos-coordinate-consumers.md)
- **Linux and macOS:** [app lifecycle](unix-app-lifecycle.md) · [desktop services](unix-native-services.md) · [windows and graphics](unix-resident-graphics.md)

## Archive

[archive](archive/) holds dated evidence, measurements and session notes. They describe the day they were written and are not kept current. The most useful ones:

- [Open work and acceptance checks](archive/non-ui-status.md#remaining-implementation)
- [Comparison with ShareX](archive/sharex-vergleich.md) (German)
- [Plan log](archive/plan-log.md) and the [earlier, detailed README](archive/readme-2026-12.md)
