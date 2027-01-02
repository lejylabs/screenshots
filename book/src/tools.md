# Scrolling, recording and screen tools

All of these are under **Tools** in the left column. Most are in the tray menu too, and you can give them [a shortcut](shortcuts.md).

## Scrolling capture

Choose the part that scrolls. The app scrolls it and joins the pictures until nothing moves any more. Moving the mouse stops early and keeps the picture; `Esc` discards it.

- Choose the area without fixed columns beside the moving content, otherwise the pictures cannot be joined.
- A capture ends after 400 steps or 120 seconds.
- If the window ignores the mouse wheel, the app tries its scrollbar, then the arrow and page keys. In a list or text this can move the selection.
- Programs that run as administrator do not react to the scrolling.

## Series of screenshots

Choose an area to take a screenshot of it again and again. The time between two pictures and their number are under **Settings → Screenshots → Series of screenshots**. A small bar shows the progress; **Stop** or the same shortcut ends it early. All pictures are saved to the screenshot folder and never uploaded by themselves. Windows only.

## Record video or GIF

Choose an area; recording starts at once or after the delay you set. A red line marks it and a small bar shows the time with **Pause**, **Stop** and **Discard**. Neither is visible in the recording. The same shortcut also stops.

| | Video | GIF |
| --- | --- | --- |
| Format | MP4 (H.264 or H.265), sound if you switch it on | GIF, no sound, repeats forever |
| Pictures per second | 30, or 60 with **Smooth recording** | 30, or 50 with **Smooth recording** |
| Longest recording | 60 minutes | 60 seconds |

**Settings → Videos and GIFs** has switches for the sound of the computer, your microphone, your camera in a corner of your choice, which microphone and camera to use, the mouse pointer and **Highlight the mouse**, which marks the pointer and every click with a circle, one for **Smooth recording** with 60 instead of 30 pictures per second (50 in a GIF), and choices for a delay and a fixed length. Sound and camera are off by default.

**Video quality** chooses between a small file, normal and high. **Video format** offers H.265 if your graphics card can write it and Windows can play it; its files are smaller, but some programs and websites cannot play them. If H.265 does not work for an area, the video becomes H.264 and the message about it says so. **Camera shape** is a rectangle, rounded or a circle.

**Record sound only** in the menu saves the sound of the computer, your microphone or both as an M4A file, without a picture. Choose which ones with the same switches; if both are off, Shotlet asks you to choose. The same command ends it.

Trimming always writes H.264, with the quality you chose.

To shorten a finished recording or change its format, use **Trim or convert…** in the [library](library.md).

Recordings go to the screenshot folder and appear in the library. Windows N editions need the Media Feature Pack for video.

## Read from the screen

| Tool | Result |
| --- | --- |
| Copy text from screen | Recognizes text in an area with the recognition built into Windows. With **Correct the text**, it also opens in a small window where you can change it |
| Read QR code from screen | Reads the code in an area |
| Create QR code… | Turns text or a link into a QR code to copy or save |
| Pick a color | Copies the color under the pointer as HEX, RGB, HSL, HSV, CMYK or a number; `F` changes the format |
| Measure in pixels | Shows size, diagonal and angle of an area, with a ruler along its edges |
| Pin a region to the screen | Keeps a picture on top of other windows, up to 12 at a time |

The measured area stays open: drag its edges to the exact pixel, then copy the size with `Enter` or a double-click. A drag beside it starts again.

A pinned image grows and shrinks with the mouse wheel. `Ctrl` with the wheel makes it transparent, and **Border** draws a line around it. The next pinned image starts with the same look.

The language for text, **Correct the text** and the color format are under **Settings → Screenshots**.
