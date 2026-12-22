#![cfg_attr(not(test), windows_subsystem = "windows")]

mod controller;
mod desktop;
mod media;
mod optimize;
mod policy;
mod renderer;
mod tray;

use std::{env, path::PathBuf, process::ExitCode, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, Power::*, Threading::CreateMutexW},
        UI::WindowsAndMessaging::*,
    },
    core::{Error, Result, w},
};

use controller::{Controller, Event};
use policy::{Policy, Target};

fn local_video(path: PathBuf) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_)))
        || !path.is_file()
    {
        return Err(Error::new(
            E_INVALIDARG,
            format!("Choose a video on a local drive.\n\n{}", path.display()),
        ));
    }
    Ok(path)
}

fn run(mut path: PathBuf, mut policy: Policy, original: bool) -> Result<()> {
    let controller = Controller::new(false)?;
    let mut tray = tray::Tray::new(controller.window, controller.instance)?;
    let mut active: Option<renderer::Worker> = None;
    let mut still: Option<desktop::Surface> = None;
    let mut picker: Option<tray::Picker> = None;
    let mut encoding: Option<(PathBuf, std::process::Child)> = None;
    let mut smaller = if original {
        None
    } else {
        optimize::cached(&path)
    };
    let mut position = 0;
    let mut retries = 0;
    let mut event = Event::Tick;
    loop {
        let mut reload = false;
        match event {
            Event::Tick => {}
            Event::Lock(locked) => policy.locked = locked,
            Event::DisplayOff(off) => policy.display_off = off,
            Event::Reload => reload = true,
            Event::ShellRestart => {
                tray.restore();
                reload = true;
            }
            Event::Menu => {
                event =
                    Event::Command(tray.menu(&policy, smaller.is_some(), encoding.is_some())?);
                continue;
            }
            Event::Command(command) => match command {
                tray::EXIT => break,
                tray::OPEN if picker.is_none() => picker = Some(tray::Picker::open()?),
                tray::OPTIMIZE if encoding.is_none() => {
                    if smaller.is_some() {
                        smaller = None;
                        reload = true;
                    } else if let Some(copy) = optimize::cached(&path) {
                        smaller = Some(copy);
                        reload = true;
                    } else {
                        encoding = Some((path.clone(), optimize::start(&path)?));
                    }
                }
                tray::TOGGLE => policy.manual = !policy.manual,
                tray::PAUSE => policy.manual = true,
                tray::RESUME => policy.manual = false,
                tray::COVER => policy.keep_playing = !policy.keep_playing,
                tray::BATTERY => policy.pause_on_battery = !policy.pause_on_battery,
                _ => {}
            },
            Event::Media(media::STARTED, id, milliseconds) => {
                if active
                    .as_mut()
                    .is_some_and(|worker| worker.update(id, milliseconds))
                {
                    still = None;
                    position = milliseconds;
                    controller.publish_position(position);
                    retries = 0;
                }
            }
            Event::Media(..) => {}
        }

        if let Some((source, task)) = &mut encoding
            && let Some(status) = task.try_wait()?
        {
            if status.success() && *source == path {
                smaller = optimize::cached(&path);
                reload = smaller.is_some();
            }
            encoding = None;
        }
        if picker.as_ref().is_some_and(tray::Picker::finished)
            && let Some(new) = picker.take().unwrap().wait()?
        {
            match local_video(new) {
                Ok(new) => {
                    active = None;
                    still = None;
                    path = new;
                    smaller = optimize::cached(&path);
                    position = 0;
                    controller.publish_position(0);
                    policy.manual = false;
                }
                Err(error) => tray::error(&error.message()),
            }
        }
        let now = Instant::now();
        policy.covered = !policy.keep_playing && desktop::covered();
        if policy.pause_on_battery {
            let mut power = SYSTEM_POWER_STATUS::default();
            policy.on_battery =
                unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.ACLineStatus == 0;
        }
        let target = policy.target(now);
        if reload || still.as_ref().is_some_and(|snapshot| !snapshot.valid()) {
            still = None;
        }
        if reload || target == Target::Unloaded {
            if !reload
                && let Some(pid) = active.as_ref().and_then(renderer::Worker::paused_renderer)
            {
                still = desktop::Surface::freeze(controller.instance, pid);
            }
            active = None;
        } else if let Some(worker) = &mut active {
            if worker.needs_restart(&path)? {
                active = None;
                retries += 1;
                if retries >= 15 {
                    return Err(Error::new(
                        E_FAIL,
                        "Unable to attach to the Explorer desktop.",
                    ));
                }
            } else {
                worker.set_paused(target != Target::Playing);
            }
        }
        if target == Target::Playing && active.is_none() {
            // Seeking a newly created decoder can retain a second set of
            // buffers. Low-memory copies start a new loop after a full unload.
            let start_ms = if smaller.is_some() { 0 } else { position };
            active = Some(renderer::Worker::start(
                smaller.as_ref().unwrap_or(&path),
                start_ms,
            )?);
        }

        let status = match (&active, policy.reason()) {
            (_, Some(reason)) => reason,
            (None, None) => "Waiting for Explorer",
            (Some(p), None) if !p.ready => "Loading",
            _ => "Playing",
        };
        tray.update(status, active.is_none());
        event = controller.next()?;
    }
    Ok(())
}

