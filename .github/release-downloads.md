## Download

| File | For |
| --- | --- |
| `screenshots-windows-x64-setup.exe` | Windows, installs for your user without administrator rights |
| `screenshots-windows-x64.exe` | Windows, standalone, nothing to install |
| `.pkg.tar.zst` | Arch Linux, CachyOS, Manjaro, EndeavourOS: `sudo pacman -U <file>` |
| `.deb` | Debian 13, Ubuntu 24.04, Linux Mint 22 and newer: `sudo apt install ./<file>` |
| `.rpm` | Fedora: `sudo dnf install ./<file>`, openSUSE Tumbleweed: `sudo zypper install --allow-unsigned-rpm ./<file>` |
| `x86_64-unknown-linux-gnu.tar.gz` | Any other Linux x64 with glibc 2.39 or newer, nothing to install |
| `.pkg`, `.app.tar.gz` or `.tar.gz` (`aarch64-apple-darwin`) | macOS on Apple Silicon |

On Windows an installed alpha offers this update itself. `release.json` and `release.json.sig` are only needed by the updater, the `.sha256` files are checksums.

## Known limits

- The Windows files have no code-signing certificate, so SmartScreen can warn on the first start.
- The macOS files are not signed by Apple. If macOS refuses to open the app, run `xattr -cr /Applications/Screenshots.app`.
- An area ends at the edge of its monitor. For more than one monitor, use **Several areas**.
- Windows N editions need the Media Feature Pack to record video.
- The setup asks you to quit a running copy first. Uninstalling keeps your settings, history and images.

Please report problems under [Issues](https://github.com/lejylabs/screenshots/issues), security problems [privately](https://github.com/lejylabs/screenshots/security/advisories/new).
