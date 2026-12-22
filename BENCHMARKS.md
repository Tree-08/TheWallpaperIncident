# The Wallpaper Incident performance report

All measurements used a Windows 11 x64 laptop at 2560 × 1600 with an
Intel Core i7-14650HX and 24 logical processors. The tests below use
different input resolutions. Treat each run as a snapshot of this machine.

## Release check with Tides

On 23 December 2026 the 0.2.0 release build of `incident.exe` measured
436,224 bytes with the GNU toolchain. The local eight-second [Tides
sample](CONTRIBUTING.md#optional-sample) was a 1280 × 720 H.264 video
at 24 fps. The sample and the executable are excluded from Git.

| Phase | Private RAM | Private commit | Total CPU | Samples |
| --- | ---: | ---: | ---: | ---: |
| Playing | 67.38 MiB | 102.88 MiB | 0.181% | 15 |
| Short pause | 67.54 MiB | 103.02 MiB | 0.000% | 1 |
| Sleeping | 1.70 MiB | 2.34 MiB | 0.000% | 6 |
| Resumed | 70.03 MiB | 105.61 MiB | 0.330% | 5 |

In a separate trial, motion returned **353 ms** after a short pause
and **527 ms** after a full unload. The renderer exited 3.15 seconds
after the pause command. The retained frame matched all 77 sample points.
The timing starts at the resume command and excludes Windows app switching.

## Two 4K sources

The remaining measurements were taken on 22 December 2026 on Windows
build 26300, before the app name and icon changed. To investigate higher
memory use, these checks used two local 3840 × 2160 H.264 sources at 30 fps. The old
build played each original. The updated build used locally encoded
1920 × 1080 copies. **The comparison includes a reduction in resolution.**
Using the original 4K file can still consume substantially more memory.

| Clip duration | Previous build, 4K | Updated, 1080p | Updated, sleeping | Updated, 2 s after restart |
| --- | ---: | ---: | ---: | ---: |
| 5 s | 185.45 MiB | 89.56 MiB | 1.76 MiB | 90.39 MiB |
| 12.7 s | 207.34 MiB | 89.68 MiB | 1.73 MiB | 90.65 MiB |

Active values average ten private working set samples over the first five
seconds of playback. The other two columns are spot measurements. The two
cached copies used 3,943,266 and 9,732,066 bytes, respectively. Both retained
the original duration, frame count and frame rate.

## What returns when you show the desktop

During a long pause the controller retains the paused picture as a Windows
desktop layer. In both tests, all 77 pixels sampled from the static layer
matched the paused video window. No screenshots were written to disk.

| Clip | Time to unload, old → new | Short pause to motion, new | Full unload to motion, old → new |
| --- | ---: | ---: | ---: |
| 5 s | 10.97 → 3.00 s | 494 ms | 616 → 626 ms |
| 12.7 s | 10.85 → 2.96 s | 511 ms | 876 → 679 ms |

These are single trials. The probe sends the resume command to the
controller, waits for Playing, then checks for a change in video-window
pixels. The timing includes the probe's sampling overhead. It excludes the
time Windows takes to switch apps and notify the controller. The 5-second clip did
not show an improvement in motion latency after unloading. The retained
frame prevents a return to the static Windows background during the wait.

In a separate test, trying to seek a freshly opened 1080p decoder back to
the exact pause point left roughly 149 MiB resident after 32 seconds.
Low-memory copies therefore start a new loop after unloading. A short pause
keeps the same decoder and position. Original-resolution mode still seeks.

## Longer process-counter run

The packaged 0.2 build reached Playing in about 0.76 seconds with the
12.7-second video's low-memory copy. The check polls startup every 100 ms.

| Phase | Private RAM | Private commit | Sum of working sets | Total CPU | Samples |
| --- | ---: | ---: | ---: | ---: | ---: |
| Playing | 92.91 MiB | 142.31 MiB | 149.07 MiB | 0.371% | 15 |
| Short pause | 93.44 MiB | 143.11 MiB | 149.70 MiB | 0.000% | 1 |
| Sleeping | 1.71 MiB | 2.34 MiB | 13.34 MiB | 0.000% | 6 |
| Resumed | 92.98 MiB | 142.14 MiB | 149.17 MiB | 0.291% | 5 |

The controller and renderer are both counted. Private RAM is resident memory
unique to each process. Summing the full working sets can count shared pages
twice. [Windows process memory counters](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)
distinguish private working set from private commit. CPU is normalized by
logical processor count. Zero means no measurable CPU time during that
interval. These numbers exclude the one-time encoding work, GPU memory,
desktop compositor, system file cache and other apps.

## Reproduce

Build the [release executable](README.md#reproduce-the-incident) and exit
the running wallpaper first. The PowerShell test uses 64-bit
PowerShell. The optional frame probe needs 64-bit Python and the raised
Windows 11 desktop layout. Supply a moving video with visible frame changes.

~~~powershell
.\tools\Measure-Incident.ps1 -Video 'C:\Videos\wallpaper.mp4' -ActiveSeconds 15
python .\tools\measure_resume.py .\target\release\incident.exe 'C:\Videos\wallpaper.mp4'
~~~

Both tests use **--keep-playing** so a maximized terminal cannot suppress
the measurements. Each script closes its own test session. To test a
low-memory copy, create it through the tray menu first and pass the
original video path to both scripts.

Formatting, Clippy with warnings as errors and seven Rust unit tests passed.
The live desktop check confirmed that enabling coverage detection paused
playback and unloaded the renderer. Physical lock, monitor disconnection,
legacy WorkerW, full Explorer restart and a minute-long stall were not
reproduced in these tests.
