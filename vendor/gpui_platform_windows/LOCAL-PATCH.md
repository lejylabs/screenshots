# Local Windows backend patches

Base: published `gpui_platform_windows` 0.3.0 (Apache-2.0), archive SHA-256
`95287a8a84146797f782a341fabb59650cb433cb24c5b02711406c3a5b30b700`,
<https://github.com/zed-industries/gpui> revision `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, path `crates/gpui_platform_windows`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

- **Drop and drag-out:** `file_drop*.rs`, `drop_registration*.rs`, `native_drop_*.rs` and their use in
  `clipboard.rs`, `events.rs`, `platform.rs` and `window.rs`. Files, images and links are read by an
  isolated, bounded helper process, never on the UI thread. Obsolete drops are cancelled, and a closed
  window receives nothing. See `docs/clipboard-import-output.md`.
- **Closing with an open dialog:** `route_window_close` sends the close request to the dialog's owner
  exactly once.
- **`VK_SNAPSHOT` is named `printscreen`**, so a shortcut field can record it. Windows sends only its
  key-up to applications.
- **Border above the content:** `WindowBorderOffset` measures it instead of assuming half of the
  height. Pop-ups have none, so a fullscreen one sat 4 pixels too high.
- AccessKit 0.25.2 / accesskit_windows 0.35.3, and two features of the `windows` crate for the helper.

Dropped with 0.3.0, because upstream has it: the synchronous close notification in WM_DESTROY.
