# Desktop tools in the app

What the window, the tray and the global shortcuts offer beyond taking one picture.
The command line keeps its own, separately documented contracts.

| Tool | Where | Systems |
| --- | --- | --- |
| Result message | after a capture unless the app window is in front | Windows window; notification elsewhere |
| Upload right away | Settings → Uploads, **off** by default | all |
| Text from screen | Tools, tray, shortcut | Windows' own recognition; `tesseract` elsewhere |
| Pin a region or image | Tools, image menu, message, shortcut | all |
| Scrolling capture | Tools, tray, shortcut | Windows |
| Record video or GIF | Tools, tray, shortcut | Windows |
| Several areas in one picture | Capture, shortcut | Windows |
| Series of screenshots | Tools, shortcut | Windows |
| Create a QR code | Tools | all |
| Combine images | library selection | all |
| Steps after a capture, own programs | Settings → Screenshots | all |
| Trim or convert a recording | image menu | Windows |
| Background and effects | image menu, Settings → Screenshots | all |
| Watched folders | Settings → Files | Windows |
| Upload any file or the clipboard | Upload, shortcut | all |
| Dropbox, S3, SFTP, FTP and Shotlet Cloud | Settings → Uploads | all |
| Up to 16 extra shortcuts | Settings → Shortcuts | Windows |

## Result message

**Settings → General → Desktop message** sets the preview (off, small, medium, large), how long the
message stays (3 to 60 seconds or until closed) and its corner. It waits while the mouse is on it.
Clicking the preview opens the editor. Only a reduced picture of at most 960 × 720 pixels is used for it.
The graphics stay loaded while a message is open, so **Until closed** keeps that memory in use.

## Scrolling capture

Choose the part that scrolls. The app brings that window to the front, puts the mouse in the middle of
the area and turns the wheel (`SendInput`) until two steps change nothing. If nothing moved at all, it
tries `WM_VSCROLL`, then the arrow key and Page Down, the keys only while that window is active. Moving the mouse stops early
and keeps the picture; Esc discards it. `scroll_join.rs` finds how far each step moved by comparing rows.
It ignores a strip at the right edge (scrollbars) and keeps fixed headers and footers once.

Limits: 400 steps, 120 seconds, 256 MiB of pixels. A fixed column beside the moving content prevents a
match, so choose the area without it. Windows running as administrator ignore the wheel. If nothing
moved, there is no picture but a message. If the content changed so much that nothing matches, the
picture ends there and the app says so.

## Recording

Choose an area; recording starts at once or after the chosen delay. A red line marks it, and a small bar
shows the time with **Pause**, **Stop** and **Discard**. Neither is visible in the recording. The same shortcut or tray entry also stops.
Pointer, computer sound, microphone, camera, delay and length are set under Settings → Videos and GIFs;
only the pointer is on by default. Files go to the screenshot folder and are
listed in the library with a preview and their length. Trash, move and retention skip or reject them.

- **Video**: MP4 with H.264 from Windows (Media Foundation), or H.265 when a hardware encoder and a decoder exist (a short
  process asks when the setting is shown; a failing encoder falls back to H.264), up to 30 pictures per second (60 with **Smooth recording**), optional sound (WASAPI, AAC),
  64 × 64 to 4096 × 2304 pixels, at most 60 minutes. Windows N editions need the Media Feature Pack.
- **GIF**: up to 30 pictures per second, or 50 with **Smooth recording** (browsers slow down faster ones), at most 60 seconds, repeats forever. Only changed parts are
  stored. If choosing colors falls behind, pictures wait in a temporary file of at most 2 GB beside the
  recording and are finished after **Stop**; the bar shows how far this is and can still discard it. Only when that
  file is full are pictures left out, and the timing stays right.

One worker thread runs during a recording and none otherwise. A video keeps one picture plus the encoder's
own queue in memory; a GIF keeps the last picture, one waiting picture and
the changed parts of up to three more while they are compressed, each on a thread that ends with it. The file is written under a
temporary name in the same folder and renamed when it is complete. A crash can leave a
`.recording-*.mp4` or `.recording-*.gif` file behind; the temporary file with waiting pictures is removed by Windows. Quitting the app stops and saves the recording.

**Trim or convert** reads the file again with Media Foundation, or picture by picture for a GIF, and always
writes a new one. It works in the background and can be canceled.

