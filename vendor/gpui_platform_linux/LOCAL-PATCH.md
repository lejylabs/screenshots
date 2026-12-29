# Local Linux backend patches

Base: published `gpui_platform_linux` 0.3.0 (Apache-2.0), archive SHA-256
`661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51`,
<https://github.com/zed-industries/gpui> revision `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, path `crates/gpui_platform_linux`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

- **zbus 6:** ashpd 0.14 and accesskit_unix 0.24.2 replace the versions on zbus 5 and zvariant, which
  are unmaintained. Accessibility, portals and the keyring behave as before.
- **Clipboard and drop:** image offers are read asynchronously with limits. Incoming and outgoing
  drags own their data until delivery or cancellation (`incoming_drop.rs`, `outgoing_drag.rs`,
  `drop_metadata.rs`, `clipboard_image_read.rs`). An inherited Wayland socket stays usable.
  See `docs/clipboard-import-output.md`.
- **Graphics lifetime:** Wayland and X11 release the shared GPU context after their last window. The
  connection and the clipboard stay, and the next window creates the context again. The compositor's
  GPU hint is copied instead of consumed, so a later context picks the same adapter.
  `resident_graphics_tests.rs` checks both under a private compositor.
- **Desktop settings:** appearance and button layout from the portal reach the windows after the client
  state is released. Upstream keeps it borrowed, so a window callback that asks the platform for
  anything ends the program with "RefCell already mutably borrowed" (`docs/linux-start.md`).
  `desktop_settings_reach_windows_that_use_the_platform` checks it under a private display.

No timer, poll, worker or cache is added.
