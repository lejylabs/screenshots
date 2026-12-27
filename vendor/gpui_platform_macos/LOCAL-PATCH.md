# Local macOS backend patches

Base: published `gpui_platform_macos` 0.3.0 (Apache-2.0), archive SHA-256
`c824aeadb7d718d6407c7cb61912844a89e948085419446b641af737657d3afd`,
<https://github.com/zed-industries/gpui> revision `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, path `crates/gpui_platform_macos`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

- **Drop and drag-out:** files, images and links from the pasteboard are read by the app's isolated
  worker (`incoming_drop.rs`). Outgoing files are limited, copy-only and bound to the exact drag
  session, also when a window closes meanwhile. One built-in icon replaces the lazy file icons.
  See `docs/clipboard-import-output.md`.
- **Graphics lifetime:** the platform keeps the Metal instance-buffer pool weakly. Renderers and
  their pending GPU callbacks own it, so closing the last window can release it.
- AccessKit 0.25.2 / accesskit_macos 0.27.3. The `objc2-uniform-type-identifiers` dependency is gone,
  because only the replaced icon code used it.
