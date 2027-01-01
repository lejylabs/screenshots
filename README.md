<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/logo/shotlet-logo-white.svg">
    <img alt="Shotlet" height="64" src=".github/logo/shotlet-logo-dark.svg">
  </picture>
</h1>

[![download][download badge]][releases] [![guide][guide badge]][guide] <a href="https://github.com/lejylabs/shotlet/actions/workflows/ci.yml"><img alt="CI" height="28" src="https://github.com/lejylabs/shotlet/actions/workflows/ci.yml/badge.svg?branch=main"></a> [![Windows 10 and 11][windows badge]][releases] [![license][license badge]](LICENSE) ![rust 1.100][rust badge] [![Ko-fi][kofi badge]][kofi]

A fast, open-source screenshot tool for Windows: capture, annotate, copy, save and share, without an account and without anything running in the background that you did not ask for. Written in Rust with a native, GPU-drawn interface.

[**Download**][releases] the app, try the capture demo on [**shotlet.net**][website], read the [**Guide**][guide] or [report a problem][issues].

<a href="https://apps.microsoft.com/detail/9nb2tr1grh5s">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/badges/store-light.svg">
    <img alt="Download from the Microsoft Store" height="44" src=".github/badges/store-dark.svg">
  </picture>
</a>

> **Early version.** Usable every day on Windows, but expect rough edges. The Linux and macOS packages are new: they are built and tested automatically, but have hardly been tried on real computers.

[![Freezing the screen, marking up an area and pasting it into a chat](.github/media/shotlet.webp)](.github/media/shotlet.mp4)

<sub>An animation of how it works. Click it for the video with sound.</sub>

## Install

Windows 11, or Windows 10 version 2004 and later, 64-bit (x64). Get it from the [**Microsoft Store**][store], or pick one file from the newest entry on the [releases page][releases]:

| File | For |
| --- | --- |
| `shotlet-windows-x64-setup.exe` | Installs for your user account, no administrator rights needed |
| `shotlet-windows-x64.exe` | Runs from any folder, installs nothing |

Both files contain the same program, share the same settings and update themselves the same way. They do not have a Windows code-signing certificate yet, so SmartScreen may warn about the first download. Updates are checked against a signing key built into the app.

The copy from the Store is signed by Microsoft, so this warning does not appear. The Store updates it, and it keeps its own settings and library. A new version can arrive there a few days later.

## What it does

- **Capture** a region, window, single control, display or all displays, the last region again, an exact region in pixels, or any of it after a countdown.
- **Annotate before anything leaves the screen**: crop, shapes, lines, arrows, pen, text, numbered steps, highlight, spotlight, blur, pixelate and solid redaction, on the frozen screen or in a window.
- **Scrolling capture** for content longer than the screen.
- **Record** an area as MP4 video or GIF. Optional: sound, microphone, camera, pause and a fixed length. Trim and convert afterwards.
- **Read from the screen**: copy text (OCR), read QR codes, pick a color, measure in pixels, pin a region on top.
- **Make it presentable**: background, shadow, round corners and looks.
- **Find it again**: a library with tags, searchable by window and program, with editing, export and upload.
- **Upload where you want**: your own HTTP server, Dropbox, S3-compatible storage, SFTP, FTPS or FTP, or an imported ShareX uploader (`.sxcu`). Coming soon: [Shotlet Cloud](https://shotlet.me), optional online storage.
- **Automate** the same functions from the [command line](docs/README.md#command-line).

![The image library](book/src/images/library.png)

## Shortcuts

These work everywhere in Windows and can be changed under **Settings → Shortcuts**, where you can also add up to 16 more.

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+E` | New screenshot: choose an area or window; hold `Ctrl` while releasing to annotate it |
| `Ctrl+Shift+R` | Quick region: the same, with its own setting for what happens afterwards |
| `Ctrl+Shift+S` | Primary display |

The tray icon takes a new screenshot with one click, opens the window with a double click and shows the menu with a right click. The [guide](https://shotlet.net/guide/shortcuts) lists the keys for selecting and editing.

## Privacy

- Screenshots stay on your computer. An upload happens only when you start one, or after you switch on **Upload right away**, which is off by default.
- There is no telemetry and no account.
- The app asks GitHub for a new version when its window first opens after a start or after a capture, then at most once a day. The copy from the Microsoft Store never does. This can be switched off under **Settings → System → Updates**; downloading and installing always need a click.
- Upload logins are kept in the credential store of the system, not in the settings file.
- Use **Redact** for secrets. Blurred or pixelated text can sometimes be reconstructed.

## Platforms

| System | State |
| --- | --- |
| Windows x64 | Supported, with releases |
| Linux (X11, Wayland) | Packages for x64. Compiled and tested automatically, little tested on real desktops |
| macOS | Preview for Apple Silicon, not signed by Apple. A version can lack it if GitHub had no Mac free to build it. Compiled and tested automatically, little tested on real Macs |

Scrolling capture and recording in the app are available on Windows only.

## Known limits

- On Linux and macOS an area cannot span several displays.
- Displays with different scaling have had little testing.
- Scrolling capture cannot control programs that run as administrator.

## Build from source

You need [Rust](https://rustup.rs) (the pinned version installs itself), [Git LFS](https://git-lfs.com) for the bundled fonts and, on Windows, the Visual Studio C++ build tools.

```sh
git lfs install
git clone https://github.com/lejylabs/shotlet
cd shotlet
cargo run --locked --release -p shotlet
```

System packages for Linux, tests and the project layout are described in the [development guide](book/src/development.md).

## Contributing

Bug reports and pull requests are welcome. Please include the version from the status bar, your Windows version and the steps that lead to the problem, and check screenshots for private content before attaching them. For code, start with the [development guide](book/src/development.md) and the [engineering rules](AGENTS.md).

## License

[GNU General Public License, version 3 or later](LICENSE): you may use, change and share this app, and whoever passes on a changed version has to publish its source code under the same license. Versions up to 0.1.0 were released under the MIT License. Bundled components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

[download badge]: .github/badges/download.svg
[store]: https://apps.microsoft.com/detail/9nb2tr1grh5s
[releases]: https://github.com/lejylabs/shotlet/releases
[guide badge]: .github/badges/guide.svg
[website]: https://shotlet.net
[guide]: https://shotlet.net/guide/
[windows badge]: .github/badges/windows.svg
[license badge]: .github/badges/license.svg
[rust badge]: .github/badges/rust.svg
[kofi badge]: .github/badges/kofi.svg
[kofi]: https://ko-fi.com/lejy
[issues]: https://github.com/lejylabs/shotlet/issues
