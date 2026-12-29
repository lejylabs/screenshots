# Physical Windows GDI window capture

Published `xcap 0.11.0`, upstream commit
`ca72fdd6cfb6f2ee5bd48a8e806916428000ec8d`, archive SHA-256
`8facf798212c56a0e03277f71e84f468fb4a219fd0984daa0ada73f8e424730d`, with original
Apache-2.0 license and source. The examples, development files, the GNOME
extension and upstream's own dependency patches are left out.

Windows GDI window capture now renders into the physical `GetWindowRect`
extent under a scoped per-monitor-v2 DPI context, then performs exactly one
validated pixel crop to `DWMWA_EXTENDED_FRAME_BOUNDS`. The prior implementation
guessed a bitmap size, resized it to the DWM extent, then cropped by positive
invisible-border offsets, shrinking normal decorated windows and interpolating
their pixels. No class-name exceptions, interpolation or guessed scale remain.
Invalid/outside DWM rectangles, more than 256 MiB of raw window RGB32 pixels,
and changed raw/DWM/process metadata fail explicitly.

Selected GDI objects and the thread DPI context are restored on every return.
The bitmap is cleared before asking the target to paint. Window output is opaque
RGB8: BI_RGB32's high byte is reserved, so it is not presented as preserved alpha.
Native shadow/alpha preservation, arbitrary applications' WM_PRINT behavior,
protected/minimized windows and mixed-DPI runtime acceptance are not established
by this patch. Dialog/UWP resize heuristics were removed; native calibration for
those classes remains a separate gate rather than silently resampling them.

`src/windows/window_crop.rs` is the pure helper used by production GDI and by
app-core's cross-platform exact-pixel regression tests. A separate Windows
owned-window fixture requires genuine DWM and is an explicit native CI gate;
Wine is not DWM evidence. See `docs/capture-defaults-templates.md` in the parent
repository for the feature contract and measured verification state.

The video and WGC paths are unchanged. Windows monitor rendering
is unchanged; the shared GDI readback now rejects incomplete scanline returns.

Reading the Windows build number passes the buffer size in bytes and checks the
returned length. Upstream passes a number of u16 values.

## Linux Wayland still images

`wayland/capture.rs` keeps only the in-memory screencopy path with a 256-MiB RGBA
bound. Upstream's fallbacks through GNOME, KWin and the portal's Screenshot
interface are left out, because they write PNG files or open a picker. The
application has its own portal source in a bounded ScreenCast/PipeWire worker.

`ImplWindow::all()` returns only X11 and XWayland windows, as in 0.9.10. The
window lists of desktop-specific Wayland bridges that came with 0.11 are not
used: the application cannot capture their handles.

## Linux X11 physical region bounds

A Linux-only `Monitor::physical_geometry` reports raw RandR raster origin/size;
existing logical geometry getters remain unchanged. Native region validation
and root-read origin now use one raw monitor snapshot, independent of Xft DPI,
with checked bounds and X11 coordinate narrowing. This prevents low Xft DPI from
admitting adjacent-monitor pixels and high Xft DPI from rejecting valid far-half
pixels. `physical_region_bounds.rs` is the exact production helper exercised by
app-core fixtures. Private authenticated Xvfb tests additionally cover DPI48/192
and a selected left monitor beside another root raster region; their execution
status is recorded by the parent repository, not inferred from this patch.
The application uses physical metadata for display/region admission. X11
endpoint checks do not establish detection of restored A/B/A topology changes.


## Linux X11 window process

`Window::pid` reads the declared `_NET_WM_PID` first, as in 0.9.10, and asks the
X server only when a window declares none. 0.11 does it the other way round. The
application compares the value with its own reads of `_NET_WM_PID`, and both
differ for sandboxed clients with their own process numbers.

## Linux X11 monitors without exactly one output

0.11 also lists RandR monitors without an output and refuses their rotation, as
well as that of a monitor made of several outputs. Either one made the whole
display list fail. As in 0.9.10, monitors without an output are not listed, and
a monitor of several outputs reports the rotation and frequency of its first.


## Verified native X11 ZPixmap layout

The Linux still-image path now admits the actual TrueColor visual, RGB masks,
image byte order, native scanline padding, request extent and complete reply
extent before decoding. The legacy opaque-alpha contract is preserved. Depth30
channels are rounded to8-bit SDR values; this does not identify an HDR transfer
function, display profile or wide-gamut semantics. Unknown/invalid packing fails
explicitly instead of guessing a depth-based RGB layout.

The preflight adds one bounded metadata round trip on the existing connection.
Decoded output remains one checked RGBA buffer under the256MiB limit. Aligned
8-bit channel layouts use verified byte indexes; other layouts use precomputed
shifts/maxima with the same integer rounding. The per-frame metadata is at most
80stack bytes, with no extra image buffer, worker, connection, cache or idle work.
The upstream archive/version identity stays unchanged. Native exact-pixel and
optimized comparative evidence is recorded with the integration checks; these
software fixtures do not establish physical HDR/profile or reference-hardware
resource acceptance.

## macOS display list

`macos/display_inventory.rs` asks for the number of active displays first and
repeats the query when it changes, instead of stopping at 16 displays.

## Windows display capture

`gdi::capture_monitor` copies the screen into a DIB section and converts it in one pass. The upstream
way copied into a device bitmap, then with `GetDIBits` into a zeroed buffer. Size limits, the opaque
alpha and the number of image buffers (one bitmap, one result) are unchanged.

## Lint policy

`Cargo.toml` allows `deprecated`, `dead_code` and `unused_imports`, because path
dependencies are not lint-capped like registry crates and the unused Wayland
window code stays in the source.

`ImplMonitor` is `Send` on Windows, like `ImplWindow` already was, so that several displays can be
captured at once on scoped threads.
