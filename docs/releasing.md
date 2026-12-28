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
   `git push origin main v<version>`. The **Release build** workflow (`.github/workflows/release.yml`)
   builds Windows, Linux and macOS (Apple Silicon) in parallel while the Rust workflow tests the
   same commit. It fails if the tag does not match the version, or if the tests or the dependency
   policy did not pass on `main` for the same code.
3. Only when the whole run is green, download the artifacts and try them:
   `gh run download <run id> --name screenshots-windows-v<version> --dir target/ci-release`
   `gh run download <run id> --name screenshots-linux-v<version> --dir target/ci-linux`
   `gh run download <run id> --name screenshots-macos-v<version> --dir target/ci-macos`
4. With the tagged commit checked out, `cargo xtask update-release --binary target/ci-release/screenshots.exe`
   signs the Windows program and writes it, the setup beside it and the signature files to `target/update-release/v<version>/`. It publishes
   nothing and never replaces an existing folder.
5. Create the GitHub release `v<version>` with the signed Windows files plus the downloaded Linux
   and macOS packages; the command prints the call.
   Do not change a file afterwards, its signature or checksum would no longer match.

This private key is deliberately not a GitHub secret: access to the repository alone must not be
enough to ship an update to everyone.

A release without `release.json` and `release.json.sig` is ignored, so a release that is still
being uploaded is never offered.

To build locally instead: `cargo build --locked --release -p screenshots`, then
`cargo xtask windows-setup` (needs Inno Setup 6) and `cargo xtask update-release`.
`packaging/windows/check-setup.ps1` installs and uninstalls a setup as a test.

## Linux and macOS packages & provenance attestations

The **Release build** workflow (`.github/workflows/release.yml`) builds:

- **Linux (`x86_64-unknown-linux-gnu`, on `ubuntu-24.04` / glibc 2.39 baseline):** portable
  `.tar.gz`, Debian `.deb`, and `.sha256` sidecars via `cargo xtask`, verified with
  `cargo xtask package-smoke` against Ubuntu 24.04's stock `libpipewire-0.3.so.0`.
- **macOS (`aarch64-apple-darwin`, on Blacksmith's macOS 15 runner):** portable `.tar.gz`, `.app.tar.gz`, `.pkg`, and
  `.sha256` sidecars via `cargo xtask`, verified with `cargo xtask package-smoke`. macOS builds are
  currently unsigned (no Apple Developer ID), so testers may need to clear Gatekeeper quarantine
  (`xattr -cr /Applications/Screenshots.app`).

Once the test and dependency checks pass, the `attest` job signs SLSA build provenance for the
Linux and macOS packages via GitHub Artifact Attestations (Sigstore). Users can verify any
downloaded package without importing a manual key:

```sh
sha256sum -c screenshots-<version>-x86_64-unknown-linux-gnu.deb.sha256
gh attestation verify screenshots-<version>-x86_64-unknown-linux-gnu.deb --repo lejylabs/screenshots
```

## Nightly builds

The same workflow builds `main` every night if code changed since its last successful run there, or
on request. It publishes the build as a pre-release once the Windows and Linux tests and the
dependency policy have passed for the same code. The app offers it only where **Nightly builds** is
switched on; turning that off leads back to the next regular version.

A nightly is named after the version it was built on top of, the day and the workflow run:
`0.1.0-alpha.5.nightly.20261228.42` comes after `0.1.0-alpha.5` and before `0.1.0-alpha.6`. After
the release `0.1.0` it is `0.1.1-nightly.20261228.42`. The app shows this version at the bottom left
and puts it into a new bug report, and `git show v<version>` finds the commit. The seven newest
nightly releases stay online; the tags are kept.

Builds of other branches, and all builds while the key is missing on GitHub, are only artifacts of
their run, kept for 14 days.

### The nightly key

Nightlies are signed on GitHub, with a key of their own. The app accepts that key
(`config/nightly-public-key.txt`) for nightly versions only, so whoever gets hold of it can reach
people who switched nightlies on, but nobody else. `release-keys/nightly-private.pem` is the copy on
the release computer. To set it up on GitHub, once:

1. Create the environment `nightly` in the repository settings and allow only the branch `main`.
2. `gh secret set NIGHTLY_KEY --env nightly < release-keys/nightly-private.pem`

To replace a leaked key, delete the secret and the nightly releases, then create a new pair:

```sh
openssl genpkey -algorithm ed25519 -out release-keys/nightly-private.pem
openssl pkey -in release-keys/nightly-private.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > config/nightly-public-key.txt
```

Installed nightlies accept the new key only after a regular version that contains it.

## What the app does

- It asks GitHub when the first window opens after a start, then at most once a day; Settings → General → Updates turns that off.
  The request contains no user or device data beyond what any web request reveals.
- Nightly builds are offered to nightly installations, or when switched on. Installed alpha versions
  are also offered later previews; everyone else gets regular versions only.
- A new version opens a dialog once. After **Later** only a hint beside the version in the status bar
  remains. **Update now** downloads and then restarts if the dialog is still open; otherwise the status
  bar offers the restart. Nothing restarts while captures, uploads or the editor are in use.
- Size and SHA-256 are checked after the download and again before the exchange. The old program is
  kept as `screenshots.previous.exe`. If the new version crashes before its window appears, the old
  one is restored and started. The copy is removed at the next start after a successful update.
- Copies managed by `screenshots-install` or MSIX and read-only folders are never changed.

Signing the update does not replace a Windows code-signing certificate; SmartScreen can still warn
about the first download from the website.
