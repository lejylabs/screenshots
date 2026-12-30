# Releases and updates

Windows users choose between two downloads that contain the same program:

- `shotlet-windows-x64.exe`, the standalone version: runs from any folder, installs nothing.
- `shotlet-windows-x64-setup.exe`: installs for the current user without administrator rights
  (`%LOCALAPPDATA%\Programs\Shotlet` by default), with a Start menu entry and an entry under
  installed apps. Uninstalling keeps settings, history and images.

Both use the same settings folder and update themselves the same way.

The Windows app updates itself from this repository's GitHub releases. It trusts a release only
if `release.json` is signed with the key whose public half is compiled in from
`config/update-public-key.txt`. Linux and macOS check the same releases and open the download page.

## winget

The **Winget** workflow offers every regular version to `microsoft/winget-pkgs` as `lejylabs.Shotlet` after its release
is published. It needs the repository secret `WINGET_GITHUB_TOKEN`, a classic GitHub token with only the scope
`public_repo`, and does nothing until Microsoft has accepted a first version, which is submitted by hand.

## Microsoft Store

The same workflow builds a package for the Microsoft Store, which is handed in by hand: [store.md](store.md).

## The signing key

`release-keys/update-private.pk8` is ignored by Git. Keep an offline backup. If it is lost, installed
copies can never be updated again; if it leaks, whoever has it and access to the releases can ship
code to every user. `cargo xtask update-key` created it and refuses to replace it.

GitHub holds the same key as the secret `UPDATE_KEY` of the environment `release`. Only a run for a
version tag can ask for it, and only after an admin approved that run. It must never be a secret of
the whole repository, because every workflow could read it there.

## Publishing a version

1. Raise `version` in `crates/app-core/Cargo.toml`: `0.1.0-alpha.2`, `0.1.0-beta.1`, `0.1.0-rc.1`
   or `0.1.0`. Other forms are not recognized. Raise the plain numbers of the workspace version in
   `Cargo.toml` as well, which the native packages use. Run `cargo check` so `Cargo.lock` follows. Rename
   **Unreleased** in `book/src/changelog.md` to the version: that section becomes the release notes,
   followed by `.github/release-downloads.md`.
   Commit, best together with the last change of the release.
2. Run `cargo xtask check`, push `main` and wait until **CI** is green (`gh run watch`). Only then tag
   the commit: `git tag v<version>`, then `git push origin v<version>`. The **Release build** workflow
   (`.github/workflows/release.yml`) builds Windows, Linux and macOS in parallel. It stops within seconds if
   the tag does not match the version, if the changelog has no section for it, or if the tests or the
   license check have not passed on `main` for the same code. If the tag came too early, re-run the
   failed job once CI is green; the tag stays. A failed check for security advisories does not stop a
   release, the run shows a warning with a link. Read it before you approve.
3. The run then waits for approval. Download the artifacts first and try them:
   `gh run download <run id> --name shotlet-windows-v<version> --dir target/ci-release`
   `gh run download <run id> --name shotlet-linux-v<version> --dir target/ci-linux`
   Check for a warning that the macOS build is missing.
4. Approve the environment `release` on the page of the run. It signs the Windows program and
   publishes all files. Installed copies offer the version from then on, and nobody can change the
   files or move the tag any more.

A release without `release.json` and `release.json.sig` is ignored.

If GitHub cannot sign, `cargo xtask update-release --binary target/ci-release/shotlet.exe` does
it on the computer with the key, with the tagged commit checked out. It writes the files to
`target/update-release/v<version>/`, publishes nothing and prints the command that does.

## Protection of the repository

- Only admins can create version tags. Nightly tags are created by the workflow.
- `main` cannot be deleted or overwritten with a force push.
- Published releases are immutable.
- The environment `release` admits only tags `v*` and needs the approval of an admin, which admins
  cannot skip. The environment `nightly` admits only `main`.
- Secret scanning rejects pushes that contain a known kind of key.

To build locally instead: `cargo build --locked --release -p shotlet`, then
`cargo xtask windows-setup` (needs Inno Setup 6.6 or newer) and `cargo xtask update-release`.
`packaging/windows/check-setup.ps1` installs and uninstalls a setup as a test.

## Linux and macOS packages & provenance attestations

