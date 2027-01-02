# Changelog

Downloads for every version are on the [releases page](https://github.com/lejylabs/shotlet/releases).

## Unreleased

- The interface is now also available in **Spanish** (Español), **French** (Français), **Portuguese** (Português), **Simplified Chinese** (简体中文), **Hindi** (हिन्दी), **Russian** (Русский), **Indonesian** (Bahasa Indonesia), **Bengali** (বাংলা), **Japanese** (日本語) and **Korean** (한국어), selectable under **Settings → General → Language and start** or via **Like the system**.
- **Shotlet Cloud**: sign in with the browser under **Settings → Uploads**. The cloud is optional and not open to everyone yet.
- **Name on the server** now also applies to Shotlet Cloud, and new installations send a random name.
- Uploads can be up to **5 GiB** instead of 64 MiB, show their progress for every destination and have no time limit while something moves. Shotlet Cloud also takes sound, checks your plan before sending and tries again if the connection breaks.
- **Upload with Shotlet** in the Windows Explorer shows a message with a small picture and the progress as soon as it starts.
- **Delete from the server…** in the upload history, for Shotlet Cloud and S3 storage.
- **Move to the Recycle Bin…** in the library.
- **Link format**: copy links as Markdown, HTML, BBCode or in your own format.
- Recordings: choose **which microphone and camera** to use, and **record sound only**.
- Editor: **dashed and dotted lines**, five kinds of **arrows**, **round corners**, **shadows**, and steps with letters or Roman numbers.

## 0.1.10

- The library can **resize**, **convert** and **split** pictures and add a **watermark** made of text or a picture, also for several pictures at once. The result is always a new file.
- **Compare two images…** marks in red what is different.
- **Upload folder…** sends a folder as one ZIP file with one link.
- **Upload with Shotlet** in the right-click menu of the Windows Explorer, for files and folders. Switch it on under **Settings → Uploads**.
- **QR code** shows the link of an upload as a code.
- An added shortcut can have its own format, folder and effects.
- Shortcuts can pause by themselves while a game or another program fills the screen.
- New in the editor and on the frozen screen: choose the **font** of texts, place a **mouse pointer** or an **emoji**, **copy a part** of the picture, and paint over something with the **smart eraser**.
- Recognized text can open in a small window to **correct** it. Switch it on under **Settings → Screenshots**.
- Pinned images can be **transparent** and have a border.
- Fixed: the buttons of a pinned image flickered while the pointer was on them.
- The color picker writes HEX, RGB, HSL, HSV, CMYK or a number.
- **Measure in pixels** has a ruler, shows diagonal and angle, and stays open so that you can move the edges to the exact pixel. `Enter` copies the size.
- Recordings: choose the **video quality**, record as **H.265** if your PC can, and show the camera **rounded or as a circle**.

## 0.1.9

- **After a capture** can do more, in any combination: ask with a menu at the mouse pointer, pin, show in folder, start your own programs, and copy the text, the file or its path instead of the picture.
- **Series of screenshots** takes pictures of an area at a fixed interval.
- Upload to **Dropbox** after signing in with the browser.
- Recordings can highlight the mouse pointer and clicks, and show the camera in any corner.
- **Create QR code…** makes a code from text or a link, and the library combines several pictures into one.
- Shortcuts can be paused, and each saved region can have its own.
- The last region is remembered after a restart.
- New switches for a sound, a shadow around windows, windows without title bar and opening the link after an upload.
- Text in the editor can have any size from 8 to 160 pixels.
- The desktop message with the preview also appears while the Shotlet window is open behind other windows.
- Updates are less than half as large to download, from the one after this version on.
- A downloaded update is kept when you quit before restarting, instead of being downloaded again.
- If you use Shotlet only from the tray, it now looks for updates too, at most once a day after a capture. The tray menu shows **Update available**.
- The Windows setup is dark when Windows is.
- Fixed: when another program blocked the file during an update, Shotlet said that the new version does not work here and stopped offering it. It now says what happened and lets you try again.

## 0.1.8

- The window is tidier. The ways to capture are large buttons on top, with **After capture** directly below. **⋯** has every other way, and a right click on a button sets a delay, a result or an upload destination for that way alone.
- Tools such as **Copy text** and **Measure** start with one click from the left column. The command search is in the middle of the title bar. At the bottom, the version and updates are on the left, messages and the save folder on the right.
- While no screenshot is saved, the latest one is shown large and Shotlet says that it is only in memory.
- The editor window has its tools in one bar with **Copy**, **Save** and **Upload** at the top right.
- Settings use the layout of the main window, with fewer and clearer groups, and some themes can be chosen by their picture. Shortcuts are a table with columns. A changed number is kept when you press `Enter` or leave the field.
- The tray menu is shorter and shows the shortcuts. **New screenshot** is on top, rarer captures and tools are in submenus, **Latest screenshot** edits, copies, uploads or pins it, and **After capture** can be changed there. **Stop recording** and **Pause** come first while recording.
- The library is sorted by day and reads older pictures while you scroll. Cards name the program and window instead of the file, and copy with one click. **Undo** brings a removed picture back.
- Tags are added and removed one by one.
- The editor bar is shorter: related tools share a place. Stroke widths are drawn, and you can mix any color.
- Upload destinations and upload settings share one page, and the destination per command is beside its shortcut. The upload history shows small pictures and opens links in the browser.
- Fixed: the right-click menu of text fields was dark in light themes.

## 0.1.7

- Fixed: on a computer without the Visual C++ runtime, Shotlet did not start and Windows reported that `VCRUNTIME140.dll` was missing. The program no longer needs it.
- Fixed: Windows did not find `shotlet` in a terminal. The setup now adds its folder to PATH unless you switch that off, and the uninstall removes it. Installed copies get this by running the new setup once; the built-in update replaces only the program.

## 0.1.6

- GIF recordings have 30 instead of 12 pictures per second. **Smooth recording**, until now **Smooth video**, raises this to 50, the most that browsers play. If a large area moves a lot, Shotlet finishes the GIF after **Stop** instead of leaving pictures out; the bar shows the progress.
- Fixed: a quick click that selects a window or the whole screen could save a tiny, almost invisible picture when the mouse moved a little. It now takes the window or screen that was under the pointer when the button went down.

## 0.1.5

- Fixed: the frozen screen lay 4 pixels too high on Windows, so the frame at the top was cut off and a thin strip at the bottom stayed uncovered. The frame now also stays visible around maximized windows.
- Fixed: a right click that cancels a selection no longer opens the menu of the program below.
- A double-click on the tray icon opens the window without showing the selection first. One click therefore waits for the double-click time set in Windows.
- The **Shotlet** theme is now dark throughout: panels, fields and lines match the dark background.
- GIF recordings stay smoother when most of the picture changes.
- Screenshots on Windows are taken a little faster.
- The library shows its previews sooner, and saving a screenshot takes less work.

## 0.1.4

- The app is now called **Shotlet** and has a new icon. Settings, library, saved logins and the shortcut keys stay as they are.
  - The program is now `shotlet.exe`, on Linux and macOS `shotlet`. Change scripts that call `screenshots`.
  - Versions up to 0.1.3 cannot find this update by themselves, because the project page moved. Download it once from the releases page. Running the setup replaces the installed copy; a standalone file can simply be replaced.
  - Linux: the new package replaces the one called `screenshots`. A copy installed with `screenshots-install` has to be uninstalled with it first.
  - Linux and macOS: switch **Start with the system** on again if you used it.
- New theme **Shotlet**: the default look, darker and in the coral of the new logo. Choose it in **Settings → General → Appearance**.
- Versions no longer contain files for macOS. They are part of the nightly builds, so that a missing build computer for macOS does not hold back a version for Windows and Linux.
- Fixed: on Linux the program ended right at the start on some desktops, such as KDE on a CachyOS live stick. If a start still fails, it tries X11 and software graphics and then says what is missing.
- Linux packages for Arch, CachyOS and Manjaro (`.pkg.tar.zst`) and for Fedora and openSUSE (`.rpm`), beside the one for Debian and Ubuntu.
- Fixed: the entry in the Linux application menu did not open the program. It now also has an icon.

## 0.1.3

- Less memory in the tray: an image that was only copied is released after 2 minutes instead of 10 if no window is open. Until then you can still edit, save or pin it; closing the window starts the wait again.
- Less memory while pasting bitmaps, recognizing text, pinning the last screenshot and capturing a window without its frame.
- The preview of **Blur** appears sooner on large screenshots.
- One click on the tray icon freezes the screen at once instead of waiting for a second click. A double-click still opens the window.
- A shortcut or a click on the tray icon right after closing the window or the selection is no longer lost.
- Fixed: with **Include the mouse pointer**, a screenshot failed and the window opened instead while the pointer was a hand, a busy ring or a "not allowed" sign.
- Dialogs, messages, switches and tooltips finish their movement in about half the time, and the menus at the side open sooner.

## 0.1.2

- New tools in the editor and on the frozen screen: **Speech balloon**, **Magnify**, **Insert image** (also with `Ctrl+V`) and **Cut out a strip**.
- On Windows an area can be dragged over several displays.
- The screen freezes sooner after the shortcut: the picture is taken while the window is still being prepared.
- A click right after the shortcut finds the window under the pointer, including menus and the taskbar.
- Scrolling capture tries the scrollbar and the keyboard when a window ignores the mouse wheel.
- File names are short: `Screenshot 2026-12-28 21-42-05.png`. A taken name gets a number instead of random characters after every name, and `{time}` no longer contains milliseconds; use `{ms}` for them.
- [More placeholders](settings.md#file-names) for file names, among them program, window title, size, counter and random IDs (cuid2), with a menu to insert them and an example that follows what you type.
- An own pattern for names when the program is known, and subfolders by pattern such as `{year}/{month}`. **One folder per month** became the subfolder `{year}-{month}`.
- **Name on the server** chooses whether uploads are called `screenshot.png`, like the file or at random.
- Fixed: a finished recording was lost if another file took its name in the meantime.
- Themes of your own have a color picker; the codes no longer have to be typed.
- The settings are sorted anew: **Videos and GIFs**, **Uploads** and **System** are pages of their own, the desktop message is under **General**, and setting up a destination is separate from the current one. No setting was changed.
- The search in the settings also finds the titles of rows, groups and pages.
- Fixed: the screenshot format and the text language could not be chosen when their page was opened from the list at the side.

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
