# Files and settings

| What | Where |
| --- | --- |
| Screenshots | `Pictures\Screenshots`, changeable under **Settings → Files** |
| Settings | `%APPDATA%\lejylabs\screenshots\config` |
| Library | `%LOCALAPPDATA%\lejylabs\screenshots\data` |
| Upload logins | Windows Credential Manager |

**Settings → General → Backup** exports and imports settings, without destinations, history, pictures or logins. An import never turns on automatic uploads; do that yourself afterwards if you want them.

| Settings page | What you find there |
| --- | --- |
| General | Themes, language, startup, updates, proxy, backup |
| Capture | What happens after a capture, countdown, desktop message, mouse pointer, background and effects, recording, text language |
| Files | Folder, file names, month folders, formats and quality, watched folders |
| Shortcuts | Global shortcuts and their results |
| Upload destinations | Destinations, logins, metadata |

The search field covers all pages.

## Themes

**Settings → General → Appearance** offers Classic, Dark and Oldschool, and well-known dark and light color themes such as Ayu, Cobalt or Nord.

**New…** makes a theme of your own out of the colors of the chosen one. The app shows every change at once, and closing the dialog without saving discards it. **Export…** writes the chosen theme into a file to share, **Import…** adds and selects one. Up to 32 own themes are kept in the settings and are part of their backup.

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

**Settings → General → Network** offers the proxy of the system, none, or your own HTTP proxy such as `proxy.example:8080`. It applies to HTTP uploads, S3 and updates. FTP and SFTP always connect directly, and a proxy with a password is not supported.
