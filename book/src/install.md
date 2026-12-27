# Install and update

You need Windows 11, or Windows 10 version 2004 or later, 64-bit (x64). Pick one file from the newest entry on the [releases page](https://github.com/lejylabs/screenshots/releases):

| File | For |
| --- | --- |
| `screenshots-windows-x64-setup.exe` | Installs for your user account, no administrator rights needed |
| `screenshots-windows-x64.exe` | Runs from any folder, installs nothing |

Both contain the same program and use the same settings. The files do not have a Windows code-signing certificate yet, so SmartScreen may warn about the first download.

## Updates

The app looks for a new version when its window first opens after a start, then at most once a day. A dialog shows what is new; **Update now** downloads the update and restarts the app. After **Later**, a hint beside the version at the bottom left opens the dialog again. If you close the dialog during the download, the app restarts only when you ask it to. An update is accepted only if it is signed with the key built into the app. If a new version crashes before its window appears, the previous one is restored.

**Settings → General → Updates** switches the automatic check off. Two more switches there decide what is offered:

- **Preview versions**: alpha and beta versions.
- **Nightly builds**: the newest state of development, up to once a day. The tests have passed, but nobody has tried the build. After switching this off, you keep the installed build until a newer regular version appears.

## Uninstall

Uninstall it under the installed apps in Windows, or delete the standalone file. Switch off **Start with the system** first if you use the standalone file. Settings, library and screenshots stay; [Files and settings](settings.md) lists where they are.
