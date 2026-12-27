# Performance

Measured on 2026-12-26 and 2026-12-27 on one development PC: AMD Ryzen, Radeon RX 9070 XT, one 2560×1440 display at 360 Hz, Windows 11. These are results of this PC, not a promise for other hardware. The budgets come from the [performance contract](https://github.com/lejylabs/screenshots/blob/main/PLAN.md#performance-contract--all-versions-and-features).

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

## Known costs

- Scrolling capture briefly needs about twice the memory of its result.
- A GIF whose whole picture changes reaches about 3 instead of 12 pictures per second at 1440p.

## Not measured

- Shortcut to visible overlay in the shipped app
- GPU memory and wakeups, several displays, other scaling, real uploads
- Growth over hundreds of repeated captures
- Linux and macOS

The full report, in German, is in the [archive](https://github.com/lejylabs/screenshots/blob/main/docs/archive/performance-audit.md), together with older measurements.
