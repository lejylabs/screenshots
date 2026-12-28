# Third-party notices

## Earlier versions of this app

This app is licensed under the GNU General Public License, version 3 or later. Up to commit
`3e66bba` its code was published under the MIT License. That code is still part of it, and this
notice stays with it:

MIT License

Copyright (c) 2026 lejylabs

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Rust Windows batch argument serialization

`crates/app-core/src/windows_child_batch.rs` adapts the Windows batch argument
serialization in Rust 1.100.0's standard library under its MIT license option:
https://github.com/rust-lang/rust/blob/1.100.0/library/std/src/sys/args/windows.rs

Copyright (c) The Rust Project Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do
so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The vendored GPUI core 0.3.0 and cosmic-text 0.19.0 retain their upstream
licenses. Their maintained SVG/font dependency migration and glyph-coverage
adapter are documented in `vendor/gpui/LOCAL-PATCH.md` and
`vendor/cosmic-text/LOCAL-PATCH.md`. The GPUI Component Windows menu uses the
same upstream resvg family; no application layout/design was changed.

The vendored GPUI backends 0.3.0 for Windows, Linux, macOS and wgpu
(`gpui_platform_windows`, `gpui_platform_linux`, `gpui_platform_macos`,
`gpui_renderer_wgpu`) retain their upstream Apache-2.0 license. The vendored
AccessKit Unix 0.24.2, AccessKit AT-SPI common 0.21.2, AT-SPI 0.30.0 and its
common and proxies crates 0.14.0 retain their published versions and original
MIT and/or Apache license files. Every copy has a `LOCAL-PATCH.md` that names
the source revision, the archive checksum and the local changes.

The specialized cancellable history-thumbnail reduction is derived from the
image crate 0.25.10 `src/imageops/sample.rs` and `src/math/utils.rs`, under its
MIT license option. Its dimension, sampling and channel-rounding behavior is
kept compatible with that version. The upstream MIT notice follows:

MIT License

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

---

Explicit lossy WebP export uses libwebp 1.6.0 through libwebp-sys 0.14.4.
The archive includes Google's BSD license and patent grant as
`licenses/libwebp-sys-0.14.4/COPYING` and `PATENTS`, together with dependency
metadata. The full source notices reside in the crate's `vendor` directory.

The application uses GPUI Base 1.1.0 (Apache-2.0) and Zed's published GPUI 0.3.0
(Apache-2.0). Their source, license and provenance are available through Cargo.lock:
https://github.com/longbridge/gpui-kit and https://github.com/zed-industries/gpui.

Several files in `crates/app-ui/src/ui` contain code adapted from GPUI Component 1.1.0,
and `crates/app-ui/src/ui/test.rs` from GPUI Kit 1.1.0, both by Longbridge under the
Apache License, Version 2.0: https://github.com/longbridge/gpui-kit, revision
`69b14e8f8481e4e675b179c38dfff33e29b304f5`. The files were shortened and changed for
this application; each one names its origin at the top. The license text is that of GPUI
and GPUI Base and at https://www.apache.org/licenses/LICENSE-2.0.

The embedded UI icons in `crates/app-ui/assets/icons` are provided by Lucide. Their
notices follow.

ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The following Lucide icons are derived from the Feather project:

airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out

The MIT License (MIT) (for the icons listed above)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The vendored HarfRust 0.16.2 retains its upstream MIT license and the Unicode
license of its data in `vendor/harfrust/LICENSE` and `LICENSE-UNICODE`. Its observational preprocessing-budget
exhaustion patch, opt-in legacy-kern admission bounds and exact upstream
provenance are documented in `vendor/harfrust/LOCAL-PATCH.md` and
`vendor/harfrust/KERN-BOUND.md`.
Existing upstream shaping defaults remain unchanged; the editor refuses
exhausted preprocessing or legacy caches without a bounded admission proof.

GPUI's test-only font fixtures retain the exact IBM Plex Sans and Lilex files
from Zed revision `d2a4fb6ded7c470be25d1541281da3882495b65b`. Their original SIL
Open Font License texts are retained beside the fonts under
`vendor/gpui/test-assets/fonts/ibm-plex-sans/license.txt` and
`vendor/gpui/test-assets/fonts/lilex/OFL.txt`. These files support toolkit
unit tests and are not loaded into the application.

Dates and times use Jiff 1.1 and jiff-core under their Unlicense-or-MIT terms.
Application RFC3339 validation is original boundary code preserving the
previously accepted spellings; it does not copy or rename Chrono source.
