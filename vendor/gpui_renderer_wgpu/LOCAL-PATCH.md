# Local wgpu renderer patches

Base: published `gpui_renderer_wgpu` 0.3.0 (Apache-2.0), archive SHA-256
`4e18c61ed6fc8c58788a14d847138a601f80e35298c7a51c03e5063624ab1a60`,
<https://github.com/zed-industries/gpui> revision `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, path `crates/gpui_renderer_wgpu`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out. The upstream benches are left out
too.

- **Color glyphs:** Swash looks up the COLR, CBDT and sbix tables, so the unmaintained ttf-parser
  (RUSTSEC-2026-0192) is not needed.
- **Unused surface pipeline removed:** the pipeline, its layout and its parameter types. Surfaces were
  never drawn by this renderer. This saves one pipeline for each pipeline rebuild.

Dropped with 0.3.0: render targets for paths that are created on demand. Upstream no longer has
separate targets for paths.

The unit tests need workspace fonts and `naga`, which the published package does not contain.
