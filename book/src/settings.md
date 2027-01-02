# Files and settings

| What | Where |
| --- | --- |
| Screenshots | `Pictures\Screenshots`, changeable under **Settings → Files** |
| Settings | `%APPDATA%\lejylabs\shotlet\config` |
| Library | `%LOCALAPPDATA%\lejylabs\shotlet\data` |
| Upload logins | Windows Credential Manager |

The copy from the Microsoft Store keeps settings and library in the `LocalState` folder of its package, below `%LOCALAPPDATA%\Packages`. Windows deletes them when you uninstall it.

Copies from before the app was called Shotlet keep using `lejylabs\screenshots` in both places.

**Settings → System → Settings file** exports and imports settings, without destinations, history, pictures or logins. An import never turns on automatic uploads; do that yourself afterwards if you want them.

| Settings page | What you find there |
| --- | --- |
| General | Themes, language, startup, quitting, desktop message |
| Screenshots | What happens after a capture, own programs, delay, mouse pointer, windows, series, background and effects, text language |
| Videos and GIFs | Sound, which microphone and camera, the camera's corner and shape, video quality and format, mouse pointer and its highlight, smooth recording, start and length |
| Files | Save folder, subfolders, [file names](#file-names), formats and quality, library, watched folders |
| Shortcuts | Global shortcuts, their results and, with saved destinations, where each command uploads to |
| Uploads | Current and saved destinations, logins, automatic upload, copying the link and its format, metadata, import and export |
| System | Updates, nightly builds, proxy, backup, diagnostics |

The search field covers all pages, including the titles of rows and groups.

## File names

**Settings → Files → Folder and names** decides what new screenshots, videos and GIFs are called, for example `Screenshot 2026-12-28 21-42-05.png`. **Insert** writes a placeholder at the cursor, and the example below follows what you type. Files saved earlier keep their names.

| Placeholder | Stands for |
| --- | --- |
| `{date}`, `{time}` | `2026-12-28`, `21-42-05` |
| `{year}`, `{month}`, `{day}`, `{hour}`, `{minute}`, `{second}`, `{ms}` | One part of date and time |
| `{app}`, `{title}` | Program and window title, if known |
| `{width}`, `{height}` | Size in pixels |
| `{counter}`, `{counter:4}` | A running number, here `7` and `0007` |
| `{random}`, `{random:12}` | Random characters, 8 unless you give a length of up to 32 |
| `{cuid2}`, `{cuid2:10}` | A random ID that cannot be guessed, 24 characters unless you give a length from 2 to 32 |

- A name that is taken gets a number, such as `Shot (2).png`. Nothing is overwritten.
- **Names with a program** is used instead when the program in the picture is known. For a whole display that is the program in front.
- Characters that a file name cannot contain become `_`. What is not known is left out together with its separators.
- **Subfolder** sorts new files below the save folder, for example `{year}/{month}` or `{app}`. Counter and random characters only work in file names.
- A window title may be private. It becomes part of the file name only if you use `{title}`, even if **Remember window and program** is off.

## Themes

**Settings → General → Appearance** offers Classic, Shotlet, Dark and Oldschool, and well-known dark and light color themes such as Ayu, Cobalt or Nord.

**New…** makes a theme of your own out of the colors of the chosen one. Click a color and choose it with the pointer or the arrow keys, or type its code. The app shows every change at once, and closing the dialog without saving discards it. **Export…** writes the chosen theme into a file to share, **Import…** adds and selects one. Up to 32 own themes are kept in the settings and are part of their backup.

A theme file can also be written by hand:

```json
{
  "version": 1,
  "name": "My theme",
  "colors": {
    "background": "#1e1e2e",
    "surface": "#181825",
    "title_bar": "#11111b",
    "border": "#45475a",
    "text": "#cdd6f4",
    "muted": "#a6adc8",
    "accent": "#cba6f7",
    "selection": "#45475a",
    "danger": "#f38ba8",
    "warning": "#f9e2af",
    "success": "#a6e3a1"
  }
}
```

Only `background`, `text` and `accent` are required. A light background makes a light theme. Colors that would be hard to read are shown lighter or darker; the file keeps them as they are. Color themes use the layout of Classic.

## Proxy

**Settings → System → Proxy** offers the proxy of the system, none, or your own HTTP proxy such as `proxy.example:8080`. It applies to HTTP uploads, S3 and updates. FTP and SFTP always connect directly, and a proxy with a password is not supported.
