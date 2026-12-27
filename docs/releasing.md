# Releases and updates

Windows users choose between two downloads that contain the same program:

- `screenshots-windows-x64.exe`, the standalone version: runs from any folder, installs nothing.
- `screenshots-windows-x64-setup.exe`: installs for the current user without administrator rights
  (`%LOCALAPPDATA%\Programs\Screenshots` by default), with a Start menu entry and an entry under
  installed apps. Uninstalling keeps settings, history and images.

Both use the same settings folder and update themselves the same way.

The Windows app updates itself from this repository's GitHub releases. It trusts a release only
if `release.json` is signed with the key whose public half is compiled in from
`config/update-public-key.txt`. Linux and macOS check the same releases and open the download page.

## The signing key

`release-keys/update-private.pk8` is ignored by Git and exists only on the release computer. Keep
an offline backup. If it is lost, installed copies can never be updated again; if it leaks, whoever
has it and access to the releases can ship code to every user. `cargo xtask update-key` created it and
refuses to replace it.

## Publishing a version

1. Raise `version` in `crates/app-core/Cargo.toml`: `0.1.0-alpha.2`, `0.1.0-beta.1`, `0.1.0-rc.1`
   or `0.1.0`. Other forms are not recognized. Run `cargo check` so `Cargo.lock` follows and commit,
   best together with the last change of the release.
2. Tag the commit and push both at once: `git tag v<version>`, then
   `git push origin main v<version>`. The "Windows build" workflow builds while the Rust workflow
   tests the same commit. It fails if the tag does not match the version or the tests do not pass.
3. Only when the whole run is green, download the program and its setup and try both:
   `gh run download <run id> --name screenshots-v<version> --dir target/ci-release`
4. With the tagged commit checked out, `cargo xtask update-release --binary target/ci-release/screenshots.exe`
   signs the program and writes it, the setup beside it and the signature files to `target/update-release/v<version>/`. It publishes
   nothing and never replaces an existing folder.
5. Create the GitHub release `v<version>` with exactly these files; the command prints the call.
   Do not change a file afterwards, its signature or checksum would no longer match.

The private key is deliberately not a GitHub secret: access to the repository alone must not be
enough to ship an update.

A release without `release.json` and `release.json.sig` is ignored, so a release that is still
being uploaded is never offered.

To build locally instead: `cargo build --locked --release -p screenshots`, then
`cargo xtask windows-setup` (needs Inno Setup 6) and `cargo xtask update-release`.
`packaging/windows/check-setup.ps1` installs and uninstalls a setup as a test.

## Nightly builds

The same workflow builds `main` every night if it has changed, or on request. The program is an
unsigned artifact of that run, together with its setup, kept for 14 days; downloading it needs a GitHub login. It reports the
version set in `crates/app-core/Cargo.toml`, is never offered as an update, and is meant for testing only.

## What the app does

- It asks GitHub when the first window opens after a start, then at most once a day; Settings → General → Updates turns that off.
  The request contains no user or device data beyond what any web request reveals.
- Preview versions are offered to preview installations, or when switched on.
- A new version opens a dialog once. After **Later** only a hint beside the version in the status bar
  remains. **Update now** downloads and then restarts if the dialog is still open; otherwise the status
  bar offers the restart. Nothing restarts while captures, uploads or the editor are in use.
- Size and SHA-256 are checked after the download and again before the exchange. The old program is
  kept as `screenshots.previous.exe`. If the new version crashes before its window appears, the old
  one is restored and started. The copy is removed at the next start after a successful update.
- Copies managed by `screenshots-install` or MSIX and read-only folders are never changed.

Signing the update does not replace a Windows code-signing certificate; SmartScreen can still warn
about the first download from the website.
