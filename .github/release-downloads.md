## Download

| File | For |
| --- | --- |
| `shotlet-windows-x64-setup.exe` | Windows, installs for your user without administrator rights |
| `shotlet-windows-x64.exe` | Windows, standalone, nothing to install |
| `.pkg.tar.zst` | Arch Linux, CachyOS, Manjaro, EndeavourOS: `sudo pacman -U <file>` |
| `.deb` | Debian 13, Ubuntu 24.04, Linux Mint 22 and newer: `sudo apt install ./<file>` |
| `.rpm` | Fedora: `sudo dnf install ./<file>`, openSUSE Tumbleweed: `sudo zypper install --allow-unsigned-rpm ./<file>` |
| `x86_64-unknown-linux-gnu.tar.gz` | Any other Linux x64 with glibc 2.39 or newer, nothing to install |
| `aarch64-apple-darwin.pkg` | macOS on Apple Silicon, preview |
| `aarch64-apple-darwin.app.tar.gz` | macOS on Apple Silicon, preview: the app without an installer |

On Windows an installed alpha offers this update itself. `release.json`, `release.json.sig` and the `.exe.gz` are only needed by the updater, the `.sha256` files are checksums.

Shotlet is also in the [Microsoft Store](https://apps.microsoft.com/detail/9nb2tr1grh5s), signed by Microsoft. A new version can arrive there a few days later.

## Code signing policy

The Windows files here are not signed yet. We are applying to the [SignPath Foundation](https://signpath.org) for free code signing. Read the [code signing policy](https://shotlet.net/code-signing-policy).

## Known limits

- The Windows files have no code-signing certificate, so SmartScreen can warn on the first start.
- The macOS files are a preview: hardly tried on real Macs and not signed by Apple. If macOS refuses to open the app, run `xattr -cr /Applications/Shotlet.app`.
- An area ends at the edge of its monitor. For more than one monitor, use **Several areas**.
- Windows N editions need the Media Feature Pack to record video.
- The setup asks you to quit a running copy first. Uninstalling keeps your settings, history and images.

Please report problems under [Issues](https://github.com/lejylabs/shotlet/issues), security problems [privately](https://github.com/lejylabs/shotlet/security/advisories/new).