**Highlight the mouse** and the camera are drawn into the recorded picture, on the graphics card where the
recording runs there. Both cost nothing while they are off.

## Series of screenshots

One picture is in memory at a time. Between two pictures only a timer waits; it does not exist without a
running series. The series ends when the displays change, when a picture fails or when the app quits, and
keeps what it has saved. An interval that is shorter than a capture takes the next picture right away.

## Several areas

`area_pick.rs` shares one list of areas between the overlays of all displays; `area_compose.rs` copies them
into one picture in physical pixels of the desktop. Gaps are transparent. Displays with different scaling
keep their own pixel size.

## Background and effects

`image_style.rs` works on the pixels in memory, once per picture, and keeps nothing afterwards. For one
picture the result is saved as a new file.

## Watched folders

One thread waits for change notifications of Windows (`ReadDirectoryChangesW`); it does not poll and does not
exist without a watched folder. Up to 8 folders without their subfolders. At most 100 files wait for an upload.

## Language

Texts are English inside the app and in its logs. `language.rs` translates them when they are shown, using
`crates/app-ui/src/language/{de,es,fr,pt,zh-Hans,hi,ru,id,bn,ja,ko}.tsv` (English, tab, translation; `{}` or
numbered `{1}`, `{2}` for changing parts). Only the chosen language is parsed (none for English), and switching languages releases
the previous catalog immediately. **Like the system** detects the OS language on Windows, Linux and macOS;
Traditional Chinese (`zh-TW`, `zh-HK`, `zh-MO`, `zh-Hant`) falls back to English. The tray menu follows the
choice on every system.

No font files are bundled; the system finds the fonts for each script. Only while Simplified Chinese
or Japanese is chosen the app names one itself (`Microsoft YaHei UI` or `Yu Gothic UI` on Windows, `PingFang SC`
or `Hiragino Sans` on macOS), so that the signs have the shape of that language. On Linux the text engine takes
`Noto Sans CJK SC` for Chinese, Japanese and Korean, so some Japanese signs have their Chinese shape there, and
`Noto Sans Devanagari` and `Noto Sans Bengali`. If their characters are missing there, install the Noto packages (Debian/Ubuntu: `fonts-noto-cjk` and `fonts-noto-core`;
Fedora: `google-noto-sans-cjk-sc-fonts`, `google-noto-sans-devanagari-fonts` and `google-noto-sans-bengali-fonts`;
Arch: `noto-fonts-cjk` and `noto-fonts`).

## Upload destinations

S3 and FTP use the transfers of the command line. Logins go to the system's credential store, not into
the settings file. FTP without encryption is offered with that warning. SFTP needs the SHA256
fingerprint of the server key.

Shotlet Cloud (`cloud_account.rs`) is signed in to from the upload settings: the browser opens the website,
one click there connects the app, and the answer comes back to a listener on this computer that lives for at
most ten minutes. The token is in the system's credential store and is valid for uploads and the account
overview only, not for changing the account. Signing out ends it on the server too. The account is read when
the upload settings open, never in the background. Uploads return a link that stays until it is revoked on
the website. `SHOTLET_CLOUD_URL` replaces the server at build time; it has to use HTTPS.

Dropbox (`cloud_drive.rs`) uses OAuth with PKCE in the browser and a listener on this computer that lives
for at most three minutes. The refresh token is in the system's credential store, the access token only in
memory. Links are readable by everyone who has them. The key of the registered app is built in and no secret;
`SHOTLET_DROPBOX_CLIENT_ID` replaces it at build time. Redirect address to register:
`http://localhost:47823/oauth/callback`.

Google Drive and OneDrive are implemented there too, but switched off: the app neither offers nor accepts
them until they are added to `DriveService::OFFERED`.

## Checks

Automated: joining drawn pages with headers, footers and scrollbars; an encoded video read back with
its orientation, colors and times; GIF changes and timing. The ignored test
`an_own_window_is_recorded_and_the_frame_is_not` records only a window it opens itself.
Not checked: real sound, microphones and cameras, pausing a real recording, selections across real displays,
real browsers and other apps while scrolling, displays with different scaling, long
recordings, processor and memory use, and real S3, FTP or cloud servers. Signing in to Dropbox
and uploading there was only tested against a local stand-in.
