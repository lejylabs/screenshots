# Performance

Measured on 2026-12-26 and 2026-12-27 on one development PC: AMD Ryzen, Radeon RX 9070 XT, one 2560×1440 display at 360 Hz, Windows 11. These are results of this PC, not a promise for other hardware. The budgets come from the [performance contract](https://github.com/lejylabs/shotlet/blob/main/PLAN.md#performance-contract--all-versions-and-features).

| Scenario | Budget | Measured |
| --- | --- | --- |
| Processor in the tray, window never opened, 120 s | ≤ 0.1 % of one core over 5 min | 0 %; the full 5 minutes were not measured |
| Memory in the tray, window never opened | ≤ 50 MiB | 5.8 MiB |
| Memory after closing the window | idle + 16 MiB after 30 s | 7.9 MiB after 7 s |
| Copy at 2560×1440, p95 of 12 | ≤ 300 ms | 89 ms |
| Copy at 3840×2160, p95 of 12 | ≤ 500 ms | 142 ms |
| Shortcut to captured pixels at 2560×1440, median of 100 | part of 150 ms | 32 ms, assuming 25 ms of graphics startup |
| Extra memory while recording video, 1440p / 4K | none | 253 / 503 MiB |
| Processor while recording video, 1440p | none | 70 % of one core |

Idle was measured with the release build, everything else with the optimized `release-fast` profile and synthetic pictures. Copying covers only the clipboard output, not cropping.

### Video encoder, 2026-12-28

Ten seconds at 2560×1440 with a moving band, drawn pictures, no display capture. One run for the processor, several short runs for the graphics card, which vary:

| | Processor | Graphics card, 30 per second | Graphics card, 60 per second |
| --- | --- | --- | --- |
| Processor load, of one core | 39 % | 4 to 7 % | 2 to 6 % |
| Highest extra memory | 249 MiB | 136 MiB | 145 MiB |
| Extra memory after the video | 4 MiB | 104 MiB | 109 MiB |

The memory that stays belongs to the graphics driver. Videos are therefore recorded in a process of their own, which ends with the recording. The table above still shows the recorder before this change.

### Region selection, 2026-12-29

`release-fast` build, one 2560×1440 display, medians. The capture runs in a helper process and discards the picture; the overlay test captures inside its own process, so the shipped app needs longer than its number.

| | Before | After |
| --- | --- | --- |
| Capture with a new helper process, 100 runs | 47.2 ms | 42.8 ms |
| Capture with a helper started 25 ms earlier, 100 runs | 33.2 ms | 28.8 ms |
| Shortcut to overlay, capture inside the test, 100 runs | 49.2 ms | 50.4 ms |

The last row did not change because the graphics startup takes longer than the capture there. Over 501 captures that were canceled, the lowest private memory of each tenth of the run stayed between 116 and 122 MiB after the start, and handles and threads did not grow. This is the test program with graphics starting and stopping without a pause, not the memory in the tray.

## Known costs

- Scrolling capture needs a little more memory than its result while the parts are put together. This was not measured again after the change.
- A GIF picture that changes completely takes about 90 ms at 1440p, so a recording can reach at most about 11 of the 12 pictures per second. This was calculated from single synthetic pictures, not from a recording.

## Not measured

- Shortcut to visible overlay in the shipped app
- GPU memory and wakeups, several displays, other scaling, real uploads
- Growth over hundreds of repeated captures in the shipped app
- Linux and macOS

The full report, in German, is in the [archive](https://github.com/lejylabs/shotlet/blob/main/docs/archive/performance-audit.md), together with older measurements.
