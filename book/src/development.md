# Development

Read the [engineering rules](https://github.com/lejylabs/shotlet/blob/main/AGENTS.md) first. The [performance contract](https://github.com/lejylabs/shotlet/blob/main/PLAN.md#performance-contract--all-versions-and-features) sets the budgets; they are targets, not measured claims.

## Set up

- Rust: `rust-toolchain.toml` pins the version, rustup installs it.
- Git LFS: the fonts in `vendor/` are LFS objects. A build needs the real files, not the LFS pointers.
- Windows: Visual Studio C++ build tools. The setup program additionally needs Inno Setup 6.
- Linux: the packages listed under "Install Linux native build dependencies" in the [setup action](https://github.com/lejylabs/shotlet/blob/main/.github/actions/setup/action.yml). PipeWire must be newer than the version in Ubuntu 24.04.
- macOS: Xcode command line tools.

```sh
cargo run --locked -p shotlet             # opens the window
cargo run --locked -p shotlet -- --tray   # Windows: tray icon only
cargo run --locked -p shotlet -- --help   # command line
```

On Windows only one copy runs per user. Quit a running one first, otherwise the new build only brings the old window to the front.

## Layout

| Path | Content |
| --- | --- |
| `apps/desktop` | The program: startup, tray, command line, child processes |
| `apps/installer` | `shotlet-install` for the portable archives |
| `crates/app-core` | Capture, images, storage, uploads, settings. Does not depend on the UI |
| `crates/app-ui` | Windows, editor, overlay, theme |
| `crates/shared` | Types used by several crates |
| `xtask` | Packaging, release and measuring: `cargo xtask` |
| `book` | This guide, built with mdBook |
| `website` | [shotlet.net](https://shotlet.net), built with Astro |
| `docs` | Technical reference and evidence |
| `vendor` | Patched dependencies. Build inside this workspace so that they apply |

[UI implementation](https://github.com/lejylabs/shotlet/blob/main/docs/ui-redesign.md) lists the UI modules, [DESIGN.md](https://github.com/lejylabs/shotlet/blob/main/DESIGN.md) the design rules.

## Check a change

```sh
cargo xtask check   # before every push: Clippy and the fingerprints of the vendored sources
cargo test --locked -p app-core <name>
cargo test --locked -p app-ui <name>
```

- Tests marked `#[ignore]` can open windows, read the real screen or replace the clipboard. Read the test before running one.
- Do not run `cargo fmt` on the whole workspace: it rewrites files that have nothing to do with your change. Format new files with `rustfmt --edition 2024 <file>`.
- A new icon must be listed in `crates/app-ui/src/assets.rs`; a test checks this.
- GitHub tests pull requests and every push to `main` on Windows and Linux; the job `check` sums up the result. Code for the other system is only compiled there. macOS is built and tested with every version and nightly build. Changes that only touch documentation or the website skip the tests; the list is in `.github/scripts/changes.sh`.

## Change this guide

The pages are in `book/src`. With [mdBook](https://rust-lang.github.io/mdBook/) installed, `mdbook serve book` shows them while you edit. Changes on `main` are published automatically at [shotlet.net/guide](https://shotlet.net/guide/).

## Change the website

The source is in `website`; its [README](https://github.com/lejylabs/shotlet/blob/main/website/README.md) explains how to preview it. Colors, icons, themes and the logo come from the files of the app, so a change there also changes the website. Changes on `main` are published automatically.

## Measure

```sh
cargo xtask bench                      # Windows: capture times against config/performance-baseline.json
cargo xtask measure-idle --seconds 30  # Windows: idle processor time and memory, needs a release build
```

`measure-idle` starts the app; quit other copies first. Latest results: [performance](performance.md).

## Release

See [releases and updates](https://github.com/lejylabs/shotlet/blob/main/docs/releasing.md) and [packaging](https://github.com/lejylabs/shotlet/blob/main/docs/packaging.md).
