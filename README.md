# screenshots

Open-source native desktop capture and sharing application built with GPUI Kit. English is the default UI language. Native system dialogs and OS error messages follow the operating system language.

Windows renderer lifecycle and its explicit release probe are documented in [control-window latency](docs/control-open-latency.md). The pinned Windows GPUI backend includes a small [local teardown patch](vendor/gpui-pre-windows/LOCAL-PATCH.md); build through this workspace so Cargo applies the override.

The [region-selection release probe](docs/region-latency.md) measures native Ctrl+Shift+R delivery through capture and compositor synchronization, with 101 real capture/cancel cycles. Its explicit test injects keyboard input; leave keyboard and clipboard untouched while running it. Normal launches contain no probe instrumentation.

On Windows, normal launches share one instance per user/session. Starting the app again signals the running instance to show its control window and exits before creating another tray icon or registering hotkeys. Instance setup/notification failures do not fall back to launching a second owner. A newly created control window is explicitly shown, including after a launcher started the resident app hidden. Explicit resource-probe modes and isolated GUI tests bypass this product lifecycle.

## Headless tools and release work

The non-UI delivery branch adds explicit file conversion/rotation, canvas and
watermark composition, nearest-neighbour resize, QR generation/scanning,
Unix/Windows file OCR through an optional installed Tesseract engine, paged history,
explicit uploads, native credential management and read-only database
inspection/online backup. Run `screenshots --help` for commands. These commands
bypass GPUI and never start uploads or clipboard writes implicitly.

See [current open-work checklist](docs/non-ui-status.md),
[delivery evidence](docs/non-ui-delivery.md),
[image tools](docs/image-tools.md), [QR](docs/qr.md), [OCR](docs/ocr.md),
[explicit lossy WebP](docs/lossy-webp.md),
[output-only BMP conversion](docs/bmp-export.md),
[bounded BMP input](docs/bmp-input.md),
[explicit TIFF conversion output](docs/tiff-export.md),
[bounded TIFF input](docs/tiff-input.md),
[storage recovery](docs/storage-recovery.md), [capture/Library format policy](docs/capture-library-formats.md), [descriptor-only Wayland startup](docs/linux-wayland-startup.md) and [portable packaging](docs/packaging.md).
Additional commands support strict [offline image recipes](docs/workflows.md),
[filtered read-only history](docs/history-queries.md),
[journaled Linux history file moves](docs/history-file-moves.md),
[exact strip removal](docs/strip-removal.md),
[offline GIF assembly](docs/gif-assembly.md),
[finite interval/scheduled captures with PNG/JPEG/WebP](docs/capture-sequence.md),
[in-memory capture/recipe/output tasks](docs/capture-task.md),
[region OCR/QR](docs/region-analysis.md),
[multiple crops from shared display snapshots](docs/capture-regions.md),
[physical desktop composition](docs/desktop-composite.md) and
[sequential image upload batches](docs/upload-batch.md). Stitched native desktop
capture uses calibrated Windows physical coordinates for mixed DPI/rotation,
or the derived Quartz layout grid on macOS. Native Mac SDK/permission/hardware
acceptance remains separate. Physical hardware/topology acceptance is
tracked in the [capture contract](docs/physical-display-capture.md). Capture sequences and upload
batches are explicit bounded commands. None starts from merely opening the app. Optional [Unix recording](docs/recording.md) uses an explicitly installed
FFmpeg/ffprobe pair for bounded FFV1/Matroska or GIF output; it is not bundled and does
not imply Wayland recorder support. The native macOS AVFoundation source and
its remaining permission/hardware gates are recorded in the
[macOS completion contract](docs/macos-capture-completion.md). The separate
[Windows recording path](docs/recording-windows.md) has bounded staging and process
tests; native gdigrab/FFmpeg runtime acceptance remains open.

The shared image loader accepts PNG/JPEG/WebP, supported truecolor BMP and a
[narrow classic TIFF subset](docs/tiff-input.md): one uncompressed RGB8 or
explicit straight-RGBA8 image in chunky strips, with top-left orientation.
TIFF input keeps the 32 MiB encoded and caller-specific decoded limits; it
rejects profiles, compression, other orientations and multiple pages. This adds
no output default, picker control or history-import format. `image metadata`
retains its separate PNG/JPEG/WebP scope. TIFF input verification is tracked in
its own contract; earlier output-format checks do not establish input support.

