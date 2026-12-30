# Command line

The same program works without a window. `shotlet --help` lists every command. The installed copy is `shotlet.exe` in `%LOCALAPPDATA%\Programs\Shotlet`, unless you chose another folder. The setup adds this folder to `PATH`; open a new terminal afterwards. Use the full path for the standalone file, for a copy installed with version 0.1.6 or older, or if you switched that option off.

```sh
shotlet list displays
shotlet capture display DISPLAY_ID shot.png
shotlet capture region DISPLAY_ID 20 30 640 480 area.png
shotlet capture desktop everything.png
shotlet image convert shot.png shot.webp --width 1280
shotlet qr scan shot.png
shotlet upload profile.json shot.png
```

Existing files are never replaced, and nothing is uploaded unless the command says so. `shotlet ocr` needs an installed `tesseract`, unlike the tool in the app.

## Recipes

A recipe applies the same steps to any picture:

```json
{
  "version": 1,
  "steps": [
    { "op": "crop", "x": 20, "y": 10, "width": 640, "height": 480 },
    { "op": "redact", "x": 10, "y": 10, "width": 120, "height": 30 },
    { "op": "canvas", "padding": 8, "background": "FFFFFF" }
  ]
}
```

```sh
shotlet workflow recipe.json input.png output.webp
shotlet capture-task display DISPLAY_ID output.webp --recipe recipe.json --delay-ms 1500
```

Tasks, schedules, recording and library commands are described in the [technical reference](https://github.com/lejylabs/shotlet/blob/main/docs/README.md#command-line).
