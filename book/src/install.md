# Install and update

You need Windows 11, or Windows 10 version 2004 or later, 64-bit (x64). Get it from the [Microsoft Store](https://apps.microsoft.com/detail/9nb2tr1grh5s), or pick one file from the newest entry on the [releases page](https://github.com/lejylabs/shotlet/releases):

| File | For |
| --- | --- |
| `shotlet-windows-x64-setup.exe` | Installs for your user account, no administrator rights needed |
| `shotlet-windows-x64.exe` | Runs from any folder, installs nothing |

Both files contain the same program and use the same settings. They do not have a Windows code-signing certificate yet, so SmartScreen may warn about the first download.

## The copy from the Microsoft Store

- Microsoft signs it, so SmartScreen does not warn.
- The Store updates it. A new version can arrive there a few days later, and there are no nightly builds.
- It has its own settings and library. **Settings → System → Settings file** moves settings from another copy, but no destinations, history, pictures or logins.
- **Uninstalling it also deletes its settings and library.** Saved screenshots stay.
- **Upload with Shotlet** in the Explorer menu is not available.

Use only one copy at a time: both want the same shortcuts.

## Updates

This is about the files from the releases page; the Store updates its copy itself.

The app looks for a new version when its window first opens after a start, then at most once a day. If you only use shortcuts and the tray, it checks after a capture instead and shows **Update available** in the tray menu. A dialog shows what is new; **Update now** downloads the update and restarts the app. After **Later**, a hint beside the version at the bottom left opens the dialog again. If you close the dialog during the download, the app restarts only when you ask it to. A finished download is kept if you quit first. An update is accepted only if it is signed with the key built into the app. If a new version crashes before its window appears, the previous one is restored.

**Settings → System → Updates** switches the automatic check off. **Nightly builds** there also offers the newest state of development, whenever there is something new to try. The tests have passed, but nobody has tried the build. After switching this off, you keep the installed build until a newer regular version appears.

## Uninstall

Uninstall it under the installed apps in Windows, or delete the standalone file. Switch off **Start with the system** first if you use the standalone file. Settings, library and screenshots stay, except for the copy from the Microsoft Store, as described above; [Files and settings](settings.md) lists where they are.
