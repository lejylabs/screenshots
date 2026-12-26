# Releases and updates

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
   or `0.1.0`. Other forms are not recognized. Run `cargo check` so `Cargo.lock` follows, and commit.
2. `cargo build --locked --release -p screenshots`
3. `cargo xtask update-release` signs the program and writes the three files to
   `target/update-release/v<version>/`. It publishes nothing.
4. Create the GitHub release `v<version>` with exactly these files; the command prints the call.
   Do not change a file afterwards, its signature or checksum would no longer match.

A release without `release.json` and `release.json.sig` is ignored, so a release that is still
being uploaded is never offered.

## What the app does

- It asks GitHub when a window opens, at most once a day; Settings → General → Updates turns that off.
  The request contains no user or device data beyond what any web request reveals.
- Preview versions are offered to preview installations, or when switched on.
- Downloading and restarting each need a click. Restarting waits until captures, uploads and the
  editor are finished.
- Size and SHA-256 are checked after the download and again before the exchange. The old program is
  kept as `screenshots.previous.exe`. If the new version crashes before its window appears, the old
  one is restored and started. The copy is removed at the next start after a successful update.
- Copies managed by `screenshots-install` or MSIX and read-only folders are never changed.

Signing the update does not replace a Windows code-signing certificate; SmartScreen can still warn
about the first download from the website.
