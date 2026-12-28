# Workspace on native GPUI

The presentation layer uses the GPUI 0.3.0 family directly, with the app's own controls in
`crates/app-ui/src/ui`. It started on GPUI Kit and left it on 2026-12-28; layout and
behavior stayed. Dark is the minimal appearance; Oldschool retains compact navigation
and colorful function icons; Classic, the default since 0.1.0-alpha.4, is a One Dark chrome mapping. The Rust capture/image/storage/upload core and its
explicit output/cancellation contracts are reused.

## Ownership

- `workspace.rs`: window composition, form state, running-work banners and status bar.
- `window.rs`: every window has a `gpui-base` Root; native jobs address its typed
  content without bypassing the Root. Decorated windows open with the
  `TitleBar` options so the caption follows the appearance. Quit still waits
  for active work.
- `ui/`: the controls, one file each. `ui/tokens.rs` holds every design value,
  `ui/theme.rs` the colors GPUI draws with, `ui/root.rs` dialogs, messages and tooltips,
  `ui/test.rs` the helper that drives a window in tests.
- `theme.rs`: the chosen appearance. The controls are set up with the first window.
- `assets.rs`: serves the Lucide icons listed in `ui/icon.rs`.
- `workspace/commands.rs`: the one command list behind menus, command search and pickers.
- `workspace/nav.rs`: left column; `library.rs`: grid and detail panel; `sources.rs`: exact
  region; `uploads.rs`: upload history and destinations; `settings.rs`: the settings pages.
- `tools.rs`: screen text, QR, color and measuring; the desktop app installs the workers.
- `selection.rs`: window and control targets, crop grips, dimming, magnifier and size label shared
  by the screen tools and the editor.
- `redaction_editor.rs`: the in-memory image canvas; `redaction_editor/toolbar.rs`: its
  tool, option and output controls.
- `ui_gallery.rs`: ignored Windows test that saves pictures of the app's own windows with
  synthetic data to `target/ui-preview/gallery` (`UI_GALLERY_THEME=all` for all, or names such as `"Ayu Light,Cobalt"`).
- `caption.rs`: bounded document-label editing and native alpha-mask rasterization;
  its 512-byte/four-line admission and pixel geometry remain domain constraints.
- `app-core`: capture, image operations, SQLite, credentials, exports and uploads.

## One capture overlay

Every selection uses the same overlay per display and hosts the existing editor in it; there is
no second editor or toolbar. The overlay window owns lifecycle and geometry checks, the editor
owns the frozen pixels, and closing the overlay releases both. Behavior follows ShareX where the
product goals leave it open.

| Started with | Opens |
|---|---|
| New screenshot, Region, Region with countdown | Overlay; releasing a drag or clicking a window finishes at once |
| Last region, exact region | Overlay with that area already chosen; Enter finishes |
| Window, active window | The window's own pixels, so nothing covering it is included; straight to the configured action, Annotate first opens the editor |
| Whole display(s) | No tools, straight to the configured action; Annotate first opens the editor |

- Choosing the area runs the configured action, also after drawing. Holding Ctrl on release or
  Annotate first keeps the overlay open. The area can then be moved and resized, and marks stay
  where they were drawn.
- Enter and a double click in the area run the configured action, Space takes the whole display.
- Right click ends the current entry or drag, else removes the mark, else the area under the
  pointer, else cancels. Escape cancels a text entry or pen stroke first, then the capture.
- One display carries the tools. They follow the pointer until something is being edited there;
  other displays stay dimmed. An area cannot span displays.
- Screen text, QR, color and measuring keep their own simple picking without the toolbar.

The ignored `overlay_toolbar_presentation_cost` compares reused fullscreen overlays with
synthetic 2560×1440 pixels. On 2026-12-26 (development build, one display, 20 rounds each) the
second frame came after 9.7 ms without and 10.1 ms with the toolbar (medians). This is not an
end-to-end capture measurement.

The application has one UI framework, GPUI, and `gpui-base` on top. Optional JavaScript extensions,
speech, syntax engines, profilers and capture streams are not enabled. Cargo.lock
freezes the matched dependency family. The Windows teardown safety fix is part
of upstream GPUI since 0.3.0; other local changes to the backend, its license and
provenance are in `vendor/gpui_platform_windows`.

## Behavior and verification

`gpui-base` owns text editing, focus and the states for screen readers; `ui/` owns menu
placement/dismissal, dialogs, messages and everything drawn. Library search is created at page entry
and released with its subscription at exit; obsolete jobs and popup commands are
rejected by revision/identity. Theme changes keep the existing background save
and rollback behavior. UI appearance does not change annotations or exported
pixels. Linux image-label fonts now resolve independently of the UI theme.

Headless integration tests drive the production workspace: disabled capture,
keyboard navigation, search Unicode/byte bounds/Escape, scoped menu safety,
controlled checkbox state, transparent overlay surfaces, Escape cancellation and
waiting for work during Quit.

The opt-in native X11 probe drives only this application's windows and a synthetic
PNG. It covers the real menu, Dark and Oldschool appearances and persistence, compact layout,
multiline labels with Unicode, Save only, original preservation and normal Quit.
It never captures the desktop, uploads or copies image output to the clipboard.
Its native window events bypass OS mouse/keyboard injection.

To rerun it on Linux/X11, set `SCREENSHOTS_NATIVE_PROBE_ROOT` to an absolute path
and set `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` beneath it. Unset
`WAYLAND_DISPLAY`, install ImageMagick, and run:

```sh
cargo test --locked -p app-ui native_probe::native_kit_workspace_and_editor -- --ignored --nocapture --test-threads=1
```

Machine-readable results, optimized observations and exact binary hashes are in
[ui-redesign-verification.json](archive/ui-redesign-verification.json). Native screenshots
below are generated from the isolated probe, with metadata removed.

## Optimized resource comparison

Three interleaved launches per version used an empty 1060×760 production window
with isolated settings on the same Linux X11/XWayland session. Median process
private mappings were 216.0 MiB before and 226.7 MiB with the former GPUI Kit (+10.7 MiB, +5.0%).
Median short idle CPU samples were 0.20% of one core for both; 0–0.40% readings
and a five-second sample are too coarse for the five-minute idle gate. No sampled
physical disk I/O occurred. The release binary grew from 58.1 to 74.5 MiB.

Both versions exceed the existing 100 MiB visible-shell private-memory target on
this development host. These figures include private driver mappings; app-owned
GPU allocations were not isolated. The rewrite adds component/root/input/icon
facilities while keeping its optional runtimes off. This is a relative regression
check, not reference-hardware or full resource acceptance. Exact samples and the
compared binary hashes are in the verification JSON.

## Screenshots

These pictures predate the December 2026 main window. Current ones come from the
`ui_gallery` test.

| Dark | Oldschool |
| --- | --- |
| ![Dark workspace](archive/design/dark.png) | ![Oldschool workspace](archive/design/oldschool.png) |

![Library menu](archive/design/library-menu.png)

![Native image editor with synthetic pixels](archive/design/editor.png)

## Limits

Native functional inspection here is Linux X11/XWayland. The complete Windows
GNU workspace and opt-in test bodies type-check locally with MinGW-w64. Windows
MSVC receives a CI compile check of those same paths; interactive Windows,
macOS, mixed DPI, screen-reader acceptance and the full reference-hardware resource
budgets remain separate gates. No successful compile or headless test establishes
physical presentation/input latency or complete platform acceptance.
