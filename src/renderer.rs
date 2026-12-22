//! Run the decoder in a disposable instance of this executable. Its graphics
//! resources and runtime caches are reclaimed even if a codec retains them.
use std::{
    env,
    os::windows::io::AsRawHandle,
    path::Path,
    process::{self, Child, Command, ExitCode},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::WaitForSingleObject,
        UI::WindowsAndMessaging::{PostMessageW, WM_COMMAND},
    },
    core::{Error, Result},
};

use crate::{
    controller::{self, Controller, Event},
    desktop::Surface,
    media, tray,
};

const DESKTOP_GONE: i32 = 2;

pub struct Worker {
    child: Child,
    last_update: Instant,
    last_motion: Instant,
    position_ms: Option<u32>,
    paused: bool,
    pub ready: bool,
}

impl Worker {
    pub fn start(file: &Path, milliseconds: u32) -> Result<Self> {
        let child = Command::new(env::current_exe()?)
            .arg("--render")
            .arg(process::id().to_string())
            .arg(milliseconds.to_string())
            .arg(file)
            .spawn()?;
        Ok(Self {
            child,
            last_update: Instant::now(),
            last_motion: Instant::now(),
            position_ms: None,
            paused: false,
            ready: false,
        })
    }

    pub fn update(&mut self, sender: usize, position_ms: u32) -> bool {
        if sender != self.child.id() as usize {
            return false;
        }
        self.ready = true;
        self.last_update = Instant::now();
        if self.position_ms != Some(position_ms) {
            self.last_motion = self.last_update;
            self.position_ms = Some(position_ms);
        }
        true
    }

    pub fn paused_renderer(&self) -> Option<u32> {
        (self.ready && self.paused && self.last_update.elapsed() < Duration::from_secs(2))
            .then(|| self.child.id())
    }

    fn send(&self, command: usize) -> bool {
        let Some(window) = controller::find(controller::RENDERER, self.child.id()) else {
            return false;
        };
        unsafe { PostMessageW(Some(window), WM_COMMAND, WPARAM(command), LPARAM(0)).is_ok() }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused && self.send(if paused { tray::PAUSE } else { tray::RESUME }) {
            self.paused = paused;
            self.last_motion = Instant::now();
        }
    }

    pub fn needs_restart(&mut self, path: &Path) -> Result<bool> {
        match self.child.try_wait()? {
            Some(exit)
                if exit.code() == Some(DESKTOP_GONE) || exit.code().is_some_and(|n| n < 0) =>
            {
                Ok(true)
            }
            Some(_) => Err(Error::new(
                E_FAIL,
                format!(
                    "Windows could not play this video. Try an H.264 MP4.\n\n{}",
                    path.display()
                ),
            )),
            None => Ok(self.last_update.elapsed() > Duration::from_secs(6)
                || (self.ready
                    && !self.paused
                    && self.last_motion.elapsed() > Duration::from_secs(5))),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.child.try_wait().is_ok_and(|result| result.is_none()) {
            let handle = HANDLE(self.child.as_raw_handle());
            if !self.send(tray::EXIT)
                || unsafe { WaitForSingleObject(handle, 1500) } != WAIT_OBJECT_0
            {
                // Limit the wait for a stalled third-party decoder to our own child.
                let _ = self.child.kill();
            }
            let _ = self.child.wait();
        }
    }
}

pub fn render(parent_id: u32, position_ms: u32, path: &Path) -> Result<ExitCode> {
    let Some(parent) = controller::find(controller::CLASS, parent_id) else {
        return Ok(ExitCode::FAILURE);
    };
    let receiver = Controller::new(true)?;
    let Ok(surface) = Surface::attach(receiver.instance) else {
        return Ok(ExitCode::from(DESKTOP_GONE as u8));
    };
    let id = process::id() as usize;
    // Keep the window alive until the player has shut down.
    let mut player = media::Player::open(surface.hwnd, receiver.window, id, path)?;
    let mut ready = false;
    loop {
        let event = receiver.next()?;
        if controller::find(controller::CLASS, parent_id) != Some(parent) {
            break;
        }
        if !surface.valid() {
            return Ok(ExitCode::from(DESKTOP_GONE as u8));
        }
        match event {
            Event::Command(tray::EXIT) => break,
            Event::Command(tray::PAUSE) => player.set_paused(true)?,
            Event::Command(tray::RESUME) => player.set_paused(false)?,
            Event::Media(media::READY, ..) => {
                player.layout(surface.width, surface.height)?;
                player.seek(position_ms as f64 / 1000.0);
            }
            Event::Media(media::STARTED, ..) if !ready => {
                player.layout(surface.width, surface.height)?;
                surface.order(true)?;
                ready = true;
            }
            Event::Media(media::FAILED, ..) => return Ok(ExitCode::FAILURE),
            Event::Tick => {}
            _ => continue,
        }
        if ready {
            let ms = (player.position() * 1000.0) as u32;
            unsafe {
                PostMessageW(
                    Some(parent),
                    media::STARTED,
                    WPARAM(id),
                    LPARAM(ms as isize),
                )?;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
