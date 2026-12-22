# The Wallpaper Incident

*Memory safe. Incident prone.*

It started with a static image. Things escalated.

The Wallpaper Incident is a wallpaper engine built in Rust for bringing desktops to life. The incident remains under investigation.

![Case 001. Motion detected on the primary display.](docs/incident.svg)

[![Windows build](https://github.com/Tree-08/TheWallpaperIncident/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/Tree-08/TheWallpaperIncident/actions/workflows/windows.yml)
[![Rust 2024 edition](https://img.shields.io/badge/Rust-2024-ff453a?style=flat-square&logo=rust&logoColor=ffffff&labelColor=151518)](Cargo.toml)
![Windows 11 x64](https://img.shields.io/badge/Windows_11-x64-f1efe9?style=flat-square&labelColor=151518)
[![License status](https://img.shields.io/badge/License-none-55555b?style=flat-square&labelColor=151518)](#legal-evidence)

## The Incident

Drop a local video onto `incident.exe`. It loops silently behind your desktop icons on the primary display. Cover the desktop with a maximized window and the player pauses. Leave it covered for a few seconds and the decoder exits.

The desktop icons still work. The taskbar has declined to comment.

### Platform support

**Live wallpapers currently run on Windows 11 x64 only.** Desktop placement, video playback, the tray menu and power events all use Windows APIs.

On **macOS and Linux**, the [policy tests](.github/workflows/policy.yml) exercise pause, resume, resource release and cropping rules in isolation. Neither platform has a working wallpaper player yet. The [porting plan](PLAN.md#other-platforms) outlines what each would need.

## Damage Assessment

| Capability | What happens |
| --- | --- |
| Desktop playback | The video fills the screen with a centered crop that preserves its aspect ratio. |
| Automatic pause | A covered desktop, a locked session or a powered-off display pauses playback. Battery saving is optional. |
| Resource release | After roughly 2 to 3 seconds of continuous pause, the controller closes the renderer and keeps the last frame visible when possible. |
| Smaller playback copies | Windows can encode a silent H.264 copy of a large video at up to 1080p. The original stays intact. |
| Portable controls | One executable provides the file picker, tray menu and command-line controls. Exiting reveals your usual Windows background. |

**Measured on one Windows 11 laptop** using a 1080p copy of a 4K clip, the player averaged **92.91 MiB** of private working set during playback and **1.71 MiB** while sleeping. A separate test with that copy measured **679 ms** from resume to visible motion after the renderer had exited.

Resolution, codecs, drivers and the way Windows reports memory all matter. See the [measurements, limitations and test scripts](BENCHMARKS.md).

## Reproduce the Incident

Use **Windows 11 x64** with Media Foundation and a decoder for your video. A local H.264 MP4 at 720p or 1080p and 24 or 30 fps is a good first test.

Install [Git](https://git-scm.com/downloads/win) and [stable Rust](https://rustup.rs/). For the MSVC toolchain, install Visual Studio Build Tools with **Desktop development with C++** and the Windows SDK. The GNU toolchain needs MinGW-w64 with GCC, `dlltool` and `windres`.

Build from PowerShell in a folder where you keep projects.

~~~powershell
git clone https://github.com/Tree-08/TheWallpaperIncident.git
Set-Location TheWallpaperIncident
cargo build --release --locked
.\target\release\incident.exe
~~~

Pick a video, then press **Win+D** to show the desktop. A maximized terminal can keep playback paused. You can copy `target\release\incident.exe` to a folder of your choice and run it there. No installer or background service is required.

## Operating Instructions

Open the warning icon in the notification area to see the current status, choose a video, pause, resume or exit. Launching the app again opens the existing session's file picker. Tray settings last until you exit.

| Option | Default | Effect |
| --- | --- | --- |
| **Pause when covered** | On | Pauses when one visible window spans the primary work area. |
| **Pause on battery** | Off | Pauses while the laptop runs on battery power. |
| **Use low-memory copy (up to 1080p)** | On if cached | Creates or reuses a smaller copy. Turn it off to play the original. |

**Resume** clears a manual pause. Playback waits until all other pause conditions clear as well.

### Command line

Run the first command to start a session. The other three control a running instance.

~~~powershell
.\target\release\incident.exe "C:\Videos\Night Drive.mp4"
.\target\release\incident.exe --pause
.\target\release\incident.exe --resume
.\target\release\incident.exe --exit
~~~

| Startup argument | Effect |
| --- | --- |
| `--keep-playing` | Disables the covered-desktop check for this session. Lock, display-off and manual pauses still apply. |
| `--pause-on-battery` | Enables battery saving at launch. |
| `--original` | Bypasses any cached copy of the initial video. |
| `--optimize "C:\Videos\Night Drive.mp4"` | Creates a playback copy for an oversized video and exits. |

### Trading disk space for memory

For a 4K source, enable **Use low-memory copy (up to 1080p)** once. Encoding temporarily uses extra resources. Playback switches to the copy when it is ready. Keep the original accessible so the player can find the matching copy on later launches.

The cache lives in `%LOCALAPPDATA%\TheWallpaperIncident\Cache`. Exit the app before deleting unwanted copies. A change to the source path, size or modification time can require a new copy.

## Under Investigation

**Why are there two processes in Task Manager?** The same executable runs a small controller and a separate renderer. Closing the renderer releases decoder allocations while the controller stays available to receive wake events. The file picker and encoder run in temporary processes only when requested.

| Component | Responsibility |
| --- | --- |
| [Controller](src/controller.rs) and [tray](src/tray.rs) | Receive Windows events, route commands and report status. |
| [Playback policy](src/policy.rs) | Combine pause reasons and decide when to release the renderer. |
| [Desktop surface](src/desktop.rs) | Attach below the icons, detect coverage and retain a frame in memory when possible. |
| [Renderer](src/renderer.rs) and [media](src/media.rs) | Run the Windows Media Foundation playback pipeline and report progress to the controller. |
| [Optimizer](src/optimize.rs) | Ask Windows to transcode a smaller copy and check its dimensions before caching it. |

A short pause keeps the playback position. After a full unload, the player tries to seek back in an original file. Cached copies start a fresh loop to avoid retaining extra decoder buffers. A still frame can cover the restart while motion catches up.

**Known limits** include the primary display only, imperfect detection of tiled or transparent windows, and reliance on Explorer's undocumented desktop layout. The player supports the raised Windows 11 desktop and includes a classic `WorkerW` fallback. See the [implementation plan](PLAN.md) for design decisions and test scope.

## Future Incidents

These ideas are under consideration. They are not available in the current build.

- Independent playback on multiple displays.
- Playlists and timed rotation.
- Saved tray preferences across launches.

## Incident Reports

[File an incident report](https://github.com/Tree-08/TheWallpaperIncident/issues/new?template=incident.yml) with your Windows build, video resolution and codec, tray status and steps to reproduce. For a slow return to the desktop, mention whether you saw a still frame or the Windows background, and how long movement took to resume. Redact personal paths and unrelated windows.

## Accomplices

See [CONTRIBUTING.md](CONTRIBUTING.md) for local checks, playback tests and how to compare resource use.

## Legal Evidence

Created by [**Tree-08**](https://github.com/Tree-08). No license has been added to this repository.
