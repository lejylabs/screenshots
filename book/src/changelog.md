# Changelog

Downloads for every version are on the [releases page](https://github.com/lejylabs/screenshots/releases).

## 0.1.1

- 17 color themes, dark and light: Ayu, Catppuccin, Cobalt, Dracula, GitHub, Gruvbox, Monokai, Nord, One Light, Solarized and Tokyo Night. The appearance is now chosen from a menu.
- [Themes of your own](settings.md#themes): change the colors in the app and share them as a small JSON file.
- Fixed: importing a settings backup could turn on automatic uploads. They now always stay off until you turn them on.
- The app is now licensed under the GNU General Public License, version 3 or later, instead of the MIT License.
- Fixed: after drawing on a new screenshot, choosing the area asked what to do instead of following **After capture**. It now copies or saves at once; hold `Ctrl` while releasing the mouse to keep the area open.
- The next screenshot no longer waits until the last one is copied and saved. Up to three are worked on at once; a screenshot that could not be saved stays available even if you go on capturing.
- Videos are recorded and encoded by the graphics card where Windows supports it, in a process of their own that gives all memory back afterwards. HDR displays, areas across several displays and Windows 10 keep the previous way.
- **Smooth video** records 60 instead of 30 pictures per second.
- The library keeps small previews and no longer decodes every image each time it opens. A preview is deleted together with its entry and is not part of backups.
- Less memory for the editor, the selection and long scrolling captures; several displays are captured at the same time.

## 0.1.0

The first regular version.

- First packages for **Linux** (x64) and **macOS** (Apple Silicon). They are built and tested automatically, but have hardly been tried on real computers. Scrolling capture and recording are available on Windows only.
- **New screenshot** and window captures now do what **After capture** says instead of always asking. Hold `Ctrl` while releasing the mouse, or take a tool first, to annotate.
- **Nightly builds** under **Settings → General → Updates** offers the newest state of development. It replaces the switch **Preview versions**.
- **Report a bug** opens a new report that already contains your version.
- Buttons, fields, menus and dialogs are now the app's own and no longer come from a component library. Layout and controls stay the same; check boxes, switches and fields react more clearly to the pointer.
- Updated libraries, among them the user interface framework GPUI.

## 0.1.0-alpha.5

**Recording**

- Sound of the computer and the microphone in videos, and your camera in the corner
- Pause, a delay before the start and a fixed length
- Trim a recording, or convert between MP4 and GIF

**Capture and pictures**

- Several areas in one picture, also across displays
- Background, space, round corners, shadow, border and looks, for one picture or every new screenshot

**Library and app**

- Tags, window title and program, all of them searchable
- Watched folders, with uploads if you want them
- Proxy for uploads and updates
- German as a second language
- The tray icon shows what the app is doing: upload progress, recording, pause, success or failure. The tray menu on Linux also copies text or a color, uploads the latest image and opens the folder.
- Updated libraries
- Fixed: after a start into the tray, automatic uploads did not know the destination until the window was opened.

## 0.1.0-alpha.4

**Region capture**

- A click takes the part of a window you point at, for example only the page of a browser. Point at the title bar for the whole window.
- Arrow keys move the pointer by exactly one pixel, with Shift by ten. An area that is already drawn moves instead.
- Hold Space while dragging to move the area.
- The mouse wheel zooms the magnifier.
- The surroundings are dimmed less, so you can still read them.

**Tray and start**

- One click on the tray icon takes a screenshot, a double-click opens the app. A single click waits briefly for a second one.
- Starting the app opens its window. When it starts with Windows, it stays in the tray.

**Appearance**

- Classic is the default for new installations. If you already use the app, your appearance stays as it is.
- The version is shown at the bottom left. The list of shortcuts there is gone; the settings still show it.
- Fixed: the icons for reporting a bug, pinning and recording were missing.

## 0.1.0-alpha.3

- The app looks for updates at every start instead of only once a day. You can turn this off under Settings → General → Updates.
- "What is new" shows formatted release notes instead of raw text.
- The title bar shows the version of the app.
- A red bug button beside the search opens the issue list on GitHub.

## 0.1.0-alpha.2

- SFTP uploads: set up a server with a password or a private key. The server's SHA256 host key fingerprint is required.
- Region capture starts sooner: the capture process now starts together with the graphics instead of after them.
- Less memory in the tray: an image that was only copied is released after 10 minutes if no window is open. Until then you can still edit, save or pin it.
- Pinned images share a limit of 256 MiB, in addition to the limit of 12 images.

## 0.1.0-alpha.1

First public version.

- Capture a region, window or display, then crop, annotate and hide private details before copying or saving
- Scrolling captures, and screen recording as MP4 (no sound) or GIF
- Copy text and QR codes from the screen, pick colors, measure, pin images on top
- Searchable image library
- Uploads only to destinations you set up yourself; uploading after a capture is off by default
