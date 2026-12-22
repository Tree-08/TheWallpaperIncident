# Contributing to The Wallpaper Incident

Start with an [incident report](https://github.com/Tree-08/TheWallpaperIncident/issues/new?template=incident.yml) for a reproducible bug. For a new feature, open an issue describing the problem, the expected behavior and any effect on idle memory or power use.

## Build and check

Follow the [Windows build instructions](README.md#reproduce-the-incident). From the repository root, run the same checks as the [Windows workflow](.github/workflows/windows.yml).

~~~powershell
cargo fmt --check
cargo clippy --release --all-targets --locked -- -D warnings
cargo test --release --locked
cargo build --release --locked
~~~

Keep `Cargo.lock` in sync with intentional dependency changes. Local videos, executable files and measurements belong outside the commit.

### Test the shared rules on macOS or Linux

With stable Rust installed, run the six [policy tests](src/policy.rs) directly from the repository root. These tests cover the logic used by the Windows player. They do not build or launch a desktop wallpaper on these systems.

~~~sh
mkdir -p target
rustc --edition=2024 --test src/policy.rs -o target/incident-policy-tests
./target/incident-policy-tests
~~~

For work on a native port, see the [platform plan](PLAN.md#other-platforms).

## Test a change

Add unit tests for changes to pause rules, cropping or output dimensions. For desktop and playback changes, include a manual check on Windows.

1. Launch `target\release\incident.exe` with a moving local video. Show the desktop and check that the loop is silent and the icons respond.
2. Maximize a window. Confirm the tray reports **Desktop covered** and the renderer exits after a few seconds. Restore the window and check that motion returns.
3. Pause manually, cover and uncover the desktop, then confirm the player stays paused until you select **Resume**.
4. Exit through the tray and check that your usual wallpaper returns and the test processes close.

The [benchmark guide](BENCHMARKS.md#reproduce) covers private memory, CPU and resume timing. For a performance change, use the same clip, resolution, cache mode and machine before and after. Report both active and sleeping memory alongside the time to visible motion.

### Optional sample

If you need a repeatable input, [the sample generator](tools/make_sample.py) writes an eight-second 720p loop to `portable\Tides.mp4`. It replaces an existing file at that path. Run these commands in a Python environment with an H.264 encoder available through PyAV.

~~~powershell
python -m pip install numpy av
python .\tools\make_sample.py
.\target\release\incident.exe .\portable\Tides.mp4
~~~

Python and these packages are only needed to generate the sample. The player uses Windows media components.

## Open a pull request

Keep the change focused. Explain what changed, link the issue and list what you tested, including anything you could not verify. Remove local paths, usernames, private media and unrelated windows from logs and screenshots.
