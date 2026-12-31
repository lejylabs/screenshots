# Uploads

Nothing is uploaded until you set up a destination. After that, an upload starts only when you ask for it, or after every capture if you switch on **Settings → Uploads → Upload right away**.

Set up destinations under **Settings → Uploads** and switch between saved ones with **Upload to** in the left column.

## Your own web server

Press **Set up**, enter the address, choose how the picture is sent (form file or raw image) and how the server answers (the link as text or JSON containing the link). **Send test image** sends a tiny picture to check it. **Remember** keeps the destination for the next start.

For headers, query parameters and other details, write a profile and load it with **Open profile…**:

```json
{
  "url": "https://example.invalid/upload",
  "field": "file",
  "json_pointer": "/url",
  "allow_http": false,
  "headers": {
    "X-Client": "shotlet"
  },
  "query": {
    "format": "json"
  },
  "form": {
    "title": "screenshot"
  }
}
```

[More examples](https://github.com/lejylabs/shotlet/blob/main/docs/README.md#file-formats) are in the repository.

## ShareX uploaders

**Import ShareX…** loads a `.sxcu` file. Uploaders that need functions the app does not support are refused with a message. The [compatibility list](https://github.com/lejylabs/shotlet/blob/main/docs/sharex-runtime.md) has the details.

## Storage and file servers

| Type | You need |
| --- | --- |
| S3 storage | Address, region, bucket and access key. Works with Amazon S3, Cloudflare R2, MinIO and others |
| FTPS, SFTP or FTP | Server, folder and login. SFTP additionally needs the SHA256 fingerprint of the server key |
| Shotlet Cloud | Address and access token. Links expire after the time the cloud allows |

Every file gets a random name here. FTP without encryption sends your password and files readably; prefer FTPS or SFTP.

## Dropbox

Choose **Dropbox** when you add a destination, then **Sign in with the browser…**. Shotlet uploads files of up to 64 MiB into the folder `Shotlet` and gives you a link. **Everyone with the link can open the file.** An administrator of a work account can forbid public links; the file is then uploaded without one and Shotlet says so. **Sign out** beside the destination removes the login from your computer; **Forget** keeps it.

Only if you build Shotlet yourself and want to use an app of your own: create one in the [App Console](https://www.dropbox.com/developers/apps) with access to an app folder, **Allow public clients** turned on, the permissions `files.content.write` and `sharing.write` and the redirect address `http://localhost:47823/oauth/callback`. Then build with its app key in `SHOTLET_DROPBOX_CLIENT_ID`.

## Logins

Tokens and passwords are stored in the Windows Credential Manager, never in the destination file. They require HTTPS. **Forget** removes a destination and leaves its login; use **Remove login** for that.

## Before you upload

- A web server is told the neutral name `screenshot.png`. **Settings → Uploads → Name on the server** can send the name of the file or a random one instead. The name of the file may contain a window title. Copied text always keeps a neutral name.
- **Remove metadata** sends saved images as PNG without embedded metadata. It is off by default.
- Canceling stops sending, but a server may already have received the picture.
- **Open the link** shows every finished upload in your browser. It is off by default.
- The upload history opens or copies a link again. It shows a picture if the library knows exactly one file with that name.
- Removing an entry from the upload history does not delete anything on the server.
