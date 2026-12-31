# Capture

| Start with | What happens |
| --- | --- |
| New screenshot, region | The screen freezes. Finished as soon as you release the mouse or click a window |
| Window, display, all displays | Captured at once |
| Last region again, exact region | The area is already chosen; `Enter` finishes. The last region is remembered after a restart and forgotten when the displays change |
| Several areas | Choose as many areas as you like, also across displays, then press `Enter`. They become one picture with the gaps left transparent. Windows only |
| With a countdown | Time to open a menu first |

**After capture** below the capture buttons decides what happens with a finished picture, for example copy and save. It also applies if you draw first and then choose the area with **Select area** (`C`). To decide each time, hold `Ctrl` while releasing the mouse or choose **Open the editor first** there. Then finish with **Copy**, **Save** or **Upload**. **Settings → Shortcuts** can set a different action for each shortcut.

**Settings → Screenshots → After a capture** adds more steps, in any combination:

| Setting | Effect |
| --- | --- |
| Ask what to do (Windows) | A menu at the mouse pointer: edit, pin, upload, copy text, the QR code content, the file or its path, show in folder, or open with one of your programs |
| In the clipboard | The picture, the text in it, the saved file or its path |
| Pin to the screen | Keeps the new screenshot above other windows |
| Show in folder | Opens the folder with the file selected |
| Own programs | Up to 8 programs. **Start every time** opens each new screenshot in one; otherwise it is only in the menu. `{file}` in the arguments stands for the screenshot |

On Windows you can also turn on a sound, a soft shadow around windows and windows without their title bar.

While choosing an area:

| Input | Effect |
| --- | --- |
| Click | Takes the outlined window or the control inside it. Point at the title bar for the whole window |
| Drag | Takes an area; `Shift` keeps it square |
| Hold `Space` while dragging | Moves the area |
| `Space` | Takes the whole display |
| Arrow keys, with `Shift` | Move the pointer or the drawn area by 1 or 10 pixels |
| Mouse wheel | Zooms the magnifier |
| `Enter`, double click in the area | Finishes |
| `Ctrl` while releasing | Keeps the area open for annotating |
| Right click | One step back, then cancels |
| `Esc` | Cancels |

A canceled capture leaves no file, no library entry and the clipboard unchanged.

On Windows the drag may continue on the next display. The picture then holds both parts, and any gap between the displays stays transparent. This works for the first area as long as nothing is drawn yet; with `Ctrl` the area ends at the edge of the display. In **Several areas…** `Backspace` or a right click takes back the last area.

**Settings → Screenshots → Background and effects** can frame every new screenshot. It is off by default.

Displays with different scaling have had little testing.
