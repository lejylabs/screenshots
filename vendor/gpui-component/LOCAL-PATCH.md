# Local GPUI Component patches

Base: published `gpui-component` 1.1.0 (Apache-2.0), archive SHA-256
`fc086c257e6fe82d2b71bcd895ed95fe45439878b3bc4978ed1f5498188c7920`,
<https://github.com/longbridge/gpui-kit> revision `69b14e8f8481e4e675b179c38dfff33e29b304f5`, path `crates/component`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

- **`paste` becomes `pastey` 0.2.3** under the same dependency name (RUSTSEC-2024-0436). It only
  runs at build time.
- **resvg 0.50** for the icons of native Windows menus, the same version as in `vendor/gpui`.
- **German texts** (`de`) in `locales/ui.yml` for the parts the app shows: dialogs, commands, lists,
  inputs, settings, selections and the window buttons. Every other text falls back to English.

Dropped with 1.1.0, because upstream has it: `web-time` instead of `instant`, Jiff instead of Chrono.

Dropped with 1.1.0, because upstream has it: `build.rs` watches `locales`.
