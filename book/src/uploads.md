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

Every file gets a random name here. FTP without encryption sends your password and files readably; prefer FTPS or SFTP.

## Shotlet Cloud

Coming soon; sign-up is not open to everyone yet. From the next version on, press **Sign in with the browser…** beside **Shotlet Cloud** in **Settings → Uploads** and confirm once on [shotlet.me](https://shotlet.me). Your uploads then go there, and the settings show your plan and the used storage. **Everyone with the link can open the file** until you delete it. The cloud takes pictures, videos and sound, as large as your plan allows; Shotlet checks that before it sends anything. **Sign out** removes the login from your computer and ends it on the server.

## Dropbox

Choose **Dropbox** when you add a destination, then **Sign in with the browser…**. Shotlet uploads files of up to 5 GiB into the folder `Shotlet` and gives you a link. **Everyone with the link can open the file.** An administrator of a work account can forbid public links; the file is then uploaded without one and Shotlet says so. **Sign out** beside the destination removes the login from your computer; **Forget** keeps it.

Only if you build Shotlet yourself and want to use an app of your own: create one in the [App Console](https://www.dropbox.com/developers/apps) with access to an app folder, **Allow public clients** turned on, the permissions `files.content.write` and `sharing.write` and the redirect address `http://localhost:47823/oauth/callback`. Then build with its app key in `SHOTLET_DROPBOX_CLIENT_ID`.

## Files and folders

- **Upload file…** and **Upload folder…** are in the **Upload** menu. A folder is sent as one ZIP file with one link. The ZIP can have up to 1 GiB, the folder up to 10000 files. Shotlet Cloud does not take ZIP files. Links to other places are left out, and the temporary ZIP is deleted after the upload.
- **Settings → Uploads → Explorer menu** adds **Upload with Shotlet** to the right-click menu of files and folders. Windows 11 shows it under **Show more options**. Several files are sent one after the other, with one link each; the clipboard keeps the last one and the upload history has them all. Shotlet starts in the tray if it is not running. Not available in the version from the Microsoft Store.
- **QR code** beside a finished upload and in the upload history shows its link as a code, for example to open it on a phone.

## Large files

Files can have up to 5 GiB, if your server takes them. The status shows how much is sent. There is no time limit: an upload only ends by itself after a minute in which nothing moves. Shotlet Cloud is tried again by itself if the connection breaks; other destinations are not, because the file could arrive twice.

## How the link is copied

**Settings → Uploads → Link format** copies only the link, or the link as Markdown, HTML or BBCode for forums. Pictures are shown directly, other files become a link with their name. Your **own format** can contain `{url}` and `{name}`, for example `{name}: {url}`. **Copy as** in the upload history copies one link in another format.

## Delete from the server

**Delete from the server…** in the upload history deletes the file at Shotlet Cloud or in your S3 storage after a question. The link stops working for everyone. This works for files uploaded from the next version on, while their destination is chosen. Other destinations do not offer it.

## Logins

Tokens and passwords are stored in the Windows Credential Manager, never in the destination file. They require HTTPS. **Forget** removes a destination and leaves its login; use **Remove login** for that.

## Before you upload

- A web server and Shotlet Cloud are told a random name. **Settings → Uploads → Name on the server** can send the name of the file or always the neutral name `screenshot.png` instead. The name of the file may contain a window title. Copied text always keeps a neutral name.
- **Remove metadata** sends saved images as PNG without embedded metadata. It is off by default.
- Canceling stops sending, but a server may already have received the picture.
- **Open the link** shows every finished upload in your browser. It is off by default.
- The upload history opens or copies a link again. It shows a picture if the library knows exactly one file with that name.
- **Remove** in the upload history keeps the file on the server.