fn launch() -> Result<()> {
    let mut file = None;
    let mut original = false;
    let mut policy = Policy::default();
    for arg in env::args_os().skip(1) {
        match arg.to_str() {
            Some("--pause" | "--resume" | "--exit") => {
                let command = match arg.to_str() {
                    Some("--pause") => tray::PAUSE,
                    Some("--resume") => tray::RESUME,
                    _ => tray::EXIT,
                };
                unsafe {
                    if let Ok(window) = FindWindowW(controller::CLASS, None) {
                        PostMessageW(Some(window), WM_COMMAND, WPARAM(command), LPARAM(0))?;
                    }
                }
                return Ok(());
            }
            Some("--keep-playing") => policy.keep_playing = true,
            Some("--original") => original = true,
            Some("--pause-on-battery") => policy.pause_on_battery = true,
            _ if file.is_none() => file = Some(PathBuf::from(arg)),
            _ => return Err(Error::new(E_INVALIDARG, "Choose one video at a time.")),
        }
    }
    unsafe {
        let mutex = CreateMutexW(None, false, w!("Local\\TheWallpaperIncident.Instance"))?;
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let _guard = windows::core::Owned::new(mutex);
        if exists {
            if let Ok(window) = FindWindowW(controller::CLASS, None) {
                PostMessageW(Some(window), WM_COMMAND, WPARAM(tray::OPEN), LPARAM(0))?;
            }
            return Ok(());
        }
        let Some(file) = (match file {
            Some(f) => Some(f),
            None => tray::Picker::open()?.wait()?,
        }) else {
            return Ok(());
        };
        let path = local_video(file)?;
        run(path, policy, original)
    }
}

fn dispatch() -> Result<ExitCode> {
    let mut args = env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--pick")) {
        tray::show_picker()?;
        return Ok(ExitCode::SUCCESS);
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--render")) {
        let mut number = || args.next()?.to_str()?.parse::<u32>().ok();
        if let (Some(parent), Some(position), Some(video)) = (number(), number(), args.next()) {
            return renderer::render(parent, position, &PathBuf::from(video))
                .or(Ok(ExitCode::FAILURE));
        }
        return Ok(ExitCode::FAILURE);
    }
    launch()?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--optimize")) {
        let Some(path) = args.next() else {
            return ExitCode::FAILURE;
        };
        return match local_video(path.into()).and_then(|p| optimize::create(&p)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tray::error(&error.to_string());
                ExitCode::FAILURE
            }
        };
    }
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() };
    let result = initialized.and_then(|_| {
        let result = dispatch();
        unsafe { CoUninitialize() };
        result
    });
    result.unwrap_or_else(|error| {
        tray::error(&error.to_string());
        ExitCode::FAILURE
    })
}
