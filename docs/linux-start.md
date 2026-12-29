# Starting on Linux

Status (2026-12-29): implemented. Checked on the unchanged CachyOS image 261123 in a virtual machine and
with KWin and Xvfb in a container, not with a real graphics card.

## The crash

Version 0.1.3 ends on start on the CachyOS image 261123, in its unchanged Plasma session, with
"RefCell already mutably borrowed" (`wayland/client.rs:1417`, or `x11/client.rs:693` through X11).

While the program starts, the desktop portal reports appearance and button layout. GPUI's Linux backend
kept its client state borrowed while it told the windows. A window callback also runs the app's pending
work; ours starts the resident services, which ask the platform for the session type and so borrow the same
state. Unwinding then often ends in a segmentation fault in Mesa. It depends on when the portal answers,
not on the graphics card. Without a session bus 0.1.3 starts on the same image.
`vendor/gpui_platform_linux` now releases the state first.

## Older images

A second crash needs Mesa 25.2 or older and no Vulkan driver; no CachyOS image from 250530 to 261123
contains `vulkan-radeon`. There every EGL config on Wayland is for windows only, while wgpu 31 asked for
one that also supports pbuffers, so the first window failed with "No GPU adapters found". The published
0.1.3 package reproduces this under KWin with the Mesa of the images 250828 (25.2.1) and 251129 (25.2.6),
and starts with that of 260124 (25.3.4) and later. X11 is not affected, so the
start is repeated there. The cause is gfx-rs/wgpu#11459; its fix is not copied, as current images do not
need it.

## When a start fails

`apps/desktop/src/linux_start.rs` acts on a panic of the main thread until the first window has drawn.
The panic hook replaces the program with `exec` before anything unwinds, once each:

1. through X11, if both `WAYLAND_DISPLAY` and `DISPLAY` are set,
2. with software graphics (`LIBGL_ALWAYS_SOFTWARE=1`, no Vulkan driver).

An inherited `WAYLAND_SOCKET` is never replaced by another display server. The X11 step keeps the session
marked as a Wayland session, so captures still go through the portal. Programs started by the app inherit
these variables until it is closed.

If no step works, the program says what is missing on stderr and in a notification and ends with code 1.
`logs/start-error.log` in the app data holds the reason of every step of the last failed start, also when
a later step worked. Home, user, socket and other private paths are replaced; nothing is sent anywhere.

A driver that ends the process itself, by a signal or `abort`, cannot be caught this way.

A successful start costs one panic hook, a few environment lookups and one extra frame request. There is no
thread, timer or second process, and nothing of this is compiled on Windows and macOS.

## Testing

- `cargo test -p screenshots linux_start` checks the steps, the report and the log without a display.
- `desktop_settings_reach_windows_that_use_the_platform` in `vendor/gpui_platform_linux` delivers desktop
  settings to a real window. It is ignored by default and needs a private Wayland or X11 display.