The **Release build** workflow (`.github/workflows/release.yml`) builds:

- **Linux (`x86_64-unknown-linux-gnu`, on `ubuntu-24.04` / glibc 2.39 baseline):** portable
  `.tar.gz` and Debian `.deb` via `cargo xtask`, verified with `cargo xtask package-smoke` against
  Ubuntu 24.04's stock `libpipewire-0.3.so.0`. `packaging/linux/packages.sh` puts the files of the
  `.deb` into an Arch `.pkg.tar.zst` and an `.rpm`, without compiling again. Every package is installed
  and started once on a fresh Ubuntu 24.04, Debian 13, Arch, Fedora and openSUSE Tumbleweed; if one
  fails, nothing is published. All files have `.sha256` sidecars.
- **macOS (`aarch64-apple-darwin`, on `macos-15`):** portable `.tar.gz`, `.app.tar.gz`, `.pkg`, and
  `.sha256` sidecars via `cargo xtask`, verified with `cargo xtask package-smoke`. macOS builds are
  currently unsigned (no Apple Developer ID), so testers may need to clear Gatekeeper quarantine
  (`xattr -cr /Applications/Shotlet.app`).

GitHub often has no free macOS runner and cancels a job that waited for 15 minutes. The macOS build
therefore has three attempts in a row; Windows and Linux are built meanwhile. If none got a runner, the
run shows a warning and the release contains Windows and Linux only. To include macOS after all, re-run
the last macOS job **before** you approve, because a published release cannot be changed. The macOS
tests and Clippy start after the build, so that they do not take a runner away from it, and block nothing.

Once the packages are built, the `attest` job signs SLSA build provenance for the
Linux and macOS packages via GitHub Artifact Attestations (Sigstore). Users can verify any
downloaded package without importing a manual key:

```sh
sha256sum -c shotlet-<version>-x86_64-unknown-linux-gnu.deb.sha256
gh attestation verify shotlet-<version>-x86_64-unknown-linux-gnu.deb --repo lejylabs/shotlet
```

## Nightly builds

Nothing builds them by itself. When there is something new to try, start the same workflow for `main`,
with **Run workflow** on its page or `gh workflow run release.yml --ref main`. It publishes the build as a pre-release. Like a version, it needs a green CI for the same code first. The app offers it only where **Nightly builds** is
switched on; turning that off leads back to the next regular version.

A nightly is named after the version it was built on top of, the day and the workflow run:
`0.1.0-alpha.5.nightly.20261228.42` comes after `0.1.0-alpha.5` and before `0.1.0-alpha.6`. After
the release `0.1.0` it is `0.1.1-nightly.20261228.42`. If `0.1.1` is already entered but not tagged yet,
the name is the same, so the finished `0.1.1` is offered to nightly users too. The app shows this version at the bottom left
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

- It asks GitHub when the first window opens after a start, then at most once a day. Without a window, a
  capture is the occasion for the daily check; there is no timer. Settings → System → Updates turns that off.
  The request contains no user or device data beyond what any web request reveals.
- Nightly builds are offered to nightly installations, or when switched on. Installed alpha versions
  are also offered later previews; everyone else gets regular versions only.
- A new version opens a dialog once. After **Later** only a hint beside the version in the status bar
  remains. **Update now** downloads and then restarts if the dialog is still open; otherwise the status
  bar offers the restart. The tray names a waiting update in its hint and menu. Nothing restarts while captures, uploads or the editor are in use.
- The program is downloaded as gzip (`x86_64-pc-windows-msvc+gzip` in `release.json`), about 40 % of its size, and
  unpacked while it arrives. Versions up to 0.1.8 ignore that entry and take the uncompressed file.
- A finished download survives quitting. The next check compares it with the signed release and offers the
  restart right away, or removes it.
- If the program file stays blocked, for example by a virus scanner, nothing is replaced. The app starts again
  and offers the same download once more.
- Size and SHA-256 are checked after the download and again before the exchange. The old program is
  kept as `shotlet.previous.exe`. If the new version crashes before its window appears, the old
  one is restored and started. The copy is removed at the next start after a successful update.
- Copies managed by `shotlet-install` or MSIX and read-only folders are never changed.

Signing the update does not replace a Windows code-signing certificate; SmartScreen can still warn
about the first download from the website.
