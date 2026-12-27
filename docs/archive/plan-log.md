# Plan log

Session notes and dated implementation evidence moved out of [PLAN.md](../../PLAN.md) on 2026-12-27.
Historical: statements describe the day they were written.

## Non-UI follow-up (2026-11-14)

Tooling update (2026-11-19): production and release tooling is Rust-only. The
.NET SXCU helper is replaced by an in-process Rust interpreter, `install-user.py`
by the `screenshots-install` binary and the packaging/signing/policy scripts by
`cargo xtask`. Part of the test tooling is ported; the remaining Python, C, C++,
Objective-C, Swift and PowerShell test fixtures and the open verification items
are listed in [the current checklist](non-ui-status.md#checkpoint-2026-11-19-rust-only-tooling-uncommitted-working-tree).
No acceptance gate changed.

Implementation and verification for the unattended non-UI delivery are tracked in
[the delivery plan](non-ui-delivery.md). Read that before interpreting older
pending statements below. The UI redesign is excluded from this task. Headless
image/QR/OCR tools, storage maintenance, native credential adapters and packaging
are separate slices; they do not close platform, editor workflow, resource or
ShareX-parity acceptance gates. The complete requested backlog remains open.

Latest non-UI checkpoint (2026-11-17): corrected modern sharing/source/result
execution has two clean source reviews and passes 33 focused Rust cases, three
shared-source controls, 11 real CLI cases, 357 helper assertions and the complete
137-request private HTTPS/Task/schedule/installed-runtime fixture. Clippy,
Windows GNU metadata and formatting pass. Earlier printing, precise date queries
and the lazy path renderer have their own measured checkpoints. Linux main-app
native services and full Windows drop acquisition isolation remain separate
in-progress implementations; native hardware/account/signature and performance
gates stay open. Read [the current checklist](non-ui-status.md) and
[sharing evidence](../sharex-runtime.md#corrected-parser-source-and-result-integration-2026-11-17).
The full non-UI backlog is not declared complete.

## Session handoff — start here (2026-11-12)

This section records the UI continuation brief from 2026-11-12. Current non-UI scope and verification follow [the delivery plan](non-ui-delivery.md), with new UI controls and final design excluded by the user's later instruction. The numbered sections below contain architecture, release requirements and detailed implementation evidence; their original bootstrap sequence is historical. Development has progressed through functional slices of Phases 1–5 while the cross-platform/performance release gates remain open. Do not restart the spike or treat implemented features as production acceptance.

### User decisions to preserve

- Continue the UI/UX work now; it is the foundation for further features, not a final-release cosmetic task. The current layout is an initial implementation, not an approved final design.
- **Use an independent native workbench.** Keep a compact task sidebar and a separate workspace. Classic is the default since 0.1.0-alpha.4; Dark and the compact Oldschool remain available. Classic has One Dark colors plus Zed-like workbench chrome (33px titlebar, Kit pane tabs, 240px dock, segmented status bar). Decorated windows paint Kit `TitleBar` from the active appearance. The product goal is a clear, polished capture experience; platform and resource acceptance remain tracked below.
- Keep all appearances consistent through the main window, editor and text input. Define all UI colors in `crates/app-ui/src/theme.rs`; screenshot/annotation colors remain separate document data.
- All app-owned UI is **English**. User conversation may remain German. Native OS dialog/error language follows the OS.
- All screenshot editing tools must remain available **before final output in the frozen overlay**, as well as in the standalone editor. Never save/copy/upload an unedited source implicitly.
- Raw performance remains mandatory: near-zero idle work, bounded RAM/GPU use and immediate feedback. Read `AGENTS.md` and the performance contract before execution-path changes. Keep blocking work off GPUI's foreground executor, cancel obsolete jobs and preserve the in-memory capture pipeline.
- Prefer complete, practical progress with focused checks. Do not spend sessions repeatedly running broad benchmarks or rebuilding already verified features; do not omit checks needed for an affected behavior.

### Current implementation

- **GPUI Kit rewrite (2026-11-11):** the complete native presentation uses Kit 0.9.1 / GPUI 0.3.12: Sidebar, Button, Input, Checkbox, RadioGroup, PopupMenu, Kbd and bundled Lucide icons. Dark stays the default; Oldschool keeps compact square controls and colorful icons; Classic maps One Dark chrome tokens onto Kit without replacing Dark. Every window has a Base Root, with transparent surfaces preserved for overlays. Typed content access preserves native lifecycle jobs and waiting for work on Quit. Library search/menu callbacks retain byte, paging and stale-result bounds. The image canvas and bounded source-label editor keep their domain-specific contracts. See [the rewrite and measured evidence](../ui-redesign.md).
- **Windows functional prototype:** tray/resident lifecycle, single-instance forwarding, hotkeys, display/window/region capture, countdown, clipboard, PNG output, save-folder settings and optional per-task output profiles. Graphics attach on demand and detach when the last UI consumer closes.
- **Shared editor:** crop, shapes, arrows, lines/endpoints, pen, text/style, numbering, highlight/spotlight, blur, pixelation and opaque redaction; selection/transforms, duplicate/reorder, bounded metadata undo/redo and zoom/pan. Copy, Save and Save & copy are explicit. Original files are preserved when editing a copy.
- **Storage/sharing:** paged SQLite capture history with prefix search, filters, PNG import/relink, explicit preview, visible-page thumbnail cache, bounded selection/removal/export; explicit configurable POST/PUT uploads with bounded custom request headers, query parameters, extra POST form fields and POST JSON bodies, progress/cancel, remembered credential-free profiles, named destinations, per-task destination defaults, an optional strip-metadata-on-upload re-encode and upload history. Windows Uploads can save Bearer/API-key/Basic secrets to Credential Manager. Native Secret Service and Keychain adapters and explicit credential commands are implemented; platform permission/denial/rotation acceptance remains separate.
- **Current main UI:** a 196-logical-pixel command column (Capture, Upload, Tools, After capture, Upload to) beside one Images page with grid and detail panel; upload history, exact region and Settings are secondary pages, and Ctrl+K searches every command (2026-12-26). Main windows start at 1060×760 with a 680×480 minimum. Content scrolls at compact sizes; images are paged, identified by database ID and expose Kit menus. Switching pages releases search/preview state and cancels stale requests. The visible library page decodes at most one bounded thumbnail at a time and retains only those 20 images.
- **Current editor UI:** grouped Kit tool buttons, accessible labels/shortcut tooltips, contextual selection actions, swatches and separate Copy / Save / Save & copy actions. Toolbar scrolling leaves bounded image space. The in-memory canvas and exported image algorithms remain in Rust.

### Continue from here

1. Keep the Kit component/theme/root contracts when adding UI. Use existing history/capture operations and bounded paging; do not introduce eager full-history decoding.
2. Complete platform acceptance: interactive Windows/macOS/Wayland, manual keyboard/IME/accessibility, mixed DPI/multi-monitor/topology, failure/recovery and packaging. CI checks compilation; it does not establish native runtime acceptance.
3. Follow the delivery sequence below and the [functional gap analysis](gap-analysis.md). Arbitrary effect/layer-order agreement and full reference-hardware resource acceptance remain open. Recording, OCR, scrolling capture, pinning and workflows are required for the ShareX functional-scope goal, even when delivered after the everyday screenshot milestone. Plugins and cloud remain separate later product decisions.

### Delivery sequence toward ShareX functional scope (2026-11-12)

The everyday screenshot release is an intermediate milestone. The original MVP
and version headings below describe staged delivery, not the full parity scope.
The gap analysis inventories missing, partial and unverified capabilities; its
priorities do not establish implementation or runtime acceptance.

1. **Dependable desktop baseline:** complete post-Kit Windows capture/editor,
   clipboard, tray/hotkey, DPI/topology, cancellation and recovery acceptance;
   produce a reproducible portable or installable artifact. Track this alongside
   feature work. Linux/macOS obligations and all performance budgets remain.
2. **Everyday capture:** configurable hotkeys, then saved output profiles
   including optional per-task overrides; active-window/monitor and
   last/exact-region commands; Open/Paste/Drop; resize/rotate/flip, JPEG/WebP
   and naming/folder preferences.
3. **Sharing and library:** native destination/auth setup, named destinations,
   sharing finalized editor pixels, explicit metadata policy and a bounded
   thumbnail gallery. Preserve truthful outcomes and explicit network consent.
   Metadata policy is a saved upload choice; the visible-page thumbnail gallery
   is implemented.
4. **Major capabilities:** scrolling capture, OCR/QR, pinning and video/GIF
   recording, each with its own resource budget, cancellation and native checks.
5. **Advanced parity:** richer capture/editor/effect behavior, custom-uploader
   compatibility, providers, workflows/CLI/actions and remaining utility families.
   Verify the capability matrix before claiming ShareX parity.

#### Current feature slice: open PNG, JPEG and WebP directly in the editor

Implemented (2026-11-12): Recent capture and Library offer Open image, also available
with Ctrl+O (Cmd+O on macOS). The native single-file picker opens a copy through
worker-side bounded PNG/JPEG/WebP decoding and the shared standalone editor, without
importing history, changing the last capture, writing a source copy or copying to
the clipboard. Final outputs remain explicit; the original file stays unchanged.

The Library entry reuses the same job/admission path and releases its search and
preview state on entry to the editor workflow. An optimized headless UI fixture
opens a WebP with exact alpha/pixels and verifies unchanged source bytes and no
output files. This adds only a page-local Kit button; no decoding, cache, worker,
timer or persistent state is added to Library rendering. Native picker/accessibility
and platform/resource acceptance remain open.
Cancellation and selection/load errors release admission; Quit discards late picker
results. Existing capture admission covers selection and decoding, preventing
queued pickers/decodes. The existing close-during-load behavior waits for work;
interactive picker/close behavior remains a native acceptance check.

Resource cost: one action/key binding, one button and one operation-scoped picker
future with at most one selected path. Existing workers, image limits and pixel
ownership are reused. No dependency, runtime, thread, cache, timer or idle action
is added. Optimized UI tests cover button/key routing, cancellation, duplicate
admission, missing input, Quit during selection and synthetic image opening with
unchanged source bytes and no output files. Native dialog latency, physical
presentation, CPU/GPU memory and idle budgets were not measured for this entry
point; native keyboard/accessibility acceptance remains open.

Input format is detected from file contents, independent of extension. Direct
opening admits at most 32 MiB of encoded input; a seekable extent-limited file
reader prevents concurrent file growth from bypassing that bound. This is needed
because the installed JPEG decoder retains the complete encoded input before
applying decode limits. The decoded representation and final RGBA size are each
checked against the existing 256 MiB admission limit before pixel decoding.
EXIF orientation is applied on the worker; only RGBA pixels enter the editor, not
source metadata. PNG/WebP alpha is preserved. Animated inputs use the decoder's
default still frame; animation editing, color-managed import and metadata retention
are outside this slice. Existing last-capture/history PNG loaders keep their
previous limits and behavior. No dependencies or idle infrastructure are added.

Optimized fixtures cover all three formats, misleading extensions, JPEG EXIF
rotation, exact lossless pixels/alpha, original-file preservation, malformed and
unsupported data, oversized dimensions and encoded files, bounded seeks and file
growth. The UI fixture opens a JPEG with a misleading PNG extension without output.
A five-sample warm synthetic 4K PNG development comparison observed median decode
times of 60.30 ms for the existing PNG loader and 60.39 ms for direct editor input.
This short worker-only observation is inconclusive for performance differences;
it excludes presentation, dialog time and process/GPU memory and establishes no
hardware acceptance. Open With and exact-region entry remain pending;
Windows clipboard image paste is implemented in the slice below.

#### Current feature slice: paste a Windows clipboard image into the editor

Implemented (2026-11-12): Recent capture offers Paste image (Ctrl+Shift+V) on
Windows. It opens the shared standalone editor with explicit final outputs and
leaves the clipboard, last capture, history and files unchanged. The dedicated
shortcut avoids replacing normal text paste. Other platforms do not advertise
image paste yet; their clipboard/session integration remains pending.

The existing single capture admission and worker prepare the image/render. Only
this explicit action opens/reads the native clipboard; no watcher, retry timer,
eager initialization, dependency or thread is added. A busy/missing/invalid image
reports failure, and Quit suppresses a late editor result. PNG is preferred, with
24/32-bit RGB/bitfield DIB/DIBV5 fallback. Indexed/compressed DIBs and DIBs with
embedded profiles are rejected with guidance to use PNG. Dimensions and decoder
allocations retain the 256 MiB image limit. PNG payloads are capped at 32 MiB;
DIB payloads at 256 MiB plus 64 KiB of header allowance, checked before copying.

Native clipboard access is held only through the bounded payload copy; decoding
and render preparation happen after it closes. The DIB path temporarily creates
one additional bounded BMP byte vector with an explicit pixel offset to avoid a
V4/V5 offset defect in the pinned decoder. That wrapper and the clipboard payload
are released before render preparation; they count toward active-image memory.
PNG/DIB decoding reuses the installed image library and shared size/orientation
validation. There is no disk/PNG round trip for DIB pixels or clipboard read-back
after output. Native delayed-rendering stalls remain an OS integration acceptance
case; no hard clipboard-access deadline is claimed.

Optimized synthetic tests verify PNG alpha, 24-bit padded rows, V5 bitfields/alpha,
bottom-up and top-down rows, invalid/truncated/oversized input and byte-admission
boundaries. UI checks verify that the paste shortcut cannot bypass active image
admission; the existing editor/output-free fixtures remain in use. No test in
this slice reads or replaces the user's real clipboard. Five warm synthetic 4K
solid-color samples observed median decode of 4.18 ms for PNG and 19.19 ms for DIB,
including the DIB wrapper copy, excluding native clipboard access/presentation.
This is a development observation, not a latency distribution or resource gate.
Real cross-application paste, clipboard contention/delayed rendering, keyboard and
accessibility interaction, process/GPU memory and other-platform acceptance remain
open. Open With is still separate work.

#### Current feature slice: drop one image into the control window

Implemented (2026-11-12): the control window accepts one external file drop and
opens PNG/JPEG/WebP pixels in the shared standalone editor. A visible hint in
Recent capture explains the action. All control pages route the accepted drop to
Recent capture; the existing editor is never replaced. Multiple paths are rejected
with an explanation, and active capture/edit/output/settings/teardown work prevents
drop admission. Missing files, directories and invalid formats report load failure.

The foreground callbacks inspect the payload type/count and clone only the single
selected path. No filesystem access, format sniffing or image decoding occurs
during drag movement or in the drop callback. Worker loading, the 32 MiB encoded
and 256 MiB decoded limits, EXIF orientation, explicit outputs and Quit handling
reuse direct Open image. There is no new dependency, thread, timer, runtime, image
buffer, cache or queue; resource cost is a weak controller reference in the drop
predicate and one transient path at dispatch. GPUI owns the native drag payload
for the duration of the drag; the application does not retain the full path list.

An optimized headless UI test dispatches Entered/Pending/Submit/Ended file-drop
events, verifies busy and multi-file rejection, failure for missing files and
directories, exact WebP pixels/alpha in the editor and unchanged original bytes
with no output files. Existing Open/Paste and Kit UI tests remain in use. The
decode path is unchanged; no new latency/process/GPU memory measurement is claimed.
Real Explorer/Finder/Linux file-manager drag negotiation, keyboard/accessibility,
mixed DPI and reference-hardware input/resource acceptance remain open. Raw bitmap
or URL drops, multiple editors and Explorer Open With are outside this slice.

#### Current feature slice: rotate and flip before annotations

Implemented (2026-11-12): both the frozen overlay editor and standalone editor
offer Rotate 90 degrees clockwise, Flip horizontal and Flip vertical before
cropping or adding marks. The UI explains the restriction; Undo can remove marks
to make these actions available again. Transforming existing annotations/text is
not implemented. All drawing/effect/crop tools remain available after transformation.

Eight lossless orientations are represented by two small metadata fields in the
existing bounded undo history. Undo/Redo/Reset compute a relative rotation/mirror
from the current pixels; no original-image copy or full-image undo snapshots are
retained. One operation at a time transforms pixels and prepares the render on the
existing worker. A temporary loading view blocks editing/output until both agree,
with Cancel still available. Transformation checks cancellation at each row;
closed-window/canceled callbacks cannot replace an editor image. Effect previews
are released before dispatch, and history changes wait for active effect/text jobs.

The current source, current render, new source and new render are the bounded
transition representations (at most four full-size RGBA buffers before renderer
internals); old pixels/render are released on commit. There is no new dependency,
thread, runtime, cache, queue or idle timer. The existing 256 MiB source admission
and active-image budgets remain unchanged. Only original display geometry is kept
as metadata: transformed pixels cannot seed an incorrect repeat-region rectangle;
returning to original orientation restores that geometry. Export uses the same
transformed source and the existing crop/redaction pipeline, with explicit output.

Optimized tests cover all eight orientations and every relative transition on
rectangular, skinny and one-pixel images, exact RGBA/alpha, cancellation, metadata
Undo/Redo/Reset, UI buttons/history, and redaction/export after transforming.
All regular app-ui tests pass. Five warm synthetic 4K clockwise-rotation samples
observed median 11.52 ms for the installed imageops reference and 10.56 ms for the
row-cancellable worker helper. This small development observation is inconclusive
for performance differences and excludes render preparation, native presentation,
process/GPU memory and reference-hardware acceptance. Native overlay/standalone
interaction, mixed DPI, accessibility, cancellation soak and memory gates remain
open. Resize/resampling and transforms of already annotated documents remain pending.

#### Current feature slice: exact numeric capture regions

Implemented (2026-11-12): Displays & windows offers four bounded Kit inputs for
X, Y, Width and Height, and an Exact region button per display where the backend
advertises region capture. Values are whole physical pixels relative to that
display's top-left, independent of negative desktop origins and logical DPI.
Validation rejects empty/non-ASCII/noninteger/overflowing values, zero dimensions,
out-of-display rectangles and the existing image admission limit before dispatch.

The request snapshots display identity and geometry without retaining pixels.
The existing repeat-region worker resolves the monitor and checks position,
resolution, scale and rotation before capture and rechecks geometry before
publication. ExactRegion is a separate request variant so a failed numeric capture
does not invalidate an unrelated previously remembered area. Successful capture
updates the session's last region; Windows can repeat it through the existing
command. Output profiles, in-memory pixels, cancellation and truthful output status
reuse the existing single-job pipeline. Named presets are implemented in the
follow-up below; changing pages or closing the UI releases the four inputs and status.

Resource cost: four page-local inputs holding at most ten ASCII digits each and
one bounded ID/geometry/rectangle request. There is no new thread, dependency,
runtime, image buffer, cache, timer, polling or queue. Validation/callbacks inspect
only bounded metadata; enumeration and capture remain on the existing worker.
The capture/geometry algorithm is shared with Repeat last region; no new native
latency or process/GPU memory measurements are claimed for this entry point.

Optimized core/UI tests cover negative display origins, scale/rotation/topology
rejection, coordinate overflow and rectangle bounds, strict parsing, accessible
input labels, invalid capture without output and field release/stale callbacks
after page exit. The explicit external-window fixture now also compares exact
2x2 capture against direct/repeated capture; it was not run for this slice.
Interactive capture and output profiles from these fields, mixed DPI/hotplug,
keyboard/IME/accessibility and full native/resource acceptance remain open.

#### Current feature slice: saved named region templates

Implemented (2026-11-12): Displays & windows offers a bounded Preset name field
and Save / replace preset per display. Up to 16 named rectangles persist in the
existing settings file. Names are trimmed, case-sensitive, unique and at most
64 UTF-8 bytes without control characters; same-name saves replace the rectangle.
Use restores the four inputs and name without capturing; the user explicitly
chooses the destination display. Remove deletes only the template. No monitor ID,
display name, frame, texture or credential is stored in a preset.

Saving first validates the rectangle against the selected display. Later capture
validates it against the newly selected display and snapshots/rechecks current
geometry through Exact region. Settings parsing validates list length, names,
rectangle bounds/overflow and the existing image budget under the existing 64 KiB
config-file limit. Older files default to an empty list. Folder/theme/hotkey/output
profile saves preserve presets, and preset saves preserve those settings.
Single-admission worker-side atomic persistence commits the active list only after
success; failed writes retain the previous list. Value/page guards reject stale
Use/Remove callbacks, and Quit follows the existing settings-job lifecycle.

Resource cost: at most 16 small name/rectangle records in resident settings, one
page-local 64-byte name input and at most 16 bounded template rows. The name input
is released with the coordinate fields on page exit/UI close. No dependencies,
threads, runtimes, timers, watchers, images or new queues are added. Explicit saves
reuse the existing filesystem worker; no native capture or image path changes.
No new process/GPU/latency measurements are claimed for this metadata-only slice.

Optimized settings/UI fixtures cover persistence/reload, legacy defaults, list/name/
rectangle limits, malformed stored input, failed-save file/list preservation,
explicit no-capture Use, stale callbacks and input release. Native keyboard/IME/
accessibility, packaged restart workflow, disk-full/recovery and full platform/
resource gates remain open. Automatic monitor binding and per-preset hotkeys or
output chains remain outside this slice.

#### Current feature slice: JPEG/WebP export copies through Save as

Implemented (2026-11-12): Recent capture's Save as accepts .png, .jpg/.jpeg and
.webp case-insensitively; a missing extension defaults to PNG, and unsupported
extensions fail rather than being silently renamed. JPEG defaults to quality 90
and rejects any nonopaque alpha with PNG/WebP guidance. WebP is lossless and keeps
RGBA, including alpha. New encoders receive only finalized pixels, not source
metadata. Existing PNG byte-copy behavior remains unchanged. Direct editor Save
and quick-capture outputs still use PNG; the default Save as preference is described below.

JPEG/WebP are explicit export copies: their paths never enter the PNG-only library
or replace its current source. Existing in-memory/source-path ownership remains
unchanged, preserving exact-pixel Copy/Edit and preventing a lossy re-import into
the capture pipeline. The status identifies the actual format/path and explains
the copy behavior. PNG Save as retains its existing source/history transition.
An active editor/overlay blocks Save as so it cannot export an earlier unedited
source while pending edits exist. No export copies or reads the clipboard.

Encoding/transcoding stays on the existing single-admission worker. In-memory
sources encode directly; saved PNGs decode only when conversion is required, while
PNG-to-PNG retains bounded streaming. All formats share durable temporary-file
publication without replacement and cleanup on failure; cancellation of the dialog
preserves the source, and Quit follows the existing active-save lifecycle. There
is no new dependency, thread, timer, queue, runtime, cache or retained frame. New
formats use a 64 KiB output writer; JPEG reads RGBA by tiles without a full RGB
conversion image, and WebP uses the installed encoder's active scratch/encoded
buffers. Those allocations count toward existing active-image budgets; encoder
peak/process/GPU memory and full platform/resource acceptance remain unmeasured.

Optimized fixtures verify signatures, dimensions, lossless pixels/alpha, saved-PNG
conversion, original/existing-file preservation, unsupported formats, transparent
JPEG rejection, encoder failure and temporary cleanup. A headless save-dialog
fixture verifies JPEG/WebP source/library/clipboard preservation, unsupported suffix,
conflict and cancel outcomes. Three warm synthetic 4K encode plus durable-publication
samples observed medians of 28.42 ms PNG, 85.40 ms JPEG and 14.55 ms WebP. Different
formats/quality/output sizes and the small structured fixture prevent a general
speed/compression claim; these are worker development observations, excluding
dialog, physical input/presentation and process memory. Native picker interaction,
disk-full/recovery and reference-hardware/resource gates remain open.

#### Current feature slice: saved JPEG export quality

Implemented (2026-11-12): Settings offers JPEG export quality 1–100 with an explicit
Save quality action and separate active-value label. Legacy settings default to
90; malformed/out-of-range stored values are rejected. Folder/theme/hotkey/output-
profile/region-template saves preserve quality, and quality saves preserve those
settings. Worker-side persistence commits the active value only after success;
validation/write failure retains it. Save as snapshots quality before awaiting its
dialog for both retained pixels and saved-PNG conversion. Encoder boundaries reject
invalid quality before publication and before PNG decoding for conversion.

PNG/WebP, transparency handling, source/library preservation and no-overwrite
publication remain unchanged. Changing this preference starts no image job.
Resource cost is one resident scalar, one scalar per export job and a three-digit
Kit input owned only by Settings and released on page exit/UI close. No dependency,
runtime, thread, timer, watcher, image, cache or queue is added. All active-image
budgets and encoder/platform resource gates remain unchanged.

Optimized settings tests cover defaults, bounds, reload, invalid configuration,
failed-save preservation and other preference retention. Encoder tests verify
quality effects and matching in-memory/saved-PNG exports. UI tests cover validation,
failed writes, active-value preservation, scrolling, field release and passing a
nondefault quality to Save as. Three warm synthetic 4K JPEG encode/durable-save
samples observed median 77.25 ms at quality 50, 80.46 ms at 90 and 101.89 ms at 100.
These content/quality-specific development observations exclude dialog, physical
presentation and process/GPU memory; they establish no general latency distribution
or reference-hardware acceptance. Native Settings/picker/keyboard/IME/accessibility,
packaged restart and resource gates remain open. Transparency flattening and lossy
WebP remain outside this slice; the Save as default is implemented below.

#### Current feature slice: saved default Save as format

Implemented (2026-11-12): Settings offers PNG/JPEG/WebP under Default Save as
format. The choice is persisted on the existing worker and committed only after
success; failures retain the previous active selection. Older settings default to
PNG, unknown stored formats are rejected, and all folder/theme/hotkey/output/
template/JPEG-quality saves preserve this preference and vice versa.

Save as snapshots the choice before opening its dialog, suggests Screenshot.png,
Screenshot.jpg or Screenshot.webp, and supplies that suffix if the chosen name has
none. An explicit supported extension wins; unsupported extensions still fail.
The in-memory/saved-PNG export and existing JPEG quality/transparency policies are
reused. Direct editor saves and quick captures continue to use PNG, with the PNG
library and JPEG/WebP copy semantics preserved. Choosing a default does not start
an image operation or silently convert a capture.

Resource cost: one resident enum, one per pending export and three page-local
radio choices. No dependency, runtime, thread, timer, watcher, image, cache or queue
is added. Persistence uses existing single-admission settings jobs; filename work
is bounded metadata. Encoder/native capture paths are unchanged, so no new image
latency/process/GPU measurement is claimed for this preference.

Optimized settings/UI tests cover all formats, legacy defaults, unknown values,
preference preservation, failed-save rollback, explicit suffix override and a
suffix-free WebP export that keeps the value snapshotted before the dialog even
if the model changes while it is pending. The headless picker does not expose
suggested filenames for inspection; actual native suggestions, keyboard/IME/
accessibility, packaged restart and full resource gates remain open.

#### Current feature slice: automatic PNG filename templates

Implemented (2026-11-12): Settings offers Capture filename template, up to 96
UTF-8 bytes, with an explicit Save action. Empty retains the legacy naming path.
Allowed literals are letters/digits/spaces/hyphen/underscore; {date} and {time}
expand to UTC save date/time. Paths, dots/extensions, control characters and other
tokens are rejected. A UUID suffix plus .png is always added; expanded names are
bounded to 240 bytes and one path component, including Windows reserved-name cases
made safe by the suffix. No source title, monitor ID or document text is inserted.

The template is snapshotted for explicit automatic PNG output, including display,
window, region and editor/crop saves. Naming occurs on the existing save worker
after any clipboard stage; Copy-only/preview/cancel does not generate a name or
file. Manual Save as names remain explicit. Save/history outcomes use the actual
published path, and publication still refuses replacement. In particular, last_saved
now comes from the worker result rather than an earlier provisional source path.
The source pixels and capture/render pipeline are unchanged.

The existing bounded settings file persists the validated template; older files
default to empty. Other preference saves preserve it and template saves preserve
them. Validation/write failure retains the active value, and the page-local input
is released on exit/UI close. Resource cost is one at-most-96-byte resident string,
one save-job snapshot and bounded temporary filename/date strings. There is no
new image buffer, dependency, thread, runtime, queue, watcher or timer. Empty/copy-
only paths avoid optional naming work; all existing resource budgets remain.

Optimized fixtures cover deterministic UTC expansion, bounds, traversal/extension/
token rejection, Unicode literals, unique names, legacy defaults, persistence and
failed-write preservation. A headless synthetic two-image save verifies exact
pixels, unchanged clipboard state, distinct files, the actual last path and matching
SQLite history paths. A 1,000-call optimized metadata probe observed p95 100 ns with
the template disabled and 1 microsecond enabled, timer-resolution limited; this
excludes filesystem/image/native input/presentation and establishes no end-to-end
or hardware acceptance. Native Settings/IME/accessibility, filesystem/path/recovery
and full process/GPU/latency/soak gates remain open. Rich naming macros, directory
templates and renaming existing captures are outside this slice.

#### Current feature slice: smaller Save as export copies

Implemented (2026-11-12): Recent capture's Save as size offers Original (default),
50% and 25%. The session-only choice is snapshotted before the native save dialog.
Smaller outputs round each dimension up to whole pixels, at least one pixel, with
no upscaling. All smaller outputs are copies, including PNG: current source, PNG
library and clipboard remain unchanged. Original PNG retains its usual save/
history transition and saved-PNG streaming path. Formats/default suffix/JPEG quality,
transparency rejection and no-overwrite publication reuse the existing export path.

The worker averages non-overlapping 2x2 or 4x4 source blocks, with smaller edge
blocks. RGB is weighted by alpha before averaging/unpremultiplication, and pixels
whose rounded alpha is zero have zero RGB. JPEG checks original source alpha
before shrinking, so near-opaque input cannot bypass its transparency restriction.
Resampling uses stored color values, without color-managed/gamma-correct filtering.
Finalized/redacted pixels are the input; no unedited source is fetched. Shared PNG
encoding remains Fast/Adaptive and now serves direct and resized output alike.

Resource cost: one session percentage, three page-local radio choices, one job
snapshot and one tightly packed RGBA output E, plus the existing encoder scratch.
The kernel uses fixed stack accumulators (at most 16 source samples per output),
no full-size float intermediate, extra source copy, GPU texture, undo snapshot,
dependency, runtime, thread, cache or queue. Source/output admission retains the
256 MiB image limit, and outputs can only shrink. Existing single-save admission,
dialog cancellation and confirmed-save/Quit lifecycle apply; no background resize
starts when selecting a percentage. Active-image/platform resource budgets remain.

Optimized core/UI fixtures cover dimensions/edge rounding/skinny images, exact box
values, alpha weighting and transparent RGB, invalid sizes, both in-memory/saved-PNG
sources, all formats, source/target preservation and JPEG source-alpha rejection.
A headless UI fixture verifies size snapshotting, redaction preservation and no
PNG history/source/clipboard change for a smaller copy. Three warm structured 4K
PNG samples observed median resize/encode/durable-save times of 27.50 ms Original,
23.31 ms at 50% and 13.07 ms at 25%. Different output dimensions and the small
fixture prevent general speed claims; these are observations, not native
presentation/process/GPU/reference-hardware
acceptance. Native UI/picker/accessibility, slow/full storage, interruption/recovery,
peak memory and full platform/resource gates remain open. Independent width/height,
upscaling, canvas resize and higher-quality filter choices remain separate work.

Follow-up (2026-11-12): Custom width accepts positive physical-pixel widths no
larger than the source; height is the aspect-preserving ratio rounded up. This
session-only choice uses one lazy, ten-digit input and the same pre-dialog
snapshot/copy semantics. Live-image bounds are checked before the dialog; saved
PNG bounds are checked on the worker. Equal dimensions encode without an extra
resampling allocation. Selecting or editing the width starts no image work.

Custom widths partition the entire source into non-overlapping integer boxes.
Alpha-weighted sums use fixed u64 accumulators for large reductions, with bounded
u32 division for blocks of at most 65,535 samples. The fixed percentage geometry
is unchanged. Memory remains one output RGBA image plus existing encoder scratch,
under the same 256 MiB admission limit; no new thread, cache, timer or dependency.
Optimized fixtures cover uneven ratios, full coverage, very large reduction sums,
alpha, invalid/upscale widths, all formats, input lifetime and modal snapshotting.
Three warm synthetic 4K samples measured median resize/encode/durable PNG save at
27.75 ms Original, 25.87 ms Half, 13.65 ms Quarter and 12.49 ms Width(640).
These small development observations exclude dialog, presentation and process/GPU
memory; the native interaction, recovery and resource acceptance gates above remain open.

Follow-up (2026-11-12): Custom height adds the symmetric physical-pixel choice;
width follows the aspect ratio rounded up, with no upscaling. Width and height
share one lazy ten-digit input, reset when switching choices and released on page
exit/UI close. Both snapshot their value before the dialog and export copies from
finalized pixels, preserving source/library/clipboard. Saved-PNG dimensions remain
worker-validated. No new buffer, worker, runtime, cache, timer or dependency is
introduced; the existing output allocation, encoder scratch and admission apply.
Optimized core/UI fixtures cover invalid/upscale heights, uneven ratios, skinny
images, transposed width/height pixel and alpha agreement, all export formats,
live/saved sources, choice switching, snapshotting and input release. Three warm
synthetic 4K PNG samples observed median resize/encode/durable publication of
12.14 ms for Width(640) and 12.25 ms for Height(360), both producing 640x360.
This short comparison is inconclusive for performance differences and excludes
native dialog/presentation and process/GPU/peak memory; resource acceptance remains
open. Independent width/height is implemented below; upscaling and canvas resize
remain separate work.

Follow-up (2026-11-12): Exact dimensions allows independent positive physical-pixel
width and height, each no larger than the source. The UI explicitly warns that
this choice can change the aspect ratio. It exports finalized pixels as a copy
through the existing worker and no-overwrite publication; source, clipboard and
PNG library remain unchanged. Both values are snapshotted before the save dialog;
live dimensions are checked before it, saved-PNG dimensions on the worker.
The existing integer-box alpha-weighted kernel handles both axes independently.
Resource cost is one extra lazy ten-digit input only while Exact dimensions is
visible, released on choice/page exit or UI close, and two scalar job values.
There is no new dependency, worker, runtime, queue, cache, timer or image scratch;
the existing bounded RGBA output and encoder allocations apply. Optimized core/UI
fixtures cover axis bounds, allocation admission, uneven ratios, exact pixels and
alpha, live/saved sources in all formats, modal snapshots and input release.
Three synthetic optimized 4K PNG samples observed median resize/encode/durable
publication of 16.15 ms Width(640), 15.91 ms Height(360) and 15.70 ms Exact(640,360).
All produce the same output dimensions and encoded length. Concurrent desktop
compilation and the short sample make performance differences inconclusive;
these development observations exclude native presentation and process/GPU memory.
Native interaction/accessibility, recovery and process/GPU memory acceptance
remain open. Upscaling and canvas resize remain outside this slice.

#### Current feature slice: copy the saved capture's file path

Recent capture offers Copy file path only for its confirmed last_saved path.
Unsaved pixel-only captures cannot copy a provisional filename. JPEG/WebP and
resized export copies retain their existing source semantics: this action refers
to the saved current capture, not the last exported copy. The explicit action
replaces clipboard content with plain path text, without quoting/escaping, file
transfer data, image decoding, filesystem checks or clipboard verification.
Paths that cannot be represented losslessly as Unicode text report failure.

The existing lazy native clipboard instance performs set_text on the existing
worker with shared single-copy admission. Success is reported only after the
native call succeeds; native/lock failures release admission and report failure.
Quit waits for admitted work. Resource cost is one transient path string and
one operation-scoped future; no new runtime, thread, timer, queue, cache or image
buffer is introduced. Clipboard ownership follows the existing native instance.
Optimized headless checks cover disabled unsaved state, busy/preview admission,
duplicate commands, worker failure and source preservation without touching the
user's clipboard. A separate ignored native Unicode/space path round-trip fixture
is available for explicit clipboard acceptance. Native cross-application paste,
contention, ownership, latency and process-memory/resource acceptance remain open;
no new performance measurement is claimed for this metadata-only action.

Library follow-up (2026-11-12): each row's More menu offers Copy file path for
that entry's recorded path, including paths whose files are currently missing.
The shared path-copy worker replaces clipboard content with text only, with the
same Unicode/error/admission/Quit behavior. Menu dispatch resolves the entry ID
against the current bounded page and rejects stale revisions, missing IDs and
loading/mutating pages. Completion updates Library status only while its original
page revision is still visible; it cannot replace a newer page's status.
No filesystem access, decoding, image reference, queue, dependency or idle work is
added. Resource cost is one existing menu item and one transient path/revision
snapshot. Optimized headless checks cover menu routing, stale/missing entry
rejection, native-state failure, source preservation and stale completion status,
without touching the real clipboard. Native clipboard/resource acceptance remains
open; no additional performance measurement is claimed for this shared metadata path.

#### Current feature slice: Windows file clipboard output

Recent capture offers Copy file for its confirmed saved capture; Library More
offers it for the selected row. This explicit action replaces clipboard content
with a single native file reference through the installed arboard file_list API
([Windows CF_HDROP](https://learn.microsoft.com/en-us/windows/win32/shell/clipboard)).
It does not read/encode image pixels or copy file contents into application memory.
The existing shared worker/admission/clipboard instance and history-revision checks
serve path text and file references. Source files and current capture/library state
are unchanged by publication. Export copies retain their existing separate semantics.

Worker-side validation requires an absolute path to an existing regular file
before opening the native clipboard. Missing files/directories/relative paths fail;
a deletion/replacement after validation can still make a later paste fail. The
file must remain available until the receiving application consumes it. Native
publication failures are reported; a native failure after clearing may have changed
clipboard content, so failure does not promise clipboard preservation. Success
means the file reference was published, not that another application accepted it.

Resource cost is one path and a single native file-list payload with path encoding
limited by OS path bounds, with no file-content buffer, image, new dependency, runtime, worker,
queue, watcher or timer. The native arboard instance remains lazy and shared.
Optimized synthetic core/UI tests reject invalid/missing sources before native
clipboard creation, cover recent/menu routing, stale commands and failure status,
without touching the real clipboard. An ignored native Unicode/space file-list
round-trip fixture is available separately. Explorer/attachment paste, clipboard
contention/ownership, native latency, peak memory and other-platform acceptance
remain open; no native performance result is claimed for this metadata-only path.

#### Current feature slice: native manual upload destination setup

Uploads offers Set up destination without a JSON file for credential-free POST
multipart or PUT PNG-body endpoints. The bounded form accepts an endpoint URL,
POST file field and either a plain-text URL response or a JSON link pointer.
HTTPS is required unless the user explicitly checks Allow unencrypted HTTP.
The shared destination validator rejects embedded credentials, query/fragment
tokens, invalid fields/pointers and oversized values. Imported profiles retain
advanced authentication/response configuration. Native Windows credential entry
and destination connection testing are implemented below.

Use destination validates on the existing worker and applies to this session only;
the existing Remember action persists it explicitly. Invalid input keeps the
previous destination/link. Closing the form/page/window suppresses its pending
result, and Quit discards it. No connection, upload, runtime initialization, image
decode or file write occurs during setup. Final uploads remain separate explicit
actions using the existing bounded streaming/auth/redirect/cancellation policy.

Resource cost is three lazy Kit inputs limited to 2048/64/256 UTF-8 bytes plus
existing bounded input undo, three small choices and one admitted metadata future.
Inputs release on cancel, successful use, page exit or UI close; there is no new
dependency, worker, runtime, queue, image, cache, watcher or idle timer. Constructor
and headless UI fixtures verify URL/HTTP/security rules, response choices, POST/PUT,
profile serialization, failed validation preservation, duplicate admission, modal
button routing and stale-result suppression without networking or user settings
writes. Four optimized synthetic loopback upload fixtures also pass through the
manual constructor, checking POST/PUT bytes, response parsing, redirect blocking
and cancellation without external connections. The Windows test server explicitly
restores blocking mode on accepted sockets before bounded reads.
Native keyboard/IME/accessibility, real hosting-service interoperability
and latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded metadata entry point.

#### Current feature slice: native Windows upload credential entry

Uploads offers Save credential on Windows after a destination is present. The
bounded form accepts a credential reference, Bearer/API-key/Basic, an optional
Basic username and a masked secret. Save validates on the existing worker, writes
the secret to Windows Credential Manager for the HTTPS origin/reference target,
and attaches the non-secret reference to the session destination. HTTPS is
required. Invalid input keeps the previous destination. Closing the form, page or
window suppresses a pending result, and Quit discards it. The destination JSON
never contains the secret; Forget destination still leaves the OS credential in
place. No connection, upload, image decode or settings write occurs while saving.

Resource cost is three lazy Kit inputs limited to 64/256/2560 UTF-8 bytes plus
existing bounded input undo, one small auth choice and one admitted metadata
future. The secret input is masked; inputs release on cancel, successful save,
page exit or UI close. There is no new dependency, worker, runtime, queue, image,
cache, watcher or idle timer. Constructor and headless UI fixtures verify HTTP
rejection, empty secrets, duplicate admission, stale-result suppression and that
status text never echoes the secret, without writing OS credentials or networking.
An ignored native round-trip writes one uniquely named synthetic credential,
reads it back and deletes it. Connection testing, credential removal and named
destinations are implemented below. Non-Windows secret stores remain separate
work.
Native keyboard/IME/accessibility, real Credential Manager UX and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded secret-entry path.

#### Current feature slice: destination connection test

Uploads offers Test destination after a destination is present. The action
uploads a throwaway 1×1 PNG through the existing transfer, auth, redirect,
deadline and cancellation path, then deletes the local temp file. It does not
record upload history, change the last capture or last-saved image, or start
without an explicit click. It reuses the one-active-upload slot; Cancel test
stops the in-flight request. A successful test shows the returned link for
Copy link and notes that the server may keep the 1×1 image. Failure keeps the
previous link and reports Destination unchanged. Real screenshot uploads still
clear the displayed link when they start.

Resource cost is one unique OS temp directory with a 1×1 PNG, the existing
upload worker/runtime/client, and the existing progress channel. Drop removes
the temp directory on success, failure and cancellation. There is no new
dependency, idle timer, queue or history write. Constructor and headless UI
fixtures verify button presence, busy/missing-destination guards, cancel
labeling and that last capture/history stay unchanged, without networking.
A regular core fixture writes the 1×1 PNG and confirms cleanup when
destination validation fails before connect. An ignored loopback fixture
sends the probe through the existing local server. PUT destinations that
reject an existing target with HTTP 412 still need a unique resource URL.
Native keyboard/IME/accessibility, real hosting-service interoperability and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this explicit probe.

#### Current feature slice: Windows upload credential removal

Uploads offers Remove credential on Windows after the session destination has
an attached HTTPS credential reference. The action deletes only the
Screenshots/upload/https://… Generic Credential for that origin/reference,
then returns a credential-free session destination. Save credential remains
the rotation path for the same reference. Forget destination still leaves the
OS secret in place. Removal is session-only; Remember persists the anonymous
profile. A missing OS entry is treated as success so the session reference
cannot keep pointing at a deleted secret. Invalid or unrelated targets are
rejected before any CredDeleteW call. Closing the page discards a pending
status; Quit discards it. No upload, image decode or settings write occurs
while removing.

Resource cost is one admitted metadata future on the existing worker and the
existing destination clone. There is no new dependency, runtime, queue, image,
cache, watcher or idle timer. Constructor and headless UI fixtures verify
button presence only with an attached reference, busy/missing-reference guards
and that last capture stays unchanged, without deleting OS credentials.
A regular core fixture rejects destinations without a reference and unrelated
or HTTP targets. An ignored native round-trip writes one uniquely named
synthetic credential, deletes it through detach_credential, confirms lookup
fails and leaves no secret in JSON.
Named destination lists are implemented below. Non-Windows secret stores
remain separate work.
Native keyboard/IME/accessibility, real Credential Manager UX and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded deletion path.

#### Current feature slice: named upload destinations

Uploads offers Save named after a destination is present. Up to 16 named
profiles persist in upload-destinations.json beside the existing remembered
current destination. Names are trimmed, case-sensitive, unique and at most
64 UTF-8 bytes without control characters; saving the same name replaces the
profile. Use applies a saved profile to this session only; Remember still
persists the current destination separately. Remove deletes only that catalog
entry and leaves the session destination, remembered current file and OS
credentials unchanged. Forget destination still leaves the named catalog in
place. Profiles store the existing credential-free JSON, including a
non-secret credential reference, never a token or password. Invalid names
keep the previous list. Closing the form, page or window suppresses a pending
save; Quit discards it. No connection, upload or image decode occurs while
saving or switching.

Resource cost is one lazy 64-byte Kit name input, at most 16 small named
profile records and a 64 KiB catalog file with the existing atomic
temporary/rename write. The input releases on cancel, successful save, page
exit or UI close. There is no new dependency, worker, runtime, queue, image,
cache, watcher or idle timer. Restore reads the catalog on the existing
destination worker when the control window first opens. Constructor and
headless UI fixtures verify button presence, empty-name rejection without a
catalog write, in-memory Use/stale/busy guards and form discard, without
writing user settings. A regular core fixture covers round-trip replace,
16-name admission, missing-file defaults, failed validation preservation and
that the remembered current file stays untouched.
Configuration export/import is implemented below. Per-task destination defaults
are implemented in the later 2026-11-14 follow-up. ShareX profile import remains
separate work.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded catalog.

#### Current feature slice: destination configuration export and import

Uploads offers Export configuration and Import configuration. Export writes the
session destination and the named catalog into a user-chosen JSON file of at
most 128 KiB. Import validates that backup, then replaces upload-destination.json
and upload-destinations.json. Secrets, settings.json, capture history, images and
OS credentials are never copied. Existing export files are never overwritten.
Invalid backups keep the previous files until persist starts; catalog is written
before the remembered current file. Closing the page or window during the native
picker suppresses a pending result; Quit discards it. No connection, upload or
image decode occurs while exporting or importing.

Resource cost is the existing native save/open picker and one admitted metadata
future that reuses destination/catalog validation and atomic file writes. There
is no new dependency, worker, runtime, queue, image, cache, watcher or idle
timer. Constructor and headless UI fixtures verify button presence, canceled
pickers, busy guards and that a completed export writes only the chosen file,
without importing into user settings. A regular core fixture covers round-trip
replace, empty-current removal, secret-URL rejection, failed overwrite
preservation and that settings.json stays untouched.
ShareX profile import is implemented below. Per-task destination defaults and
full settings backup are implemented in the later 2026-11-14 follow-up.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded backup.

#### Current feature slice: ShareX custom-uploader import

Uploads offers Import ShareX after the destination panel is visible. The action
loads one .sxcu file through the existing native picker and maps a documented
subset onto the session destination: ImageUploader, HTTPS POST multipart, POST
JSON or PUT binary, FileFormName, URL parsers {json:path}, {header:name}, {response} or
PUT {responseurl}, optional HTTPS prefix/suffix around one of those tokens, and Headers string maps through the same custom-header
validator. Empty URL uses the plain-text response. Unknown informational
fields are ignored. Query parameters are implemented in the later 2026-11-14
follow-up. Extra form fields are implemented in the later 2026-11-14
follow-up. JSON bodies are implemented in the later 2026-11-14 follow-up. XML
bodies,
HTTP, embedded secrets, request-URL syntax and richer parsers are rejected
before any network or credential write. Import is session-only; Remember and
Save named remain explicit. Invalid files keep the previous destination.
Closing the page or window during the picker suppresses a pending result; Quit
discards it. No connection, upload or image decode occurs while importing.

Resource cost is the existing native picker and one admitted metadata future
that reuses destination validation. There is no new dependency, worker, runtime,
queue, image, cache, watcher or idle timer. Constructor and headless UI fixtures
verify button presence, canceled pickers, busy guards and that a completed
import updates only the session destination from a temp .sxcu, without writing
user settings. A regular core fixture covers JSON-path mapping, PUT/header/text
modes, custom-header mapping, secret rejection and that neighboring files stay untouched.
ShareX export is implemented below. Per-task destination defaults and full
settings backup are implemented in the later 2026-11-14 follow-up. Custom
request headers and query parameters are implemented in the later 2026-11-14
follow-up.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded import.

#### Current feature slice: ShareX custom-uploader export

Uploads offers Export ShareX after a session destination exists. The action
writes one .sxcu file through the existing native save picker, mapping the
documented subset: ImageUploader, HTTPS POST multipart, POST JSON or PUT binary,
FileFormName, URL parsers {json:path}, {header:name}, {response} or PUT
{responseurl} including an optional HTTPS prefix/suffix around one token, custom request headers as a Headers object, query parameters as a Parameters object, extra form fields as an Arguments object, and JSON bodies as a Data object with one {base64} field. Secrets and credential references are omitted. HTTP destinations,
JSON-pointer escapes and response modes outside that subset are rejected before
any file is created. Existing files are never overwritten; a missing extension
becomes .sxcu. Export does not change the session destination, named catalog,
remembered files or OS credentials. Closing the page or window during the picker
suppresses a pending result; Quit discards it. No connection, upload or image
decode occurs while exporting.

Resource cost is the existing native save picker and one admitted metadata
future that reuses destination validation. There is no new dependency, worker,
runtime, queue, image, cache, watcher or idle timer. Constructor and headless UI
fixtures verify button presence, canceled pickers, busy guards and that a
completed export writes only the chosen temp .sxcu, without writing user
settings. A regular core fixture covers JSON-path reverse mapping, PUT/header/text
modes, HTTPS-only export, overwrite rejection, omitted credentials and that
neighboring files stay untouched.
Full settings backup is implemented below. Per-task destination defaults are
implemented in the later 2026-11-14 follow-up. Custom request headers, query
parameters and extra form fields are implemented in the later 2026-11-14
follow-up.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded export.

#### Current feature slice: full settings backup

Settings offers Export settings and Import settings. Export writes the current
appearance, save folder, shortcuts, output profile, per-task output, region presets, JPEG quality,
Save as format, filename template, capture delay, per-task destination names and
the strip-metadata-on-upload choice
into a user-chosen JSON file
of at most 64 KiB. Import validates that backup, then replaces settings.json.
If the backup folder is missing, the active save folder is kept and the rest of
the preferences still apply. Windows shortcut import reuses the existing
prepare/save/finish registration path; a failed reservation keeps the previous
settings. Existing export files are never overwritten. Upload destinations,
capture history, images and OS credentials are never copied. Closing the page or
window during the native picker suppresses a pending result; Quit discards it.
No connection, upload or image decode occurs while exporting or importing.

Resource cost is the existing native save/open picker and one admitted metadata
future that reuses settings validation, atomic settings.json writes and the
existing shortcut apply path. There is no new dependency, worker, runtime, queue,
image, cache, watcher or idle timer. Constructor and headless UI fixtures verify
button presence, canceled pickers, busy guards and that a completed export writes
only the chosen file, without importing into user settings. A regular core
fixture covers round-trip fields, missing-folder fallback, overwrite rejection,
invalid-backup preservation and that neighboring upload files stay untouched.
Per-task destination defaults are implemented below. Custom request headers
are implemented in the later 2026-11-14 follow-up.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded backup.

#### Current feature slice: per-task destination defaults

Uploads offers a per-task destination after at least one named destination exists.
Each of Primary display, Quick region, Capture and annotate, Active window,
Repeat last region and Active display can keep the session destination or apply a
saved name when that capture starts. Empty names keep the current session
destination. A missing catalog name is ignored. Applying a name switches this
session only and never Remember-s, never starts an upload and does not close
destination forms. Display-list tiles, window-list tiles, Capture all and Probe
overlays keep the current session destination. Settings backup includes the six
names; secrets, destination URLs and the named catalog stay out of settings.json.
Closing the page or window while a save is in progress suppresses applying the
pending result; Quit discards it.

Resource cost is six RadioGroups on Uploads that reuse the existing named catalog
and settings.json write path. There is no new dependency, worker, runtime, queue,
image, cache, watcher or idle timer. Constructor and headless UI fixtures verify
radio presence, in-memory apply/stale/busy guards and that capture does not
persist user settings or start an upload. A regular core fixture covers
round-trip names, trimming, invalid-name preservation, missing-field defaults
and that other preference saves keep the names.
Custom request headers are implemented below.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded default.

#### Current feature slice: custom request headers

Destination JSON may include up to 8 custom request headers. Names are 1–64 byte
HTTP tokens and values are 1–256 byte HTTP text, trimmed, unique ignoring case,
without control characters or `{` `}` `$` templates. Authorization, X-API-Key,
Cookie, Host, Content-Type, Content-Length, Accept-Encoding, If-None-Match and
other transport names stay reserved for credentials and the existing request
path. Empty `headers` is omitted. The setup form has no header rows; load JSON,
Remember, named catalog, configuration export/import and ShareX Headers string
maps reuse the same validator. Query parameters are implemented below. JSON/form
bodies, richer parsers and deletion/thumbnail URLs stay out of this slice.
Headers are applied before the credential and Accept-Encoding so they cannot
override auth or transport. Origin-scoped secrets and the 1 MiB response cap stay
unchanged. No connection or upload starts while loading or validating a profile.

Resource cost is one BTreeMap of at most 8 name/value strings on the existing
destination profile. There is no new dependency, worker, runtime, queue, image,
cache, watcher or idle timer. Constructor and headless UI fixtures verify that
loading a temp JSON with headers updates only this session, without Remember,
named-catalog writes or an upload. A regular core fixture covers validation,
persistence, reserved-name/template rejection and ShareX Headers mapping.
An ignored loopback fixture asserts the custom header on the wire.
Query parameters are implemented below. JSON/form bodies and richer ShareX
parsers remain separate work.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded header map.

#### Current feature slice: query parameters

Destination JSON may include up to 8 query parameters in a `query` map. Names are
1–64 letter/digit/`_`/`-` tokens and values are 1–256 bytes, trimmed, unique
ignoring case, without control characters or `{` `}` `$` templates. Names such as
`api_key`, `key`, `token`, `password` and `authorization` stay reserved so secrets
remain in the OS store. The URL field itself still rejects embedded query strings
and fragments; parameters are appended only when sending. The composed request URL
stays within 2,048 bytes. Empty `query` is omitted. The setup form has no query
rows; load JSON, Remember, named catalog, configuration export/import and ShareX
Parameters string maps reuse the same validator. Extra multipart form fields are
implemented below. JSON bodies, richer parsers and deletion/thumbnail URLs stay
out of this slice. Origin-scoped secrets and the 1 MiB response cap stay
unchanged. No connection or upload starts while loading or validating a profile.

Resource cost is one BTreeMap of at most 8 name/value strings on the existing
destination profile. There is no new dependency, worker, runtime, queue, image,
cache, watcher or idle timer. Constructor and headless UI fixtures verify that
loading a temp JSON with query parameters updates only this session, without
Remember, named-catalog writes or an upload. A regular core fixture covers
validation, persistence, reserved-name/template rejection, composed-URL length and
ShareX Parameters mapping. An ignored loopback fixture asserts the query string on
the wire. Extra multipart form fields are implemented below. JSON bodies and
richer ShareX parsers remain separate work.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded query map.

#### Current feature slice: extra multipart form fields

Destination JSON may include up to 8 extra POST multipart text fields in a `form`
map. Names are 1–64 letter/digit/`_`/`-` tokens and values are 1–256 bytes,
trimmed, unique ignoring case, without control characters or `{` `}` `$`
templates. Names such as `api_key`, `key`, `token`, `password` and
`authorization` stay reserved so secrets remain in the OS store. Extra fields
cannot reuse the file field name. PUT destinations reject a nonempty `form` map.
Empty `form` is omitted. The setup form has no extra field rows; load JSON,
Remember, named catalog, configuration export/import and ShareX Arguments string
maps reuse the same validator. JSON bodies are implemented below. Richer parsers
and deletion/thumbnail URLs stay out of this slice. Origin-scoped secrets and the
1 MiB response cap stay
unchanged. No connection or upload starts while loading or validating a profile.

Resource cost is one BTreeMap of at most 8 name/value strings on the existing
destination profile plus those text parts on the existing multipart POST. There
is no new dependency, worker, runtime, queue, image, cache, watcher or idle
timer. Constructor and headless UI fixtures verify that loading a temp JSON with
form fields updates only this session, without Remember, named-catalog writes or
an upload. A regular core fixture covers validation, persistence,
reserved-name/template/PUT/file-field rejection and ShareX Arguments mapping.
An ignored loopback fixture asserts the extra field on the wire. JSON bodies are
implemented below. Richer ShareX parsers remain separate work.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded form map.

#### Current feature slice: JSON request bodies

Destination JSON may include up to 8 POST JSON object fields in a `json` map.
Names are 1–64 letter/digit/`_`/`-` tokens and static values are 1–256 bytes,
trimmed, unique ignoring case, without control characters or `{` `}` `$`
templates. Exactly one value must be `{base64}` and is replaced with STANDARD
base64 of the PNG when sending. Names such as `api_key`, `key`, `token`,
`password` and `authorization` stay reserved so secrets remain in the OS store.
JSON bodies cannot be combined with extra multipart form fields. PUT destinations
reject a nonempty `json` map. Empty `json` is omitted and keeps the existing
multipart POST or PUT PNG path. The setup form has no JSON-body rows; load JSON,
Remember, named catalog, configuration export/import and ShareX Body JSON Data
string maps reuse the same validator. `{input}`, `{filename}` and other ShareX
templates stay rejected. Composed result URLs are implemented below. Regex/XML
parsers and deletion/thumbnail URLs stay out of this slice. Origin-scoped secrets
and the 1 MiB response cap stay unchanged. No
connection or upload starts while loading or validating a profile.

Resource cost is one BTreeMap of at most 8 name/value strings plus a JSON request
body of STANDARD base64(PNG) with those fields. The JSON path reads the PNG into
memory once (existing encoded-size admission), encodes it, then streams the JSON
bytes with a known Content-Length. Peak extra memory is the PNG bytes plus the
4/3 base64 string plus the JSON wrapper. There is no new dependency, worker,
runtime, queue, image, cache, watcher or idle timer. Constructor and headless UI
fixtures verify that loading a temp JSON with a JSON body updates only this
session, without Remember, named-catalog writes or an upload. A regular core
fixture covers validation, persistence, reserved-name/template/PUT/form-field
rejection and ShareX Data mapping. An ignored loopback fixture asserts
Content-Type application/json and the `{base64}` field on the wire. Composed
result URLs are implemented below. Regex/XML parsers are implemented below.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded JSON body.

#### Current feature slice: composed result URLs

Destination JSON may include `link_prefix` (at most 256 bytes) and `link_suffix`
(at most 64 bytes) around the existing JSON-pointer, plain-text or header parser.
Empty affixes keep the current full-URL result. A nonempty prefix must be an
absolute HTTP(S) URL with a host and without credentials, query, fragment or
`{` `}` `$` templates; HTTP prefixes require allow_http. The extracted value is
then a 1–512 byte path fragment without schemes, query, fragment or templates,
or a JSON number rendered as decimal text. The composed link must stay within
2,048 bytes and keep the prefix origin, so `https://` plus a foreign host is
rejected. PUT request-URL results reject affixes. Suffix-only composition keeps
the extracted URL origin. The setup form has no prefix/suffix rows; load JSON,
Remember, named catalog, configuration export/import and ShareX URL templates
such as `https://cdn.example/{json:id}.png` reuse the same validator. Regex, XML
and multi-token templates stay out of this slice. Thumbnail and deletion result
URLs are implemented below. Origin-scoped secrets and the 1 MiB response cap stay
unchanged. No connection or upload starts while loading or validating a profile.

Resource cost is two short strings on the existing destination profile. There is
no new dependency, worker, runtime, queue, image, cache, watcher or idle timer.
Constructor and headless UI fixtures verify that loading a temp JSON with
prefix/suffix updates only this session, without Remember, named-catalog writes
or an upload. A regular core fixture covers validation, persistence, origin
preservation, PUT rejection and ShareX URL mapping. An ignored loopback fixture
asserts a numeric JSON id composed onto a CDN prefix. Thumbnail and deletion
result URLs are implemented below. Regex/XML parsers are implemented below.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded result-link composition.

#### Current feature slice: thumbnail and deletion result URLs

Destination JSON may include optional `thumbnail` and `deletion` parsers that reuse
the existing JSON-pointer, plain-text or header subset, including the same
`link_prefix`/`link_suffix` composition. Missing extras keep a single primary
link. Extra parsers cannot use PUT `{responseurl}` / request-URL mode, and a
request-URL primary rejects extras. ShareX import/export maps `ThumbnailURL` and
`DeletionURL` through that same subset; `{regex}` stays rejected. The setup form
has no extra-parser rows; load JSON, Remember, named catalog, configuration
export/import and ShareX profiles reuse the same validator. When an extra parser
is configured, a missing extra fails the upload the same way a missing primary
pointer does. Extract extras from the already-buffered response; do not GET the
thumbnail or POST the deletion URL. Session UI shows **Copy thumbnail** and
**Copy deletion** after a successful upload or test. Upload history still stores
only the primary URL, so this slice does not migrate SQLite. Regex result
parsers are implemented below. XML parsers are implemented below. Origin-scoped secrets and
the 1 MiB response cap stay unchanged. No connection or upload starts while
loading or validating a profile.

Resource cost is two optional nested parsers on the existing destination profile
plus two optional session strings. There is no new dependency, worker, runtime,
queue, image, cache, watcher or idle timer. Constructor and headless UI fixtures
verify that loading a temp JSON with extra parsers updates only this session,
without Remember, named-catalog writes or an upload. A regular core fixture
covers validation, persistence, PUT request-URL rejection and ShareX
ThumbnailURL/DeletionURL mapping. An ignored loopback fixture asserts extra URLs
from one JSON body and that a missing extra fails the upload. Regex result
parsers are implemented below. XML parsers are implemented below.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded extra-result parse.

#### Current feature slice: regex result URLs

Destination JSON may include `response: { "type": "regex", "pattern": "...",
"group": "1" }` to extract a link from the already-buffered UTF-8 body. Pattern
is 1–256 bytes, compiled with the linear-time `regex` crate (64 KiB size limit,
nest limit 32). Missing `group` uses the whole match; `group` is an index 0–8 or
a 1–32 character `[A-Za-z_][A-Za-z0-9_]*` name. Empty matches fail the upload.
The extracted value still goes through `link_prefix`/`link_suffix` and
`validate_link`. Lookaround, backreferences and other non-linear features fail
at compile. ShareX import/export maps `{regex:pattern}` and `{regex:pattern|group}`
with `\{` `\}` `\|` `\\` escapes; `{regex}` RegexList, three-parameter
`{regex:input|pattern|group}` and `{json:path|regex:}` stay rejected.
The same parser is available on thumbnail/deletion extras. The setup form has no
regex rows; load JSON, Remember, named catalog, configuration export/import and
ShareX profiles reuse the same validator. XML parsers are implemented below. Origin-scoped
secrets and the 1 MiB response cap stay unchanged. No connection or upload starts
while loading or validating a profile.

Resource cost is one optional pattern string plus compiling a bounded regex on
validate and extract. The new dependency is `regex` 1.12. There is no new worker,
runtime, queue, image, cache, watcher or idle timer. Constructor and headless UI
fixtures verify that loading a temp JSON with a regex parser updates only this
session, without Remember, named-catalog writes or an upload. A regular core
fixture covers validation, persistence, capture groups, lookaround rejection and
ShareX `{regex}` mapping. An ignored loopback fixture asserts an HTML href
capture and that a missing match fails the upload.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded regex parse.

#### Current feature slice: XML result URLs

Destination JSON may include `response: { "type": "xml", "path": "/files/file[1]/url" }`
to extract a link from the already-buffered UTF-8 body. Path is 1–256 bytes, starts
with `/`, and is a bounded XPath subset: at most 8 child steps, 1-based `[n]`
indexes 1–256, optional final `@attr` or `text()`, and XML names of 1–64
`[A-Za-z_][A-Za-z0-9_.-]*` characters. Missing indexes select the first matching
child. The selected element's descendant text, or the attribute value, still goes
through `link_prefix`/`link_suffix` and `validate_link`. Empty matches fail the
upload. `//`, `*`, relative paths, namespaces, unions, functions, DTD and
`{xml:input|xpath}` stay rejected. ShareX import/export maps `{xml:xpath}` with
`\{` `\}` `\|` `\\` escapes; `{xml}` without a path stays rejected. The same
parser is available on thumbnail/deletion extras. The setup form has no XML rows;
load JSON, Remember, named catalog, configuration export/import and ShareX
profiles reuse the same validator. Origin-scoped secrets and the 1 MiB response
cap stay unchanged. No connection or upload starts while loading or validating a
profile.

Resource cost is one optional path string plus parsing the already-buffered body
with `roxmltree` (no DTD, 4096-node limit) on validate/extract. The new
dependency is `roxmltree` 0.21. There is no new worker, runtime, queue, image,
cache, watcher or idle timer. Constructor and headless UI fixtures verify that
loading a temp JSON with an XML parser updates only this session, without
Remember, named-catalog writes or an upload. A regular core fixture covers
validation, persistence, positional/attribute/text selection, DTD rejection and
ShareX `{xml}` mapping. An ignored loopback fixture asserts an XML url element
and that a missing path fails the upload.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded XML parse.

#### Current feature slice: upload finalized editor pixels

Uploads **Upload image** sends either the last saved PNG or, when no file exists,
an in-memory PNG encoded from the latest capture/editor pixels. The editor
exposes **Upload** next to Copy/Save; it flattens the current document, keeps the
pixels in RAM, does not write a library file or copy the clipboard, then starts
the existing transfer. Saved PNGs still upload their file bytes and metadata.
The action stays explicit: no destination, no pixels, a busy session or an
in-progress editor close from the Uploads page blocks it. Upload history records
the filename template or `screenshot.png` without creating that path. Origin-scoped
secrets and the 1 MiB response cap stay unchanged. GPUI visual design is unchanged
beyond the existing Kit button.

Resource cost is one encoded PNG buffer on the existing upload worker, bounded by
the capture byte limit. There is no new dependency, runtime, queue, cache, watcher
or idle timer. Constructor and headless UI fixtures verify the Uploads button
enables for an unsaved last capture, busy/editor-closing guards, and that the
editor shows a disabled Upload control without a destination. A regular core
fixture encodes pixels to a PNG signature/round-trip and rejects invalid buffers
without connecting. An ignored loopback fixture uploads those bytes after deleting
the library file.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded in-memory upload.

#### Current feature slice: explicit metadata policy

Uploads **Strip metadata on upload** is a saved settings choice, default off.
When enabled, file uploads (Uploads **Upload image** of a saved PNG and Library
**Upload PNG**) re-encode pixels on the existing worker and send that PNG buffer.
Ancillary chunks such as `tEXt`, `zTXt`, `iTXt`, `eXIf` and `tIME` are dropped.
The original file is unchanged. Editor **Upload** and unsaved in-memory captures
already encode pixels only. Destination tests still send the throwaway 1×1 PNG.
Library **Export selected** still copies stored bytes. Blur/pixelation remain
visual tools, not sanitization, and this is not forensic deletion.

Resource cost is one decode plus one encode on the existing upload worker,
bounded by the capture byte limit. There is no new dependency, runtime, queue,
cache, watcher or idle timer. Constructor and headless UI fixtures verify the
checkbox is present and idle, busy guards, and that a settings backup includes
the flag without importing. A regular core fixture injects a `tEXt` chunk,
re-encodes pixels, leaves the source file unchanged and rejects invalid buffers.
Legacy settings without the field default to off; other settings saves preserve
an enabled choice.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded re-encode.

#### Current feature slice: per-task output profiles

Settings → Per-task output offers a choice for each of Primary display, Quick
region, Capture and annotate, Active window, Repeat last region and Active
display. Session default keeps the saved Capture output setting. A saved choice
applies only when that capture starts and never overwrites Capture output.
Display-list tiles, window-list tiles, Capture all and Probe overlays keep the
session profile. Copy only and Annotate first still reject multi-image capture
before native work. Settings backup includes the six optional values. Closing
the page or window while a save is in progress suppresses applying the pending
result; Quit discards it. No profile starts an upload.

Resource cost is six RadioGroups on Settings that reuse the existing
settings.json write path and capture output enum. There is no new dependency,
worker, runtime, queue, image, cache, watcher or idle timer. Constructor and
headless UI fixtures verify radio presence, in-memory apply/stale/busy guards
and that capture does not persist the session Capture output setting. A regular
core fixture covers round-trip values, missing-field defaults, unknown-value
rejection and that other preference saves keep the overrides.
Native keyboard/IME/accessibility, packaged restart workflow and
latency/process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded default.

#### Current feature slice: bounded visible-page thumbnail gallery

Library rows on the current page show a 72×48 slot and decode at most one
aspect-preserving PNG thumbnail at a time with `load_png_thumbnail` (at most
400×240 BGRA). The cache holds only the 20 visible IDs. Search, filter, Older,
Latest, hiding Library and leaving the page cancel the job and drop uploaded
images. Capture, editor and explicit Preview take the existing image-job slot
and pause gallery work; Preview uses a cached thumbnail when present. Missing
or corrupt files leave the filename row and mark that ID failed for this page.
No disk thumbnail files, persistent cache, folder scan, next-page prefetch,
timer, thread or dependency is added. GPUI visual design is unchanged beyond
the existing row slot.

Resource cost is one in-flight source decode (temporary, existing 256 MiB
admission) plus at most 20 retained thumbnails (≤7.68 MiB CPU pixels plus
toolkit/driver overhead). Original PNGs, clipboard, database and last capture
stay unchanged. Constructor and headless UI fixtures load 21 synthetic rows,
keep 20 visible thumbs, drop them on Older/hide, publish BGRA pixels, open
explicit Preview from cache and still start one bounded job for an uncached
row. Native keyboard/IME/accessibility, GPU reclamation, unavailable storage
and full process/GPU/resource acceptance remain open; no new performance
measurement is claimed for this bounded decode.

Historical thumbnail implementation checkpoint (2026-11-15; later verified): the existing
reduction call checks cancellation only before and after its pixel work. The
[bounded cancellation plan](../image-cancellation.md) adds checks during
reduction while retaining exact pinned-thumbnail pixels. It also retains an
active canceled job's admission until its matching callback completes and makes
both Quit paths wait for that completion. Page changes still release visible
cached images immediately. This is control-flow and worker-lifecycle work,
without UI design changes, new controls, workers or timers. Verification is
pending; earlier thumbnail fixtures and measurements do not validate the new
path. PNG decoding and native I/O remain noninterruptible within their calls.

Historical saved-PNG implementation checkpoint (2026-11-15; later verified):
`load_saved_png` now checks regular-file type/size before and after opening,
uses Unix nonblocking open to reject FIFO substitution, and streams through one
fixed-length handle with a 64 KiB buffer. The encoded whole-file limit is
272 MiB, preserving large saved outputs beyond direct Open image's 32 MiB
limit. PNG construction retains its existing pre-header decoder allocation
limit; native decoded bytes and eventual RGBA bytes are now both checked
against 256 MiB before pixel decoding. Saved-image EXIF orientation remains
ignored and supported PNG sample/palette/default-still behavior is preserved.
Preview, recopy, saved-image editing and pixel re-export share this protection.
No full encoded snapshot, new worker, cache, timer or UI change is added.
Decoder metadata/scratch and temporary color conversion remain additional;
these bounds do not establish total-process memory or interruptible native I/O.
The [saved-PNG contract](../saved-png-admission.md) defines the compatibility
and pending checks. Direct editor input and sanitized history export retain
their separate 32 MiB admission and orientation behavior; byte-copy export is
unchanged. Historical measurements above do not validate this new path.

Both follow-ups above are integrated and covered by later optimized checks;
see [current status](non-ui-status.md). Generic saved JPEG/WebP and
managed sanitization/conversion now follow [format policy](../capture-library-formats.md);
narrow PNG compatibility APIs retain their documented behavior. Historical
measurements are not relabeled current or native acceptance.

#### Current feature slice: configurable Windows global hotkeys

Implemented in the working tree (2026-11-12): three editable/disableable bindings
under Settings, defaults restoration, bounded validation/persistence and staged
native registration. Existing keys remain active until settings save succeeds;
conflict/save failure rolls back reservations. Native cleanup errors report actual
remaining bindings and block further changes until restart. Folder/theme saves
preserve bindings. No dependency, thread, cache, polling or eager UI is added;
retained configuration is three strings of at most 64 bytes. Settings alone owns
three Kit inputs with bounded text/undo state; page exit/window close releases them.
Checks and remaining acceptance limits are recorded in [hotkey verification](../hotkeys.md).

Start with the three existing commands: primary display, quick region and
capture-and-annotate. Add native Kit settings to assign, disable and restore their
bindings, preserving current defaults for existing installations. Keep platform
limitations explicit; this slice does not establish non-Windows hotkey support.

- Validate supported key combinations and duplicate assignments before applying.
  Report OS registration conflicts per command and retain usable bindings after
  a failed change; never report an inactive shortcut as active.
- Persist bounded settings on the existing worker path. Folder/theme changes must
  preserve bindings; failed persistence must leave an explained, recoverable state.
  Perform registration/unregistration on the native event-loop thread. Settings
  loading must not create an idle watcher, polling timer or eager graphics setup.
- Keep UI labels, status, event routing and shortcut diagnostics consistent with
  the applied bindings. Update fixtures that assume the hard-coded shortcuts.
- Acceptance: change a binding, capture while another app has focus, disable and
  restore it, restart and confirm persistence; exercise duplicate/OS conflicts,
  save failure and shutdown cleanup. Add focused validation/routing/persistence
  tests and optimized native checks; compare resident readiness and idle resources
  for the changed startup path. Record skipped checks separately from results.

#### Current feature slice: saved quick-capture output profile

Implemented in the working tree (2026-11-12): Settings → Capture output offers
Copy only, Save only, Save and copy (legacy default) and Annotate first. The saved
choice applies to quick/delayed region, display and window captures, including
tray/hotkey commands. Since 2026-12-26 every selection shows the editor tools and the
profile also decides what Enter does; see [the capture overlay](../ui-redesign.md#one-capture-overlay).
New screenshot stays open and its outputs remain explicit. Region sessions snapshot their choice; ordinary jobs snapshot it
before worker dispatch. Settings changes commit only after persistence succeeds,
and folder/theme/hotkey saves preserve the profile. No profile starts an upload.

Copy only retains one bounded last image in memory without PNG/history output and
clears stale saved-path state. Save only preserves the clipboard. Annotate first
uses the existing editor after capture/region selection, with no source output on
cancel. Copy only/Annotate first reject multi-image capture before native work;
All displays is disabled for these profiles when multiple monitors are present.
Save-capable profiles retain separate per-display files and the existing last-image
clipboard semantics. Per-hotkey task profiles and arbitrary chains remain future
work; this is one saved global choice, not a workflow engine.

Resource cost: one profile enum per controller/region surface and a bounded
single-command deferred graphics request for resident annotate-first. Existing
workers, in-memory pixels, admission limits and output implementations are reused;
no dependency, runtime, thread, cache, polling or resident graphics is added.
Copy-only pixels are a live image consumer, separate from the empty resident base.

Optimized settings and Kit UI checks plus the native synthetic output/editor
fixture pass. Checks cover profile persistence/legacy defaults, failed saves,
single-image admission, snapshot routing, independent clipboard/files/history,
editor cancellation and preservation of the previous capture. Raw verification
data remains local under ignored target directories. Physical hotkey capture,
mixed DPI/accessibility, reference-hardware latency and full soak acceptance remain
open; successful fixtures do not establish those gates.

A short optimized resident comparison against the preceding release build was
completed without capture/clipboard actions. Its samples and machine details stay
only under `target/output-profile-verification/`, excluded from version control.
It is a development regression check, not the five-minute/reference-hardware gate.

#### Current feature slice: Windows active-display capture

The Capture sidebar and Windows tray offer Active display with the saved countdown
delay. After the user focuses an external application, the countdown snapshots
its foreground HWND and resolves the monitor before hiding UI/attaching graphics.
[MonitorFromWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow)
chooses the display with the largest window intersection; MONITOR_DEFAULTTONULL
rejects off-display windows rather than selecting an unrelated primary/nearest
display. Shared validation rejects missing, hidden/minimized, desktop/taskbar and
own application windows. The XCap monitor ID is derived using the pinned Windows
backend's HMONITOR representation, without monitor enumeration on the foreground.

The existing Display request resolves/captures on the worker using existing image
admission, output profiles, cancellation and publication. The request refers to
the display chosen at countdown expiry, even if the window moves afterward.
Native topology/handle reuse races retain the existing display-capture acceptance
limits; mixed DPI, spanning windows, monitor disconnect/replacement and real
foreground-focus/presentation acceptance remain open. The active-display hotkey
is implemented in the follow-up below; non-Windows integration remains open.

Resource cost is one menu item/command and a transient monitor-ID string; there
is no new worker, dependency, runtime, queue, cache, polling or resident timer.
The installed windows-sys dependency enables GDI API bindings for one native
MonitorFromWindow call; the shared short window validation is unchanged. Capture
buffers and worker behavior are reused, so no new capture-latency/process/GPU
measurement is claimed. Optimized tests reject invalid native handles and verify
both active-target countdown cancellations without capture. Separate ignored
native tray-routing and explicit external-window/monitor metadata fixtures remain
available for interactive acceptance; no test here captures the user's desktop.

Hotkey follow-up (2026-11-12): Settings adds a sixth, initially empty Active display
binding. Its command snapshots the foreground application's monitor immediately;
menu/tray retain the saved countdown. Three-/four-/five-binding settings preserve
their exact command order and gain disabled slots; six bindings serialize/reload
and validate with the existing 64-byte, normalization and duplicate rules.
Existing staged registration/persistence/rollback, startup conflict reporting and
native event delivery are reused. Resource cost adds one bounded string, one
Settings-only input and native metadata; concurrent old/new reservations are now
bounded to twelve keys. No worker, runtime, queue, timer, watcher, image allocation
or dependency is added, and all idle/active-image budgets remain unchanged.
Optimized fixtures cover migration, disabled defaults, sixth-slot persistence/
duplicates, event routing and six named UI fields with release on page exit.
Native registration/remapping/startup-conflict checks are extended to Active
display and pass without injecting input, reading pixels or changing the clipboard.
Reference-hardware CPU/memory/latency, native keyboard/focus, topology/DPI and
presentation acceptance remain open; historical hotkey measurements do not
establish a six-command resource result.

#### Current feature slice: Windows active-window capture

Implemented in the working tree (2026-11-12): Active window is a fourth configurable
global capture shortcut, initially disabled. Existing three-element hotkey settings
migrate by appending the disabled slot; other bindings, theme, folder and output
profile remain intact. Restore defaults disables the new slot. Menus no longer
advertise hard-coded shortcut labels after users change their bindings.

The hotkey snapshots foreground HWND/process identity before UI hiding/graphics
attachment. Only short native queries run on the UI thread. Window enumeration,
process revalidation and capture use the existing worker/admission pipeline.
The backend rechecks process identity before grabbing pixels; target validation
rejects own windows, desktop/taskbar surfaces, minimized, stale or changed-process
targets without capturing a fallback desktop.
Source pixels remain in memory and use the selected output profile/editor.

Capture menu and tray expose a configurable (default three-second) active-window
countdown so the user can focus the intended application. It reuses the existing
cancellable delay task; close/Quit cancels it. No foreground tracking hook, polling,
resident timer, thread, runtime, cache or dependency is introduced. Resource cost
is one optional bounded shortcut string, one menu item and a small ID/process
request payload; registration staging now owns at most eight keys. Native window
IDs remain session-scoped; revalidation is not a guarantee against every native
same-process handle-reuse race.

Optimized core/UI, legacy-settings, countdown-cancel, native hotkey/tray and own
window checks pass. An explicit external solid-color fixture verifies capture in
RAM, wrong-process rejection and failure after closing the target. Attempts to
automate foreground focus aborted before capture; full real hotkey/focus and
countdown targeting acceptance remain open alongside mixed DPI/accessibility and
reference-hardware/soak checks. Fixture/machine details stay only under ignored
`target/active-window-verification/`; no raw verification JSON is added to docs.
The optimized release build and a short resident CPU/private-memory comparison
were completed. Raw reports stay in that ignored directory; they do not establish
five-minute idle, physical presentation or reference-hardware acceptance.

#### Current feature slice: repeat the last selected region

Implemented in the working tree (2026-11-12): Windows exposes Repeat last region
in Recent capture, Capture menu, tray and a fifth configurable shortcut, initially
disabled. Three- and four-binding settings preserve existing values and gain the
disabled slot. Before a reusable selection exists, UI/tray entries are disabled.

The controller retains one session-only display ID, physical pixel rectangle and
geometry (origin, dimensions, scale, rotation), never an image/texture. A successful
quick-region crop commits the rectangle before optional editing; canceling that
editor produces no pixels but retains the chosen rectangle. An incomplete/canceled
selection preserves the previous rectangle. Explicit output of a crop from a fresh
full-display editor source also updates it. Imported and derived images cannot
create display-coordinate templates; crop/render outputs clear their source geometry.
Closing the control window preserves the session template; Quit forgets it.

Windows full-display workers read geometry before/after capture and tag the source
only when both readings and returned dimensions agree. Other platforms incur no
new geometry reads for this Windows feature. Repeats resolve the display afresh,
validate geometry/bounds and the existing pixel budget before capture, then recheck
geometry/dimensions before publication. Missing/changed displays invalidate the
template without clipboard/file/history output or fallback to another display.
Same-ID replacement with identical geometry is not distinguishable through the
current session-scoped backend IDs; physical topology/reconnect acceptance remains open.

Resource cost: one bounded ID string (at most 64 bytes) and scalar template,
optional scalar geometry on live source frames, one optional shortcut, one menu
item and two worker geometry readings for full-display sources. There is no new
pixel cache, persisted desktop preview, thread, dependency, timer, polling or undo
snapshot. Shortcut registration staging remains bounded to ten keys. The existing
capture/output/editor pipeline and selected output profile are reused.

Optimized core/UI checks cover legacy settings, geometry/overflow rejection,
absence of retained source pixels, derived-source exclusion and selection cancel.
The explicit native fixture compares direct and repeated 2×2 captures within an
owned opaque test window and rejects a mismatching scale. Native hotkey/tray checks
pass. Raw verification stays under ignored `target/repeat-region-verification/`.
Full physical hotkey, monitor hotplug/mixed-DPI, presentation and reference-machine
soak acceptance remain separate gates; fixture timings are not release acceptance.

### Code and verification entry points

- `crates/app-ui/src/workspace.rs`: Kit screen composition. `window.rs`: Base Root and typed content access. `lib.rs`: native controller/jobs. `redaction_editor.rs`: image interactions and Kit toolbar. `caption.rs`: bounded source-label input/rasterization. `theme.rs` / `assets.rs`: shared presentation.
- `crates/app-core/src/`: capture/pixel ownership, annotation export, storage and uploads. `README.md`: current user workflows/limits. Phase 4/5 notes below retain historical implementation evidence.
- Current checks and release-resource comparisons are recorded in [ui-redesign-verification.json](ui-redesign-verification.json). The opt-in native Linux probe drives synthetic pixels and only this application's windows; the Windows tests below remain separate platform gates.
- Ordinary build: `cargo build --release -p screenshots --offline`. Show the control window: `cargo run -p screenshots -- --show`. Fully quit an older running tray instance before checking a newly built UI; a second launch otherwise forwards to that existing instance.
- Focused editor fixtures: `cargo test --release -p app-ui --offline redaction_editor::tests -- --test-threads=1`. Native opt-in probes are `control_pages_render_and_cancel_hidden_history` and `editor_toolbar_visual_probe` (same test command with `-- --ignored --test-threads=1 --nocapture`). They need Windows desktop access and capture only their own empty/synthetic app windows into ignored `target/ui-preview`; these local PNGs are disposable inspection artifacts, not reference designs.
- Performance evidence: `docs/performance-resident.md`, `docs/region-latency.md` and `docs/control-open-latency.md`. Historical measured runs and their hashes are separate from targets. The sidebar run's 48.03 ms p95 second-frame callback is a development-machine proxy, not physical presentation/input acceptance; CPU/GPU memory, idle/soak and reference-hardware gates remain open.
- At session start, inspect `git status` and the current code. Preserve existing work; do not assume the working tree is clean or that every prior edit still needs applying. No commit/push is required by this handoff.

