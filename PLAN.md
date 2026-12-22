# The Wallpaper Incident implementation plan

## Goal

Play a local video behind the Windows desktop icons with low CPU, memory and
disk use. Give the user a quick way to pause, change or exit the wallpaper.
Build a portable first release for 64-bit Windows 11.

## Execution order

1. **Prepare the build.** Set up an isolated Rust toolchain, a small Cargo
   project and release settings for size. Use Windows APIs for desktop,
   playback and controls. Keep build caches out of the distributed folder.
2. **Define the playback rules.** Write testable logic for aspect-preserving
   center crop, manual pause, full-screen or maximized foreground apps,
   screen off, locked sessions and optional battery saving. Resume only
   when every active pause reason has cleared.
3. **Build video playback.** Use Windows Media Foundation to stream a local
   video, mute it, loop it and scale it to fill the primary display. Leave
   frame timing and decode buffers to the native pipeline. Avoid a web
   runtime, bundled codecs, a frame polling loop and an in-memory video copy.
4. **Attach to the desktop.** Place a non-interactive window under the
   desktop icons. Detect the raised Windows 11 desktop and the older WorkerW
   layout. Handle display changes and Explorer restarts. Fail safely on an
   unknown layout and leave the saved Windows wallpaper unchanged.
5. **Connect the controls and resource policy.** Provide a file picker,
   command-line file input and a notification-area menu. Prevent duplicate
   players. Pause promptly when hidden and free playback resources during
   longer pauses. Keep the control loop asleep between Windows messages
   and infrequent checks. Report missing or unsupported media clearly.
6. **Test and measure.** Run format, lint, unit tests and an optimized build.
   Use a short original H.264 video to check real playback, looping, pause,
   resource release, resume and exit. Measure the release executable size,
   working set, private memory and CPU in each state. Check the desktop
   attachment and error paths where the local environment permits.
7. **Package and document.** Provide a runnable folder, quick start,
   build commands, repeatable benchmark, measured results and any remaining
   limitations. Keep the example clip optional and separate from the engine.

## What will count as success

- Icons and the taskbar stay usable. Exiting reveals the previous wallpaper.
- The engine streams one file at a time. A longer recording doesn't require
  a proportionally larger buffer. No permanent background service is needed.
- Aim for a release executable under 2 MiB, near-zero CPU while suspended
  and a drop in private memory after a sustained pause. Check these against
  measurements. Active memory and CPU depend on resolution, codec and driver.
- No login changes, installer, elevated privileges or network access during
  playback. The first version targets one primary display and local video.

## Technical references

- [Media Foundation playback window](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-media-engine-playback-hwnd)
- [Video positioning and cropping](https://learn.microsoft.com/en-us/windows/win32/api/mfmediaengine/nf-mfmediaengine-imfmediaengineex-updatevideostream)
- [Explorer desktop layout changes](https://github.com/lively-community/lively/issues/2074) explain why desktop hosting relies on undocumented Explorer behavior and needs a live check after Windows updates.

## Execution record

All seven steps are implemented. The [quick start](README.md) covers usage
and builds. The [benchmark report](BENCHMARKS.md) records release measurements
and distinguishes live checks from simulated events.

One design changed after measurement. Closing Media Foundation in the same
process left graphics and codec allocations resident across pauses. The player
now runs the decoder in a disposable instance of the same executable. The
controller remembers the playback position and ends that instance after
a sustained pause. The file picker also exits after the user selects a file.
The benchmark counts the controller and renderer together.

## Follow-up on 4K memory use and desktop return

The first measurements used a 720p sample. The follow-up uses two 4K
wallpapers at 30 fps and includes the cost of waking the renderer.

1. Listen for changes to the active window, minimization and window movement
   through [Windows accessibility events](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook).
   Look for a covering window even when a smaller app has focus.
2. Release the renderer on the first check after two seconds paused. Copy
   the last video frame to a static wallpaper layer so returning to the
   desktop need not expose the previous Windows wallpaper.
3. Offer an optional, reusable 1080p copy via the native
   [Windows transcoder](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/transcode-media-files).
   Keep the original and support switching back.
4. Compare motion and private RAM before and after a long pause. Restart
   low-memory loops on reload because seeking retained extra decoder memory
   on the test laptop. Recover from a stalled renderer even when it continues
   sending clock messages.

## Other platforms

The Windows player is the only working implementation. The six tests in
[`src/policy.rs`](src/policy.rs) cover pause reasons, the renderer release
deadline and centered cropping. That module uses only the Rust standard
library, so [CI](.github/workflows/policy.yml) can run it independently on
macOS and Linux. Those tests simulate events. They cannot verify that a
desktop actually sends the events or displays a video.

### Proposed macOS port

First prototype a muted video layer behind the desktop icons. Check Finder
interaction, switching Spaces, full-screen apps and wake from sleep. Then
connect a menu bar control, session lock and power notifications to the
existing playback rules. Measure the cost of retaining a frame and reopening
the decoder on the same clip.

### Proposed Linux port

Start with one desktop and display protocol, for example KDE Plasma on
Wayland. Test whether a wallpaper plugin can host the video while leaving
desktop input intact. Check session lock, display power and window coverage
separately. Treat GNOME, other Wayland desktops and X11 as separate targets
until each has been tested.

### What counts as support

Keep native dependencies specific to their target. Before advertising a
port, build its player, run a local loop on a real desktop, confirm the
icons work, and test pause, resource release, resume and clean exit.
Report memory and time to visible motion using the same input and settings
as the Windows test.
