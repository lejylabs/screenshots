# Local GPUI patches

Base: published `gpui` 0.3.0 (Apache-2.0), archive SHA-256
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`,
<https://github.com/zed-industries/gpui> revision `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, path `crates/gpui`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out. So are the upstream
docs, benches and examples, except the one image a unit test reads.

Every change below is still missing upstream in 0.3.0.

- **SVG and fonts:** resvg/usvg 0.49 becomes 0.50, and Skrifa's character map answers whether a font
  has a glyph. This removes the unmaintained ttf-parser (RUSTSEC-2026-0192). 0.51 is not used,
  because it replaces the font selection interface that `svg_renderer.rs` is built on.
- **AccessKit 0.25**, together with the platform packages. `accesskit::Tree` is now `TreeInfo`.
- **Clipboard and drop:** focused encoded clipboard input, bounded pending drop payloads,
  cancellation and test hooks for the app's Paste and Drop. See `docs/clipboard-import-output.md`.
- **`App::open_window_sync` is public.** `open_window` calls it from a later event turn. Capture
  admission, window registration and error handling in the app need the window at the call.
- **`Window::display_id` is public.** It reads the cached display, without asking the system.
- **`GraphicalEnvironment::wayland_session`** passes on that the session is Wayland.
- **Shared RGBA pictures:** `RenderImage::from_shared_rgba` shows a screenshot from the pixels the app
  has anyway. They are converted for the upload only.
- **Windows console policy:** the manifest sets `consoleAllocationPolicy` to `detached`. From Windows 11
  24H2 on, a double-click opens no console window, while a terminal still shows the output.
- **Element memory only while a window is open:** the arena gets its first 1 MiB block with the first
  element and gives all of them back with the last window.
- **Test support only:** the test platform models minimizing as Hidden and activation as Visible, with
  one coalesced callback. Fonts for the unit tests are in `test-assets`: the exact IBM Plex Sans and
  Lilex files with their SIL OFL texts. The app does not load them.

Dropped with 0.3.0, because upstream has it: Jiff instead of Chrono, and releasing graphics after the
last window (`WindowingRequest`).