`upload-files` provides [sequential unchanged-file batches](docs/file-uploads.md#explicit-file-batches),
with flushed per-file results and no automatic retries.

The explicit [upload-result postprocessor](docs/upload-results.md) reads one
`upload` or `upload-file` JSON result from nonterminal stdin:

```sh
screenshots link format markdown --label Screenshot < upload-result.json
screenshots link qr share.png < upload-result.json
```

`link format plain|markdown|html` returns JSON with `format` and copy-ready
`text`; `link qr` saves a PNG of the primary URL. Input is limited to 8 KiB and
must be one object with `url` and optional `thumbnail`/`deletion` links.
Batch NDJSON, nested `capture-task` output and S3 bucket/key results are rejected.
No link is uploaded, fetched, shortened, opened or copied to the clipboard.
When piping an uploader into this command, check both process exit statuses:
valid input alone cannot prove the upstream workflow completed.

Explicit [S3-compatible object uploads](docs/s3-uploads.md) use a separate
credential profile and signed create-only PUT. Provider runtime acceptance is
tracked separately from local signing tests.

Explicit user autostart controls are documented for [Linux](docs/autostart.md),
[Windows](docs/autostart-windows.md) and [macOS](docs/autostart-macos.md).
They manage only this executable’s user entry and never activate themselves automatically.

Headless utilities do not imply corresponding editor UI or complete ShareX parity.
Linux X11/XWayland window listing/capture remains available with a valid
`DISPLAY`; native Wayland windows are unsupported. Retained Wayland authority
still restricts display/region capture and Automatic clipboard admission, so an
XWayland window route does not authorize whole-Wayland-desktop capture. See the
[Linux window-capture contract](docs/linux-window-capture.md).

## UI implementation

The UI depends on `gpui-kit = 0.9.1`, which pins a matching GPUI 0.3.12 family.
The workspace commits Cargo.lock and CI uses `--locked`. Standard controls and
window-level focus/menu facilities come from Kit. Capture, image operations,
SQLite, credential storage and uploads remain in the existing Rust core.
See [the implementation and verification notes](docs/ui-redesign.md).

## Capture home

**Settings → Capture → After a capture** saves the behavior for quick region, delayed region,
display and window captures, including their tray/global-shortcut commands:

- **Copy only:** copies pixels without image/history output. One last image stays
  in memory for Edit, Copy or Save As; an older saved path is not reused.
- **Save only:** writes the configured capture format and history, leaving the clipboard unchanged.
- **Save and copy (default):** preserves the existing quick-capture workflow.
- **Annotate first:** opens the captured image in the editor; region capture first
  asks for a selection. Nothing is copied or saved until an explicit editor output.
  Cancel preserves the previous capture and clipboard.

Changes apply only after settings save succeeds. Folder, appearance and shortcut
changes preserve the chosen profile. **New screenshot** always opens the frozen
editor, and its explicit Copy/Save buttons retain their own behavior. Copy only
and Annotate first require one image: with multiple monitors, **All displays** is
unavailable for these profiles. Use a chosen display/window or a single region.
Save only and Save and copy can still save all displays separately; the latter
copies the last image as before. Uploads remain a separate explicit action.

**Settings → Commands** can override that session choice for Primary
display, Quick region, Capture and annotate, Active window, Repeat last region
and Active display. Same as above keeps that choice. The override applies
when that capture starts and does not change the saved setting.
Capture all, display tiles, window tiles and Probe overlays keep the session
profile.

On Windows, **Settings → Global shortcuts** configures Primary display, Quick
region, New screenshot, Active window, Last region again and Active display. Click a
shortcut and press the new keys; they are saved at once. Backspace or the button beside it
turns the shortcut off, Escape cancels. **Restore defaults**
saves the original Ctrl+Shift+S/R/E bindings and disables Active window, Last region again and Active display. Supported keys are letters, digits,
F1–F24 and PrintScreen; modifiers are Ctrl, Alt, Shift and Super (Windows key).
Letters/digits require Ctrl, Alt or Super. Duplicate bindings and OS conflicts
leave the previous working bindings in place. New keys are reserved until settings
save succeeds; a failed save keeps the previous keys. Active bindings are listed
separately from the editable fields. If native cleanup fails, the app reports the
remaining bindings and requires a restart before another change. Settings persist
across restarts and folder/theme changes. Non-Windows shortcut configuration is
not implemented. These settings do not change the existing capture output behavior.

**Active window** is a Windows capture command. Assign its initially disabled
shortcut in Settings, focus the desired application's window, then press that
shortcut. The target is recorded before this app hides windows or attaches its
editor; changing focus afterward does not select a different target. The saved
capture output profile applies, including Annotate first with no automatic output.
Capturing this app's own windows, the desktop or taskbar is refused.

The **Capture menu → Active window in 3 seconds** and matching tray command give
you time to focus the target window. Cancel countdown/Escape in the control window,
closing that window, or Quit cancels the countdown. A missing, minimized, closed
or changed-process target fails without falling back to the desktop. Foreground
focus/hotkey interaction and DPI acceptance remain separate manual checks.

**Exact region:** open **Displays & windows**, enter X, Y, Width and Height in
physical pixels, then choose **Exact region** for the desired display. Coordinates
start at that display's top-left corner, regardless of its desktop position or DPI.
The rectangle must fit entirely inside the display. The worker rejects changed
display geometry rather than capturing another area. The current output profile
applies; successful capture becomes the session's last reusable region on Windows.
To keep a rectangle, enter a **Preset name** and choose **Save / replace preset**
for a display where it fits. Up to 16 templates are saved across restarts; saving
the same name replaces it. **Use** fills the fields without capturing, then you
choose the target display explicitly. **Remove** deletes only the template.
Templates contain the name and rectangle, with no monitor identity or image data.
The input fields themselves are temporary.

**Last region again** is available in the Capture menu, the command search
and the tray after selecting a reusable region. Its optional shortcut starts
disabled. The app remembers one monitor-local pixel rectangle for the current app
session only, without retaining desktop pixels or writing coordinates to settings.
Quick-region selection remembers the area after a successful crop, including when
Annotate first opens the editor. Cropping a fresh full-display snapshot in the
editor also remembers the area when you explicitly output the edited image.
Imported, already cropped or rendered images are not treated as display coordinates.

Repeat uses the current output profile and checks the selected display's position,
resolution, DPI scale and rotation on the worker before and after capture. A changed
or missing display requires selecting a new region; it never falls back to another
display. Canceling before completing a selection preserves the previous area.
Canceling an editor opened after quick-region selection keeps that already chosen
rectangle, while producing no image output. Quitting forgets the rectangle.

The native GPUI workspace has three appearances: **Dark** (neutral charcoal surfaces, grayscale controls and minimal decoration); **Oldschool** (compact task navigation, blue selection, colorful function icons and square controls); and **Classic**, the default (One Dark workbench colors with a slim titlebar and dense controls; editor `#282c33`, panels `#2f343e`, accent `#74ade8`). The window title bar is Kit `TitleBar` and follows the selected appearance. Choose one under **Settings → General → Appearance**. Changes apply immediately across the control window, editor, text inputs and region guide. Appearance saves on a worker alongside the capture folder; failures restore the previous theme and show an error. New installations, settings without a theme, and retired or unknown theme values use Classic. A saved choice is preserved; settings saved while Dark was the default stay on Dark. Annotation colors and exported image pixels are independent of the UI theme.

**New screenshot** freezes the display and keeps the selection open for adjusting and annotating. **Capture** opens a menu with region, window, display, all displays, the last region, delayed captures and exact pixel regions. **Upload** sends the latest screenshot, any file or the clipboard and shows earlier uploads. **Tools** copies text or a QR code from the screen, picks a color, measures pixels, pins a region above other windows, and opens, pastes or adds images. On Windows it also takes [scrolling captures and records video or GIF](docs/desktop-tools.md). **After capture** chooses between copying, saving and opening the editor; **Upload to** switches the destination. Capturing uploads on its own only after you turn on **Upload after capture** in Settings.

**Images** is the home page: a searchable grid with a panel for the chosen image. Click to choose, double-click to edit a copy, right-click (or **⋯**) for copy, upload, text, QR code, SHA-256, file actions, export, relink and **Remove from library**, which keeps the file. Reading text uses the recognition built into Windows; other systems need an installed `tesseract`. Switching pages cancels stale history/preview requests and releases their data; active uploads continue.

Use **Ctrl+N** for a new annotated screenshot, **Ctrl+K** to search every command, **Ctrl+1** for Images, **Ctrl+2** for the upload history, **Ctrl+3** for exact regions, and **Ctrl+,** for Settings (Command on macOS). In the image grid, the arrow keys choose, Enter edits, Ctrl+C copies and Delete removes from the library. The control window starts at 1060×760 logical pixels with a 680×480 minimum. Compact windows keep their content at its natural height and scroll, rather than squeezing controls. Kit components share the same semantic theme. Lucide icons are bundled locally; no remote fonts, webview or JavaScript runtime is used. Design and verification notes are in [the UI redesign notes](docs/ui-redesign.md).

The overlay and standalone editor share one icon toolbar: Select/Crop, drawing, labels/highlighting, privacy effects, then Undo/Redo and reset. A second row shows only the options of the current tool or selected mark. Buttons carry accessible labels, visible keyboard focus and tooltips with shortcuts. On a frozen capture **Copy**, **Save**, **Save and copy** and **Upload** sit beside the selection; in the standalone editor they are in the footer next to zoom and rotation. **Ctrl+C** copies, **Ctrl+S** saves and **Enter** copies when no button has focus. The toolbar measures its height and reserves image space in the standalone editor. Controls use a selected subset of bundled Lucide icons. The document canvas and bounded source-label editor remain application-owned so image/undo/byte limits are preserved. The native `editor_toolbar_visual_probe` explicitly creates synthetic pixels and captures only its own editor window at two sizes into `target/ui-preview`; it never captures another application's content or changes the clipboard.

Open the control window with `cargo run --locked -p screenshots` (on Windows, `-- --tray` starts only the tray icon). The home screen offers region selection, primary/all displays, individual displays and window capture. The last capture has a bounded preview, recopy and **Show file**. Technical controls are under **Diagnostics**.

New captures use the user's Pictures/Screenshots folder by default (application config storage is the fallback if no Pictures directory is available). **Change folder…** opens the native directory picker and persists the selection in the platform application's `settings.json`. A canceled or failed change preserves the previous folder. **Export settings** writes appearance, folder, shortcuts, output profile, per-task output, region presets, JPEG quality, Save as format, filename template, capture delay, per-task destination names, strip-metadata-on-upload choice and the capture/Library format catalog to a JSON file you choose; existing files are never overwritten. **Import settings** applies the main settings and the optional format catalog from such a backup; older backups preserve the current catalog. If the format write fails after main settings are saved, the result reports that partial apply and the observed catalog state. If the backup folder is missing, the active save folder is kept. Upload destinations, history, images and secrets stay out of the file. Import never starts an upload. Settings load/save run on workers; capture is disabled while settings are loading/changing. Existing files under `target/captures` are left in place. Hardware tests keep their isolated test directories and do not read or alter user settings.

Normal captures, quick captures and direct editor saves default to PNG. The separate [capture/Library format catalog](docs/capture-library-formats.md) also supports JPEG with explicit quality, lossless WebP and explicitly lossy WebP. Configure it with the headless `screenshots formats` commands; no new UI controls are added. JPEG rejects transparency before publication. Library Preserve copies existing compressed bytes; Convert is an explicit new encoding. Save as keeps its separate filename/quality preferences. Clipboard copy continues directly from finalized pixels.

**Settings → Capture filename template** customizes automatic capture names, including
edited/selected captures. For example, `Shot-{date}_{time}` uses the local save date/time.
Use letters, digits, spaces, `-` or `_` and those two tokens; paths/extensions are
not allowed. A unique suffix and the configured capture extension are appended (`.png` by default). Click **Save filename
template** to apply; an empty value restores default names. Existing files and
manual **Save as** names are preserved.

**Add → Open image in editor…** opens PNG, JPEG, WebP, supported truecolor BMP or
[supported classic TIFF](docs/tiff-input.md) directly in the editor without
importing it. The original file stays unchanged; Copy/Save remain explicit actions.
BMP support has [explicit header/size restrictions](docs/bmp-input.md). TIFF is
limited to one uncompressed RGB8 or straight-RGBA8 image in top-left chunky
strips; this adds no picker control or TIFF editor-output preference.

**Save as (.png / .jpg / .webp)…** exports the latest finalized capture through a
native save dialog. Choose the format by filename: `.png`, `.jpg`/`.jpeg` or
`.webp`. **Settings → Default Save as format** controls the suggested filename and
the format added when no extension is entered (PNG by default). An explicit
extension overrides that preference. Set JPEG quality from 1 to 100 under
**Settings → JPEG export quality** (default 90; click **Save quality** to apply).
JPEG requires opaque pixels; choose PNG or lossless WebP to preserve transparency. JPEG/WebP Save as exports are
copies: they keep the current image and Library unchanged. PNG exports retain
the existing save/history behavior, and already saved PNGs stream without decoding
or re-encoding. Unsaved captures export directly from retained pixels.
Existing files are never replaced, including after native overwrite confirmation.
Cancel/error preserves the source, clipboard and default folder; Quit waits for
active export. Direct capture and editor Save actions use the separate capture policy above.

Under the latest capture, **Save as size** offers **Original**, **50%**, **25%**,
**Custom width**, **Custom height** and **Exact dimensions**. A custom axis accepts
physical pixels up to the corresponding source dimension; the other axis follows
the aspect ratio, rounded up. Exact dimensions sets both axes and can change the
aspect ratio. Upscaling is rejected.
Smaller sizes reduce both dimensions, rounding up to whole pixels, and are always
export copies — including PNG. The current image, Library and clipboard stay
unchanged. Choose Original for the usual full-size save behavior. This choice is
for the current app session; it does not resize the editor canvas or quick captures.

**Upload image** sends the last saved PNG, JPEG or WebP, or the latest in-memory capture if nothing was saved, only after you explicitly click the button. The editor **Upload** action flattens the current document to PNG, keeps it in memory, and does not write a library file or copy the clipboard. First use **Settings → Upload destinations → Open profile…** with a JSON file based on [the destination example](docs/upload-destination.example.json), replacing its placeholder URL with your service. **Import ShareX…** loads a documented [`.sxcu` subset](docs/upload-destination.sharex.example.sxcu) (HTTPS ImageUploader, POST multipart, [POST JSON](docs/upload-destination.sharex-json.example.sxcu) or PUT binary, `{json}` / `{header}` / `{response}` / `{responseurl}` / [ `{regex:pattern}` ](docs/upload-destination.sharex-regex.example.sxcu) / [ `{xml:xpath}` ](docs/upload-destination.sharex-xml.example.sxcu) with an optional [HTTPS prefix/suffix](docs/upload-destination.sharex-composed.example.sxcu), [ThumbnailURL/DeletionURL](docs/upload-destination.sharex-extras.example.sxcu), Headers, Parameters, Arguments and Body JSON Data string maps) into this session only; `{base64}` is the only JSON file placeholder, and secrets plus `{input}`/`{filename}`/RegexList/lookaround/`{xml}` without a path/`{xml:input|xpath}` are rejected. The JSON `Data` object and bare `{base64}` placeholder are a local extension: official ShareX image/file uploaders accept multipart or binary bodies, and their JSON/XML text uploader uses a string `Data` template. These JSON-body profiles are not interoperable ShareX image profiles. **Export ShareX…** writes the local supported profile representation for the current session destination; secrets and credential references stay out of the file and existing files are never overwritten. By default this uploader sends a multipart POST. A [PUT destination](docs/upload-destination.put.example.json) uses method: "PUT" to send the admitted image directly with its actual image MIME and a known Content-Length; field is only used for POST and defaults to file. PUT sends If-None-Match: * so a conforming server rejects an existing target with HTTP 412. Configure a fresh resource URL for each new file; server enforcement must be verified for your endpoint. Unsupported method names are rejected. Configure the field name and choose a JSON pointer, a [plain-text response](docs/upload-destination.text.example.json), a [response header](docs/upload-destination.header.example.json), a [regex](docs/upload-destination.regex.example.json), or an [XML path](docs/upload-destination.xml.example.json) for the returned HTTP(S) link. For text/header/regex/xml mode omit json_pointer; supplying both is rejected. Text responses may have leading/trailing whitespace. Header names are case-insensitive; missing or repeated link headers are rejected. Header mode requires a successful HTTP status and does not follow redirects or read the response body. A regex pattern is 1–256 bytes, compiled in linear time; `group` is an index 0–8 or a name, and a missing match fails the upload. Lookaround stays rejected. An XML path is 1–256 bytes, starts with `/`, and is a bounded XPath subset (child steps, `[n]`, optional `@attr` or `text()`); DTD, `//`, `*` and `{xml:input|xpath}` stay rejected. For PUT endpoints returning no link, use [request-URL mode](docs/upload-destination.put-status.example.json): response type request_url returns the configured resource URL only after HTTP 200, 201 or 204. It rejects POST, 202/pending results, redirects and failures. This is a storage address, not a guarantee of a publicly readable share link; configure a direct file URL and use server-provided links when your service creates separate sharing addresses. For a response like {"url":"https://host/image"}, use /url; nested responses can use /data/url. JSON numbers are accepted as decimal text. When the service returns only an id, set [link_prefix and link_suffix](docs/upload-destination.composed.example.json) so `/id` plus `https://cdn.example/` and `.png` becomes the share link; the composed URL must keep the prefix origin. Optional [thumbnail and deletion parsers](docs/upload-destination.extras.example.json) reuse that JSON-pointer, text, header, regex or XML subset. A successful upload shows them for **Copy thumbnail** and **Copy deletion** in this session only; they are not stored in upload history, and the app never fetches the thumbnail or calls the deletion URL. PUT request-URL mode cannot combine with extras. A configured extra that is missing from the response fails the upload. A loaded destination initially stays in memory for this session. **Remember** saves the validated, credential-free profile beside the app settings as the current destination; it is restored on a worker when the control window is first opened after restart. **Save named…** stores the current session destination under a 1–64 byte name in a separate catalog of at most 16 profiles (`upload-destinations.json`); saving the same name replaces it. **Use** applies a saved name to this session only. **Per-task destination** assigns a saved name to Primary display, Quick region, Capture and annotate, Active window, Repeat last region or Active display; starting that capture applies the name to this session only and never starts an upload. Empty keeps the current session destination. **Remove** deletes only that catalog entry and leaves the session destination, the remembered current file and OS credentials unchanged. **Forget destination** still leaves named destinations in place. **Export configuration** writes the session destination and named catalog to a JSON file you choose ([example](docs/upload-configuration.example.json)); secrets stay out of the file and existing files are never overwritten. **Import configuration** replaces the remembered current destination and named list from such a backup; it does not copy OS credentials, settings.json, history or images. Capture/hotkey readiness never waits for it, and restoring never starts an upload. **Forget destination** disables uploads immediately and removes the saved profile. If removal fails, the UI reports that it may return after restart. **Set up destination** can create a credential-free POST or PUT endpoint without a JSON file. On Windows, **Save credential** then stores a Bearer, API-key or Basic secret in Credential Manager for that HTTPS origin; the destination file keeps only a non-secret reference. **Remove credential** deletes that OS secret and makes the session destination anonymous; **Forget destination** still leaves the OS secret in place. **Test destination** sends a throwaway 1×1 PNG through the same path without recording history or changing the last capture; the server may keep that test image. A successful test shows the returned link for **Copy link**; failure keeps the previous link. It supports anonymous endpoints and [Windows Bearer/API-key/Basic credentials](docs/upload-authentication.md), HTTPS by default and anonymous HTTP only with explicit allow_http: true. Credential profiles reference a generic Windows credential bound to the HTTPS origin. Omit authentication for legacy Bearer behavior, or set authentication: "api_key" for X-API-Key, or authentication: "basic" for a stored username/password. Credentials are never stored in JSON. A destination JSON may include up to 8 custom request headers (1–64 byte names, 1–256 byte values, no `{` `}` `$` templates). Authorization, X-API-Key, Cookie, Content-Type, Accept-Encoding and other transport names stay reserved for credentials and the existing request path. It may also include up to 8 query parameters in `query` (1–64 letter/digit/`_`/`-` names, 1–256 byte values, no templates). Names such as `api_key`, `key`, `token` and `password` stay reserved. The URL field still rejects embedded query strings and fragments; parameters are appended only when sending, and the composed URL stays within 2,048 bytes. Extra POST multipart text fields live in `form` (same name/value bounds and reserved names, at most 8, and they cannot reuse the file field). PUT destinations reject a nonempty `form` map. JSON request bodies live in `json` ([example](docs/upload-destination.json.example.json); same name bounds, at most 8, POST only, exactly one value `{base64}` for STANDARD base64 of the transmitted image). Extra form fields and JSON bodies cannot be combined. PUT destinations reject a nonempty `json` map. Embedded URL credentials and proxies are not supported in this slice; unknown JSON fields are rejected.

Uploads stream the saved PNG/JPEG/WebP without image decoding, preserve its existing bytes/metadata unless **Strip metadata on upload** is enabled, and use a generic screenshot filename with the admitted format extension and MIME for multipart POST (PUT has no multipart filename). **Strip metadata on upload** is a saved setting (default off). When enabled, saved-file uploads decode with managed color/orientation on a worker and emit a metadata-free PNG with PNG MIME; the original file is unchanged. Editor **Upload** and unsaved captures already send pixels only. This is not forensic deletion, and Library Preserve copies stored bytes while configured Convert explicitly re-encodes. JSON destinations read the admitted or sanitized image representation once, encode STANDARD base64 into the `{base64}` field and send `application/json` with a known Content-Length. No upload occurs during capture/editing. The upload status reports bytes prepared for the request, with at most four intermediate updates per second plus start/end. Once all request bytes are prepared it shows Awaiting server response; this does not claim server receipt or success. Updates are event-driven, coalesce to the latest value and add no polling timer. **Cancel upload** stops the request; a server may already have received the image, and cancellation does not remove remote files. Redirects and retries are disabled. The upload has 5-second connect and 60-second overall deadlines, a 1 MiB response cap and one active job. A returned link is displayed but never automatically opened or copied; **Copy link**, **Copy thumbnail** and **Copy deletion** explicitly change the clipboard. Other authentication methods remain pending. Linux Secret Service and macOS Data Protection Keychain adapters are implemented; native store/signing acceptance remains open. Non-Windows credential setup is available through the headless credentials command; the existing credential-entry UI remains Windows-only. **Upload history** retains successful links locally across restarts, with source filename, destination origin and date. It loads only on request, 20 rows per page with **Latest**/**Older**. **Copy link** explicitly changes the clipboard; **Remove entry** removes only local metadata and never contacts the provider or deletes remote files. Full source paths and image pixels are not stored in upload history. Returned links, including signed query strings, are stored as-is in the local application database; forgetting a destination does not erase these entries. History-write failure is reported separately and keeps the successfully returned link available.

**Region in 3 seconds** starts a cancellable countdown before freezing the desktop, useful for opening menus first. Use **Cancel countdown** or Escape while the control window has focus. Closing the control window or quitting cancels the pending countdown. Other captures and folder/export actions are blocked during the delay. Its task is dropped on cancellation; no periodic timer remains when idle.

**Capture history** shows saved captures across restarts, 20 entries per page. Choose **All**, **Captures** (app-saved outputs, including exports) or **Imports** (manually added PNG/JPEG/WebP references). **Older** and **Latest** stay within the selected filter; changing filters starts at the latest page. Filters remain responsive during a page fetch, cancel obsolete requests and coalesce to the latest choice; they are disabled during history writes/import selection. Hiding history releases its loaded rows and cancels outstanding fetches; reopening loads the latest page of the remembered filter. Use **Older** and **Latest**, then **Open**, **Show file**, or **Copy** on an entry. **Remove entry** removes only its history metadata and keeps the image unchanged. Use **Select** on rows or **Select all** for the current page, then **Remove selected** to remove up to 20 references atomically; **Clear selection** resets the selection. Changing pages/filters or hiding history clears selection. Bulk removal reports the actual count and keeps all image files; a database failure rolls back the entire batch. Copying runs on a worker with the same decode/size limits as last-capture recopy; it does not change the selected last capture. It records newly saved captures and Save As exports; existing image folders are not automatically imported. The local SQLite database stores metadata and file references, not image blobs. Opening/filtering history uses indexed SQLite keyset queries (at most 21 metadata rows, including lookahead); listing does not decode images or scan folders. After a page is shown, at most one worker decodes visible-row thumbnails and keeps only those 20. The source index is added by a non-destructive schema migration. The search field matches word prefixes in file paths/names, stored dates (for example 2026-11) and sources; all words must match. It is case-insensitive and accepts up to 16 words/512 UTF-8 bytes. Escape clears search. Filters and Older/Latest stay within the query; hiding history clears it. Search uses a lazily migrated FTS5 index, cancels obsolete queries and retains the same 21-row limit; it never reads image files. Arbitrary substring and OCR search remain pending. **Relink image…** lets you point an entry at a moved or replacement PNG, JPEG or WebP through the native picker. It preserves the entry ID, date and original source category, updates dimensions, and never changes image files. Duplicate exact paths, invalid image headers and stale entries are rejected. Canceling leaves history unchanged. This is an explicit reassignment, without automatic content matching or folder scanning; automatic reconciliation and retention controls remain pending. Database errors are reported separately from image save results.

**Upload image** on an entry in Capture history manually uploads that saved file to the currently loaded destination. It works for app captures and imported PNG/JPEG/WebP files, preserves the current last capture, and uses the same single-upload limit, cancellation, progress and upload history as Upload image. The file path is captured at the click; browsing another page afterward does not redirect the upload. Stored bytes and existing metadata are sent unless **Strip metadata on upload** is enabled. Use **Edit a copy** and save it first when you need a newly edited image.

**Preview** on a history entry shows an aspect-preserving image up to 400×240 pixels without opening another application. The visible library page also loads those thumbnails automatically, one at a time, and keeps only the current 20. Clicking a name expands the cached image when it is ready. **Hide preview** closes the expanded view and keeps the page cache; changing pages/filters/search or closing history releases both. Preview never changes the image, clipboard or history and uses the existing image-size limit. Decoding temporarily holds the full source image. Next-page prefetch is not included.

Saved-PNG loading for preview, recopy, saved-image editing and pixel re-export
now uses [regular-file and fixed-extent admission](docs/saved-png-admission.md):
8 bytes to 272 MiB encoded, with native decoded bytes and final RGBA each
checked against 256 MiB before pixel decoding. It streams one opened handle
without a full encoded snapshot and preserves saved-image orientation.
Decoder/conversion scratch is additional; these bounds are not a total-memory
or native-call timeout guarantee. The current optimized workspace checks pass; native/resource acceptance
remains separate. JPEG/WebP saved input, direct Open image and sanitized history export use
32 MiB input limits.

The integrated [thumbnail cancellation follow-up](docs/image-cancellation.md) stops obsolete reduction work and preserves job admission/Quit
cleanup until completion. This changes worker control flow, not the design or
controls; current optimized regressions pass, while codec/native I/O still
cannot be interrupted mid-call.

**Export selected…** copies up to 20 selected history images into a folder chosen through the native picker. The Library format catalog defaults to Preserve: admitted PNG/JPEG/WebP bytes and metadata are copied exactly, with extensions corrected to the actual kind. An explicit configured Convert policy instead encodes the selected format without changing originals. Existing targets or duplicate filenames are reported as failures; no file is overwritten. **Cancel export** stops remaining work and discards the unfinished copy while keeping completed ones. The result reports exported/failed/not-exported counts. Preserve streams bytes on one worker without decoding pixels; explicit conversion decodes on that worker and leaves originals, clipboard, last capture and history unchanged. A confirmed export may continue while history is hidden; quitting requests cancellation and waits for cleanup.

**Add images…** inside Capture history adds references to up to 100 selected existing PNG, JPEG or WebP files through the native picker. This is useful for older files under `target/captures`. It checks actual format magic, headers and the decoded-size admission limit without decoding full image frames; it does not copy, move or alter originals. Exact paths already listed are skipped. The result reports added/existing/skipped counts and up to three file errors. Valid selections are committed in one metadata transaction; invalid files are skipped with errors. Moving or deleting an original later makes its history reference unavailable. Import admission checks headers only. Thumbnails, editor loading, copying and explicit converted exports decode pixels later on a worker.

**Edit a copy** opens the last capture or a selected history entry (including imported PNG, JPEG and WebP images) in the basic editor. Drag rectangles over sensitive content; **Undo** removes the last rectangle, **Redo** restores it, and **Reset** clears crop, annotations and undo/redo state. A new rectangle after Undo discards the redo branch. Editor shortcuts: Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y (Command+Z / Command+Shift+Z on macOS). **Save and copy** renders finalized pixels on a worker, copies those pixels and independently saves a new image in the configured folder using the capture policy and matching extension. Clipboard and save results are reported separately. Existing original files and history entries remain unchanged and may still contain sensitive content; the editor states this explicitly. **Cancel**/Escape closes without exporting. Quit discards unexported editor changes. The first tool supports up to 100 rectangles, fits the image to the window and cancels an in-progress drag on resize. Annotation undo stores rectangle metadata, not full-image snapshots. New captures wait until editing is finished or canceled. The UI and interaction design remain provisional.

**Frame** in the editor draws rectangular shapes in **Outline** or **Filled** mode, with 1/3/6/12 px source-pixel width for outlines. Choose Red, Yellow, Green or Black; the selected color applies to new frames. Frames, redactions and crop share Undo/Redo and the combined 100-annotation limit. The preview and image export use the same four border segments. Frames are drawn below opaque redactions, and crop excludes all pixels outside the selected output. Frame-only exports use `annotated-<uuid>` with the configured capture extension. No raster image is copied while placing a frame.

**Duplicate** in Select, or **Ctrl+D** (**Cmd+D** binding on macOS), copies the selected frame, arrow, ellipse, highlight, pen stroke, text/number, blur, pixelation or redaction. It selects the copy and offsets it by ten source pixels where possible, moving inward near image edges; a full-image mark can remain in place. Drawing copies enter the front of the drawing stack, while source effects and opaque redactions retain their fixed stages. One Undo removes the copy and Redo restores it. Text/pen assets stay shared, and duplicated numbers keep their text without advancing or renumbering the sequence. The action is disabled during a drag, text draft or text preparation and at the combined 100-mark, pen-point or cumulative text export-mask limit; the toolbar explains resource-limit failures. It creates no new pixel buffers, textures, preparation jobs or clipboard/file changes.

**Hold Shift while drawing** to make a square Frame/Highlight/Redact/Blur/Pixelate/Crop region or a circular Ellipse, and to snap Arrow direction to horizontal, vertical or 45-degree diagonals. The starting corner/tail stays anchored and the result is clamped to source-image bounds. Constraints use source pixels, including fractional zoom and unequal display mapping. Pressing or releasing Shift during a drag updates its preview without moving the pointer; the Shift state at mouse release determines the committed geometry. Releasing Shift restores free drawing. Existing-mark move/resize and Pen behavior are unchanged. Undo/Redo records the finished geometry as usual; there is no extra image work, memory buffer or timer.

**Outline / Filled** applies to new Frame and Ellipse marks or to an existing shape in Select. The choice becomes the creation style for subsequent rectangles/ellipses. A mode change is one metadata-only Undo/Redo step; color, order, dimensions and the stored outline width are retained. Width controls are disabled while Filled is selected and become available again in Outline mode. Filled interiors can be selected directly, while outlined shapes are picked at their borders. Move/resize, recolor, duplicate, delete, Shift squares/circles and the shared 100-mark/100-undo limits work in both modes. A filled rectangle uses one GPU rectangle, and a filled ellipse uses its existing outer contour; no bitmap/texture/job is added. Use the dedicated Redact tool for sensitive information.

**Width** is shared by Pen, Frame, Ellipse and Arrow: choose **1, 3, 6 or 12 source pixels** (default 3) before drawing, or select an existing mark and use the same controls. The choice also becomes the width for subsequent drawing marks. Changes support Undo/Redo without pixel snapshots or image work, and moving/resizing/recoloring retains the mark width. Arrow heads scale with width and adapt to short arrows; picking follows the same visible arrow polygon used by preview/export, including wide heads. Hollow frame/ellipse picking follows the chosen inset border. Opaque redactions and filled highlights do not expose stroke width.

**Arrow** draws from the drag start toward the release position, including horizontal, vertical and reversed drags. It shares Red/Yellow/Green/Black with Frame, crop clipping and the combined 100-annotation/100-undo-step limits. Preview and raster export use the same polygon vertices. Arrows follow the shared annotation order below opaque redactions. Arrow export temporarily allocates one output-sized premultiplied RGBA overlay with a source-clamped one-pixel raster gutter for crops in addition to the final output buffer, composites it onto straight RGBA while preserving untouched pixels, then releases it before encoding/clipboard work. The gutter is limited to 4 MiB within the existing active-image scratch allowance; no updated latency/memory acceptance is claimed from unit tests.

Editor view controls: **+ / −** zoom, **100%** maps an image pixel to a physical display pixel using the window DPI, and **Fit** restores the centered full-image view. Use the wheel/trackpad to pan enlarged images, Shift+wheel for horizontal movement and Ctrl+wheel to zoom at the pointer. Panning is clamped to the image edges and disabled during an annotation drag. Zoom/resize cancels an unfinished drag; document coordinates, undo history and export dimensions are unaffected by view changes. The workspace clips the enlarged image below the toolbar. Zoom uses the existing texture and adds no decoded image copies or background work.

**Ellipse** adds red/yellow/green/black ellipses in **Outline** or **Filled** mode, with a 1/3/6/12 px source-pixel inset border for outlines. Very small ellipses become filled when no interior remains. Preview and export share bounded polygon contours (32–256 segments per contour), crop clipping and the existing output-sized raster overlay. Ellipses participate in the same 100-annotation limit and Undo/Redo. Pen strokes, highlights, frames, ellipses, arrows and text follow creation/reordering order; opaque redactions remain above them. Outline mode leaves the interior visible; use Redact for sensitive content.

**Capture and annotate** opens a frozen fullscreen editing overlay. Drag an area or click a window; then drag its edges to resize, its inside to move, or right-click to select again. All tools work directly on the desktop preview before final output. **Move toolbar** switches the toolbar between the top and bottom so every part of the image remains reachable. The source stays in RAM: opening, cropping, annotating or canceling creates no image/history entry and does not change the clipboard. **Copy** exports pixels to the clipboard; **Save** publishes the configured capture format and a history entry; **Save and copy** does both. Without a crop, explicit output uses the entire captured display. Cancellation preserves the previous last-capture state. The existing **Select region** action retains its immediate save/copy behavior.

On Windows, **Ctrl+Shift+E** and the tray's **New screenshot** action open this overlay without the control window. One display is edited per session: the monitor under the pointer, with the primary display as fallback. Ctrl+Shift+S/R retain their immediate capture behavior. Each shortcut registers independently and unavailable shortcuts appear in the status line. The overlay reuses its worker-prepared image; annotations and undo store geometry rather than full-image snapshots. Canceling or finishing output without an open control window removes the overlay and detaches graphics again. A short real-desktop regression checks cancellation, no image/database output, unchanged clipboard and no remaining GPUI windows. Mixed-DPI interaction and physical input/presentation performance still require manual acceptance checks.

**Select** picks existing redactions, frames, arrows and ellipses in the overlay and standalone editor. A cyan outline identifies the selected mark; drag it to move it within the image, or use **Delete**, Delete/Backspace to remove it. Hollow frames/ellipses are selected at their outline. Selection follows the existing visible layer order. Movement is previewed from metadata and becomes one undo step on release; deletion is undoable too. Clicking empty space deselects. Selection outlines and handles are never exported. Drag one of the four corner handles to resize a redaction, frame or ellipse; drag either endpoint handle to change an arrow. The opposite corner/endpoint stays fixed. Rectangle dimensions stay at least one source pixel, arrow endpoints stay distinct, and changes remain within the source image. Handle sizes remain constant on screen while zooming. Like movement, resizing previews metadata only and commits one undo step on release.
Editor/overlay keyboard tools: **V** Select, **X** Redact, **C** Crop, **R** Frame, **A** Arrow and **E** Ellipse. Tool changes discard an unfinished drag. In Select mode, arrow keys move the selected mark by one source-image pixel; **Shift+arrow** moves ten pixels, independent of zoom/DPI. Moves clamp to image boundaries and remain undoable. Control/Alt/Command/Windows combinations keep their existing meanings. The palette (red, orange, yellow, green, blue, white, black) in Select mode shows and changes the selected frame/arrow/ellipse color, with Undo/Redo; selecting the same color adds no undo step. Opaque redactions remain black and cannot be recolored. The chosen color also becomes the color for new marks.
**Pixelate (P)** works in the frozen overlay and standalone editor. Choose it, then drag a region after the one-time background preparation completes. Pixelate regions share Select, move/resize, Delete and Undo/Redo, and count toward the combined 100-mark limit. The effect uses fixed 16-source-pixel blocks aligned to the original image; moving a region reveals the blocks at its new position. It affects source pixels below frames, arrows, ellipses and opaque redactions. It does not pixelate those annotation layers. Pixelation is visual obscuring, not reliable removal of sensitive information; use **Redact** for that.

A source-aligned color grid is computed once per editor document on a worker, using alpha-weighted colors. Preview uses a single BGRA image bounded to 2048 pixels per side (at most 16 MiB), clipped to each region, with no rerasterization during dragging. Large-image preview can have softer block boundaries than the full-resolution export. The grid is retained outside undo states; no new image copies are stored per edit. Closing cancels preparation and removes its atlas image. Export flattens source-aligned blocks at full resolution, clips them to the crop and merges overlapping regions so each affected output pixel is written once. It never saves the unedited original as an intermediate step.
**Blur (B)** adds source-aligned, alpha-weighted 17x17 box blur in the frozen overlay and standalone editor. Choose it and drag after the one-time worker preparation completes. Blur regions share Select, move/resize, Delete, keyboard nudges and bounded Undo/Redo. The effect reads original pixels around the region/crop, so resizing or cropping does not introduce seams. Overlapping Blur regions do not increase blur strength. Pixelate takes priority where both source effects overlap; vector marks and opaque redactions remain above both effects. Blur is visual obscuring, not reliable removal of sensitive information; use **Redact** for that.

Blur preparation retains one preview bounded to 1024 pixels per side (at most 4 MiB). Preview samples the same full-resolution kernel used by export, though downsampling can soften its displayed detail. The separable streaming implementation uses a 288 KiB row buffer instead of a full-resolution filtered copy. Pixelate and Blur preparations share one active job and one latest pending request; closing cancels preparation and drops both optional atlas images. Export processes the union of Blur regions, clipped to the chosen output, off the UI thread. No PNG or disk handoff is used.
**Number (N)** places sequential text step markers (`1.`, `2.`, `3.`, ...) with one click in the frozen overlay or standalone editor. Choose 16/24/36 source-pixel text size, Red/Yellow/Green/Black and optional **Bold** / **Italic**. The tool stays active for the next click; the counter advances only after successful placement and is restored by Undo/Redo together with the mark. **Restart at 1** starts a new sequence at 1 without changing existing labels and is itself undoable. Deleting or editing a placed label does not renumber other labels. Select a number to move, resize, reorder, delete or use **Edit text**. Numbers share the existing text asset/memory and 100-mark limits; rendering runs on the existing worker with cancellation, and export uses the normal flattened text path. These are plain numbered labels, without circular badges. Wait for preparation to finish before the next click; no click backlog is created.

**Text (T)** adds labels with up to four lines and 512 UTF-8 bytes total directly in the frozen overlay and standalone editor: click the image, type, choose 16/24/36 source-pixel type size, Red/Yellow/Green/Black and optional **Bold** / **Italic**, then **Enter** or **Apply text**. **Shift+Enter** adds a line break; there is no automatic line wrapping. Blank and trailing lines are preserved. The text block must still fit the existing 1024×128-pixel glyph mask; use fewer lines or a smaller font when it is too tall. **Escape** first cancels the text draft. Use **Select → Edit text** to change an existing label; moving, resizing, deleting, keyboard nudges and Undo/Redo use the shared document model. Use **Select → Edit text** to change font style on an existing label or number, then Apply text. Bold and Italic may be combined and are applied when the label is prepared. Resizing scales the prepared mask; applying size/style changes prepares native glyphs again. Style edits support Undo/Redo, and duplicates retain their shared styled assets. Native shaping/rasterization stays on the existing worker with the same memory/job limits. Pending drafts are never silently exported. The input grows to four rows and supports Unicode/UTF-16 native composition, row-aware pointer/IME caret geometry, grapheme-aware navigation/deletion, Up/Down, line Home/End, Ctrl/Cmd+Home/End for the whole block, selection, clipboard shortcuts and bounded input Undo/Redo. CRLF/CR paste and composition text normalize to LF with matching UTF-16 offsets. Adding a fifth line is rejected without changing the text or undo history. Manual typing/IME and mixed-DPI acceptance remain open.

Labels use the existing native GPUI font system and system UI font/fallbacks, without loading another font runtime. Shaping and monochrome coverage rasterization run on a worker; preview and export share the same immutable mask. Emoji are monochrome in the chosen ink color. The worker deliberately avoids the Windows color-glyph path because it drives the UI's shared D3D immediate context. Glyph work is serialized with effect preparation, canceled/stale-checked on close or text cancellation, and never runs on every mouse move. Text is limited to 512 UTF-8 bytes total and a 1024×128-pixel prepared mask. Labels that cannot fit the image report an error. The document admits at most 200 retained text assets / 4 MiB of combined masks and BGRA previews; unreachable assets are pruned before admission and Reset/close drops their atlas images. Undo shares assets; it never copies screenshot pixels. Text follows the shared annotation order below opaque redactions. Only flattened pixels reach encoded image/history/clipboard output; editable text is not written as extra image metadata.
**Layer order:** new pen strokes, highlights, frames, arrows, ellipses and text appear above earlier drawing marks. In **Select**, use **Bring forward** / **Send backward** to move the selected mark by one layer. Selection, live drag previews and flattened export use the same order. Reordering is undoable, changes metadata only and does not create image copies or jobs. Controls are disabled at the front/back boundary and for source effects/redactions. Blur and Pixelate remain source effects below drawing marks; opaque Redact remains the final layer. Editing a text label retains its layer position. Removing a mark updates the remaining references, including through Undo/Redo.

The ordered exporter reuses one lazily allocated output-sized vector layer, with a one-pixel crop gutter clamped to the source bounds. The gutter keeps antialiasing at crop edges consistent with the full-image result; its additional bytes count against the existing scratch allowance and are capped at 4 MiB. Extreme long/narrow crops exceeding that cap report an error before vector allocation. Before a frame or text label is painted directly, only its touched region is composited and cleared in that layer; remaining vectors are flushed once at the end. This preserves straight-alpha text/color handling without allocating an image per layer. The shared text/highlight/spotlight compositor uses exact short paths for opaque ink and fully transparent/opaque destination pixels, reducing export CPU work without extra buffers or jobs. Fixed Blur/Pixelate source-effect order remains a separate release gate for arbitrary effect ordering.
**Spotlight (S)** keeps a rectangular focus area clear and dims the surroundings in the frozen overlay or standalone editor. Drag its focus area; hold Shift for a square. The default is Black at 75% opacity; choose 25/33/50/75/100% and a palette color for a tint. Select inside the focus rectangle to move/resize, recolor, change opacity, reorder, duplicate or delete it, with Undo/Redo. It shares the 100-mark limit with other annotations. A spotlight follows the drawing stack: earlier marks can be dimmed, later marks remain above it, and multiple spotlights compose in order. Opaque Redact always paints last; use Redact for sensitive content. The preview uses at most four non-overlapping GPU rectangles, with no bitmap, texture, mask or preparation job. Export blends only those clipped areas into the final output, keeping the focus unchanged. The shared palette now also includes Black for other colored drawings and text.

**Highlight (H)** draws a translucent filled rectangle directly in the frozen overlay and standalone editor, using the current Red/Yellow/Green/Black palette color. Choose **Opacity: 25%, 33%, 50%, 75% or 100%** (default 33⅓%); the same controls in **Select** update an existing highlight with Undo/Redo. Translucent highlights leave content readable; use Redact for sensitive information. Select a highlight to recolor, move, resize, delete, nudge or move it forward/backward in the shared drawing order. All changes support Undo/Redo and share the combined 100-mark limit. New highlights inherit the current drawing color and highlight opacity; choose Yellow for a conventional marker color. The preview is one GPU rectangle and needs no bitmap/cache or background preparation. Export blends only the clipped region into the final image using the same straight-alpha ink compositing as text, flushing earlier vector pixels where required. Opaque redactions still paint last.
**Line (L)** draws a straight stroke in both the frozen overlay and standalone editor. Drag between endpoints; hold **Shift** to snap horizontal, vertical or 45-degree directions. It uses the same color palette, 1/3/6/12 source-pixel widths, flat caps and Select/Undo/Redo/duplicate/reorder behavior as Pen, with exactly two shared points and no arrowhead. Lines count toward the combined 100-mark and 8,192 pen-point limits. A zero-length drag creates no mark. Select shows two endpoint grips for lines and other two-point strokes. Drag either end to reshape/reorient it on the source-pixel grid; color and width remain unchanged. A collapsed line is rejected, and each completed drag is one Undo step. Longer freehand strokes and dots keep bounding-box handles; separate numeric-angle rotation controls are not added.

**Pen (D)** adds freehand strokes directly in the frozen overlay and standalone editor. Drag to draw and release to commit one undo step; clicking creates a small square dot. Ink uses the current Red/Yellow/Green/Black palette with **Width: 1, 3, 6 or 12 source pixels** (default 3), flat ends and beveled joins. The same width controls in Select change existing strokes with Undo/Redo, retaining shared point assets. Select near the ink to recolor, move, reshape with corner handles, delete, nudge or reorder it. Resizing transforms the centerline and retains the chosen ink width. **Escape** cancels a currently drawn stroke first; a second Escape closes the editor. No raster preview or image job is created while drawing.

Input keeps distinct points at roughly two-source-pixel spacing, with the final point included when space remains. Each stroke admits at most 1,024 sampled points and the visible document at most 8,192 pen points, alongside the existing combined 100-mark limit. If a limit is reached, the toolbar asks you to release or remove marks; the path stops accepting points instead of silently growing or accumulating jobs. Releasing commits the accepted portion. Immutable point lists are shared by Undo/Redo; editing position/size/color does not copy them. Preview and worker export use the same centerline, width and join settings, with crop clipping and opaque redactions last. Export reuses the existing single vector layer. Closing releases stroke data with the document; no point lists are written into image/history metadata.
Editor output choices: **Copy only** renders and copies the edited pixels without image/history output; **Save only** saves the configured capture format and records history without touching the clipboard; **Save and copy** does both, keeping independent result statuses. Copy-only output retains at most the last edited RGBA image in RAM for recopy, further editing or Save As, replacing the previous last capture. This is a live document representation, not the empty-resident baseline; it is released when replaced or the app exits. Save success releases the full-resolution source as before. Quit waits for the chosen active output job. A short isolated fixture test verifies Save-only clipboard preservation and Copy-only absence of image/history output.

The control workspace and shared theme system are implemented. Platform-specific capture, accessibility and reference-hardware performance acceptance remain tracked separately.

The sections below include historical spike controls and evidence; their old default `target/captures` path applies to the spike/test setup, not the normal application's new default.
## Workspace

```text
apps/desktop      GPUI binary
crates/app-ui     Windows and views
crates/app-core   Application logic, no GPUI
crates/shared     Shared types
```

## Build

Requires Rust 1.100.

```bash
cargo build --locked -p screenshots
cargo run --locked -p screenshots
```

On Windows starting the app opens the control window. With `--tray`, as at login, only the tray icon appears, without a control window or GPU renderer. Click the camera icon (possibly under hidden icons) for a new screenshot, double-click it to open the window, right-click it for the menu. A single click waits for the double-click time set in Windows. Closing the control window returns to the tray and detaches the renderer; **Quit** in the tray or Ctrl+Q exits. Other platforms retain the windowed Phase 0 spike.

See [Phase 0 evidence and remaining checks](docs/phase-0.md).

- Open small overlay: red card at the top-left of each display.
- Capture a window: click a listed window near the top of the control window to capture it directly, save it and copy it. Use Fensterliste aktualisieren after opening or closing windows. Minimized, untitled and own-process windows are excluded from the picker. A window that closes before capture produces an error and restores the control window.
- Capture buttons, hotkey and tray use the configured capture policy and save folder (PNG by default), show a thumbnail, and automatically copy the last image to the clipboard directly from shared RGBA pixels. This replaces the current clipboard contents.
- Select region (Strg+Umschalt+F), directly below the window heading: hides existing overlays and the control window, captures each display, then opens a fullscreen PopUp showing that display's frozen image. Drag with the left mouse button; release saves the selection with the configured capture format and folder, restores the control window, and copies the selection. Escape cancels without changing the clipboard. Canceled previews are never written to disk.
- While choosing an area: a click takes the outlined window or, on Windows, the control inside it (point at the title bar for the whole window). Arrow keys move the pointer by one pixel, with Shift by ten, and move an area that is already drawn. Hold Space while dragging to move the area, press it otherwise to take the whole display. Enter takes what is outlined, Shift keeps a square, and the mouse wheel zooms the magnifier.
- Copy last capture: uses live pixels if still retained, otherwise loads the successfully saved image on demand. This replaces the current clipboard contents.
- Escape or Close overlays dismisses overlay windows.
- On Windows, Ctrl+Shift+S captures the primary display even when another app has focus. Registration failures (for example, a shortcut already in use) appear in the control window. The capture is saved and copied automatically.
- On Windows, Ctrl+Shift+R starts region selection even when another app has focus. Ctrl+Shift+F remains a local shortcut in the control window. Each global shortcut registers independently: a conflict with one does not disable the other. The status line reports unavailable keys.
- On Windows, right-click the blue camera icon in the system tray (possibly under hidden icons): Select region, Capture primary, Show control window, or Quit. The tray popup uses native Windows dark menus. Region selection uses the same frozen-image workflow as the button. Capture primary uses the same save-and-copy path as the buttons and hotkey. Closing the control window returns to the resident tray state.

On Windows, closing the control window releases its windows and renderer; Ctrl+Q quits through the output-safe cleanup path. Native WM_CLOSE is intercepted so Windows does not destroy the window ahead of GPUI cleanup.

Clipboard copying runs on a background worker; pixel round-trip verification runs only in the explicit test. The clipboard owner stays alive while the app runs. Windows paste was confirmed in the interactive session; other platforms still need a paste check.

On Windows, all capture paths request native hiding with `ShowWindowAsync(SW_HIDE)`. Visibility changes are queued to avoid re-entering borrowed GPUI state. The capture worker checks that the control window and cached overlays actually become hidden (up to two seconds per window), then calls `DwmFlush` before XCap. This replaces the 300ms minimize-animation delay. Failures stop the capture and restore the control window. Normal captures restore it after success; selection overlays keep it hidden until dismissed. GPUI's app-level `hide()` is a no-op on Windows, so it is not used. The explicit compositor synchronization test passes in the agent environment; interactive visibility and image cleanliness still need verification. Other platforms retain the unvalidated minimize-and-delay prototype until their native integration is tested.

Region selection crops the frozen in-memory image, not a new live capture. Window-local coordinates are scaled to that snapshot's pixel dimensions, with floor/ceil bounds and clipping at the image edges. Dragging in either direction works; a click with no area keeps the overlay open. Selection is limited to one monitor. Dragging across monitors is not supported; if a release is missed outside the originating window, returning without the left button held cancels that drag. Interactive selection, physical DPI calibration, and edge alignment remain to be checked on real hardware.

On Windows, dismissing an overlay hides its native window and clears the drag/snapshot state. While the control window remains open, the next invocation reuses the window for the same display and overlay mode. With no control window open, dismissal removes the windows after native hiding/compositor synchronization and detaches graphics. This avoids repeatedly destroying GPUI windows after each selection; native destruction still occurs when quitting. A capture stops if an existing overlay could not be hidden. The diagnostic `overlay geometry after presentation` logs bounds and viewport after two frames; the interactive single-display run confirmed (0,0), 2560×1440. The explicit GPUI test covers repeated cancellation, reuse, restoration and normal shutdown. Physical Escape input and other display setups remain to be checked.

Hardware spikes can be run explicitly:

```bash
cargo test -p app-core png_round_trip -- --ignored --nocapture
cargo test -p app-core captures_primary_monitor_to_png -- --ignored --nocapture
cargo test -p app-core registration_is_released -- --ignored --nocapture
cargo test -p app-core tray_creation_and_cleanup -- --ignored --nocapture
cargo test -p app-core synchronizes_desktop_compositor -- --ignored --nocapture
cargo test -p app-core visibility_requests_do_not_reenter_and_worker_observes_hide -- --ignored --nocapture
cargo test -p app-ui repeated_region_cancel_preserves_clipboard_and_reuses_windows -- --ignored --nocapture --test-threads=1
```

The GPUI repeat/cancel test opens real overlays twice and checks that no preview PNGs are added under `target/captures/region-cancel-test/`. Run it with no other instance of screenshots open and leave the clipboard alone while it runs. It checks overlay reuse, cancellation cleanup, control-window restoration, unchanged clipboard sequence, and returns through normal shutdown. Error logging is enabled for the test. The explicit Windows run passed without logged errors; it invokes the same cancellation handler as Escape but does not inject a physical keypress.

Windows interactive capture, clipboard paste, global hotkey and tray are confirmed in the session. Phase 0 remains open: fullscreen frozen-image coverage (including taskbar), hiding the control window during capture, other operating systems, and multi-monitor/DPI checks. The 16px inset is removed: overlays request native fullscreen bounds for each display. Snapshot matching currently uses the equal GPUI/XCap display IDs observed on Windows; it has not been validated on other platforms. Quit actions request GPUI's normal shutdown after action dispatch; remaining shutdown diagnostics need another interactive check.

Windows session check (2026-11-08): the clipboard round trip passed and the desktop build passed. The live XCap test failed in the agent test environment with `0x80070006` (invalid handle); interactive capture had worked earlier in this session. Both hardware tests require explicit invocation.

The tray smoke test constructs the icon successfully, but tray-icon prints `Error removing system tray icon` on drop in the agent test environment. This test does not establish successful Shell cleanup; verify menu actions and removal in the interactive Windows session.

Capture, crop, overlay and clipboard now use in-memory pixels. Cloning a capture shares its immutable RGBA buffer; GPUI gets one worker-prepared BGRA render copy. Only finished normal/window/region captures call configured image export. Copy completes before encoding; clipboard and save outcomes are shown independently. Successful save releases the full-resolution source; explicit recopy loads the saved file on demand. Release-mode resource acceptance remains open.

Quitting while copying/saving waits for the current output job; new captures are blocked. Save failure keeps the app open and visible with the error. Late capture results do not reopen overlays during quit. Explicit test: cargo test -p app-ui quit_waits_for_copy_and_png_save -- --ignored --nocapture --test-threads=1 (replaces clipboard contents with a small test image).

Plain image exports use exclusive staging and no-replace publication after encoding/flush. Journaled capture saves additionally expose explicit pending-save inspection and finish/cancel recovery; legacy PNG journals remain compatible. Unknown staging files are never swept automatically. See [capture-save recovery](docs/capture-save-recovery.md) and [format policy](docs/capture-library-formats.md).

Display/window lists load in the background at startup and on manual refresh; repeated refresh requests coalesce while one is active. Captures no longer refresh diagnostic metadata automatically. Use Fensterliste aktualisieren for newly opened/closed windows; monitor-hotplug refresh is not yet automatic.

Release idle measurement:

```powershell
cargo build --release -p screenshots
cargo xtask measure-idle --seconds 30
cargo xtask bench   # capture timings against config/performance-baseline.json
```

Close other screenshots instances first and do not trigger captures or menu actions during sampling. The probe owns only the process it starts, hides its control window, waits five seconds, then samples CPU time/Private Bytes/working set once per second and closes the process normally. Results, binary hash and hardware/source context are written to `target/performance/idle-normal.json`; logs are beside it. CPU is expressed as a percentage of one logical core. Use `--seconds 300` for the planned five-minute idle duration. A short run on the development PC is exploratory, not a reference-hardware acceptance pass; GPU resources, wakeups, energy and post-capture retention need separate measurement. The probe never force-kills an unresponsive process.

Resource attribution probes use the same executable without the normal app services:

```powershell
cargo xtask measure-idle --seconds 30 --mode headless
cargo xtask measure-idle --seconds 30 --mode empty
cargo xtask measure-idle --seconds 30 --mode normal
```

Headless explicitly skips attaching the GPU/window system and creates no tray/hotkeys/capture shell; empty attaches GPUI and creates an empty control-sized window but no app services. These are diagnostics, not fully functional alternative application modes. Each probe exits on a bounded one-shot diagnostic deadline. Windowed modes get one second to render before hiding; all modes then warm for five seconds before sampling. Reports are `target/performance/idle-<mode>.json`, with thread/handle counts and the binary hash. Run modes sequentially; differing first-frame/hide timing and driver warmup can affect results, so do not attribute all differences to one allocation source.

Normal output thumbnails are now at most 400x240 BGRA. Replacing thumbnails and dismissing overlays explicitly removes their image atlas entries. This does not prove the renderer/driver releases atlas backing pages; GPU memory must still be measured. Successful save releases the retained source RGBA buffer; recopy explicitly reloads the saved file on a worker with decode/RGBA limits. A failed save retains pixels so the unsaved image remains available. This on-demand recopy is separate from the capture -> selection -> clipboard pipeline, which remains in memory.

Windows resident lifecycle verification:

```powershell
cargo test -p app-ui resident_capture_reopen_and_graphics_detach -- --ignored --nocapture --test-threads=1
cargo xtask measure-idle --seconds 300 --mode resident
cargo xtask measure-idle --seconds 30 --mode resident-after-ui
```

The explicit GUI test captures the real desktop, replaces clipboard contents, reopens/closes the control window (including native WM_CLOSE), and cancels region selection. Run with no other app instance and leave the clipboard untouched. `resident` measures the actual tray/hotkey controller; `resident-after-ui` opens and closes its control window before sampling. Both use an explicit diagnostic exit deadline, absent from ordinary launches. See [resident measurements](docs/performance-resident.md).
Capture admission: all requested displays/windows/regions must fit a combined 256 MiB decoded RGBA source limit before the first native capture. Actual returned dimensions are checked again before retaining frames or rendering. A failed group publishes no partial captures and leaves the clipboard unchanged. Individual capture APIs, crop and saved-image recopy share the limit. Empty, negative or out-of-display regions are rejected. This bounds application admission, not XCap's internal/native allocations during a monitor/window size-change race. No new idle work is added; checks run on capture/image workers.
