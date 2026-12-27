# Command line

The same program works without a window. `screenshots --help` lists every command. The installed copy is `screenshots.exe` in `%LOCALAPPDATA%\Programs\Screenshots`, unless you chose another folder; use its full path if Windows does not find it.

```sh
screenshots list displays
screenshots capture display DISPLAY_ID shot.png
screenshots capture region DISPLAY_ID 20 30 640 480 area.png
screenshots capture desktop everything.png
screenshots image convert shot.png shot.webp --width 1280
screenshots qr scan shot.png
screenshots upload profile.json shot.png
```

Existing files are never replaced, and nothing is uploaded unless the command says so. `screenshots ocr` needs an installed `tesseract`, unlike the tool in the app.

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
screenshots workflow recipe.json input.png output.webp
screenshots capture-task display DISPLAY_ID output.webp --recipe recipe.json --delay-ms 1500
```

Tasks, schedules, recording and library commands are described in the [technical reference](https://github.com/lejylabs/screenshots/blob/main/docs/README.md#command-line).
