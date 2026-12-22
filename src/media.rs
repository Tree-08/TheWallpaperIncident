//! Media Foundation owns the decoder, clock and presentation buffers.
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, LPARAM, RECT, WPARAM},
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::UrlCreateFromPathW,
            WindowsAndMessaging::{PostMessageW, WM_APP},
        },
    },
    core::{BSTR, Error, Interface, PCWSTR, PWSTR, Result, implement},
};

use crate::policy::crop;

pub const READY: u32 = WM_APP + 1;
pub const FAILED: u32 = WM_APP + 2;
pub const STARTED: u32 = WM_APP + 3;

// The engine calls us on a worker thread. Forward only integer values. Each
// new pipeline gets a generation so queued events from old files are ignored.
#[implement(IMFMediaEngineNotify)]
struct Notify {
    receiver: isize,
    generation: usize,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, detail: u32) -> Result<()> {
        let message = match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => READY,
            MF_MEDIA_ENGINE_EVENT_PLAYING => STARTED,
            MF_MEDIA_ENGINE_EVENT_ERROR | MF_MEDIA_ENGINE_EVENT_RESOURCELOST => FAILED,
            _ => return Ok(()),
        };
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.receiver as _)),
                message,
                WPARAM(self.generation),
                LPARAM(detail as isize),
            );
        }
        Ok(())
    }
}

fn file_url(path: &Path) -> Result<BSTR> {
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut url = vec![0; path.len() * 3 + 16];
    let mut len = url.len() as u32;
    unsafe {
        UrlCreateFromPathW(PCWSTR(path.as_ptr()), PWSTR(url.as_mut_ptr()), &mut len, 0)?;
    }
    Ok(BSTR::from_wide(&url[..len as usize]))
}

struct MediaSession;

impl Drop for MediaSession {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

pub struct Player {
    engine: IMFMediaEngineEx,
    paused: bool,
    // Drop last, after all Media Foundation objects have been released.
    _session: MediaSession,
}

impl Player {
    pub fn open(window: HWND, receiver: HWND, generation: usize, path: &Path) -> Result<Self> {
        let url = file_url(path)?;
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let session = MediaSession;
            let callback: IMFMediaEngineNotify = Notify {
                receiver: receiver.0 as isize,
                generation,
            }
            .into();
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 2)?;
            let attrs = attrs.ok_or_else(|| Error::from_hresult(E_FAIL))?;
            attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &callback)?;
            attrs.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, window.0 as u64)?;
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let flags = MF_MEDIA_ENGINE_FORCEMUTE.0 | MF_MEDIA_ENGINE_REAL_TIME_MODE.0;
            let engine = factory.CreateInstance(flags as u32, &attrs)?;
            let player = Self {
                engine: engine.cast()?,
                paused: false,
                _session: session,
            };
            // We never display a playhead. Suppress periodic time-update callbacks.
            let _ = player.engine.EnableTimeUpdateTimer(false);
            player.engine.SetLoop(true)?;
            player.engine.SetSource(&url)?;
            player.engine.Play()?;
            Ok(player)
        }
    }

    pub fn layout(&self, width: i32, height: i32) -> Result<()> {
        unsafe {
            if !self.engine.HasVideo().as_bool() {
                return Err(Error::new(E_FAIL, "The file has no playable video stream."));
            }
            let (mut x, mut y) = (0, 0);
            self.engine
                .GetVideoAspectRatio(Some(&mut x), Some(&mut y))?;
            if x == 0 || y == 0 {
                self.engine.GetNativeVideoSize(Some(&mut x), Some(&mut y))?;
            }
            let [left, top, right, bottom] = crop((x, y), (width, height))
                .ok_or_else(|| Error::new(E_FAIL, "No video dimensions available."))?;
            let src = MFVideoNormalizedRect {
                left,
                top,
                right,
                bottom,
            };
            let dest = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            self.engine.UpdateVideoStream(Some(&src), Some(&dest), None)
        }
    }

    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            unsafe {
                let _ = self.engine.SetCurrentTime(seconds);
            }
        }
    }

    pub fn position(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<()> {
        if self.paused != paused {
            unsafe {
                if paused {
                    self.engine.Pause()?;
                } else {
                    self.engine.Play()?;
                }
            }
            self.paused = paused;
        }
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}
