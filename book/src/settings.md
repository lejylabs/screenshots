# Files and settings

| What | Where |
| --- | --- |
| Screenshots | `Pictures\Screenshots`, changeable under **Settings → Files** |
| Settings | `%APPDATA%\lejylabs\screenshots\config` |
| Library | `%LOCALAPPDATA%\lejylabs\screenshots\data` |
| Upload logins | Windows Credential Manager |

**Settings → General → Backup** exports and imports settings, without destinations, history, pictures or logins.

| Settings page | What you find there |
| --- | --- |
| General | Appearance (Classic, Dark, Oldschool), language, startup, updates, proxy, backup |
| Capture | What happens after a capture, countdown, desktop message, mouse pointer, background and effects, recording, text language |
| Files | Folder, file names, month folders, formats and quality, watched folders |
| Shortcuts | Global shortcuts and their results |
| Upload destinations | Destinations, logins, metadata |

The search field covers all pages.

## Proxy

**Settings → General → Network** offers the proxy of the system, none, or your own HTTP proxy such as `proxy.example:8080`. It applies to HTTP uploads, S3 and updates. FTP and SFTP always connect directly, and a proxy with a password is not supported.
