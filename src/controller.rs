//! The window procedure only records events. Handle them on the UI thread
//! outside DispatchMessage, including events sent during a modal menu.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW, Power::*, RemoteDesktop::*,
            SystemServices::GUID_CONSOLE_DISPLAY_STATE,
        },
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{Error, PCWSTR, Result, w},
};

use crate::{desktop, media, tray};

pub const CLASS: PCWSTR = w!("TheWallpaperIncident.Controller");
pub const RENDERER: PCWSTR = w!("TheWallpaperIncident.Renderer");

pub fn find(class: PCWSTR, pid: u32) -> Option<HWND> {
    unsafe {
        let hwnd = FindWindowW(class, None).ok()?;
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        (owner == pid).then_some(hwnd)
    }
}

pub enum Event {
    Tick,
    Reload,
    ShellRestart,
    Lock(bool),
    DisplayOff(bool),
    Media(u32, usize, u32),
    Menu,
    Command(usize),
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static LISTENER: Cell<Option<HWND>> = const { Cell::new(None) };
}

const CHECK_DESKTOP: u32 = WM_APP + 10;
const SETTLE_TIMER: usize = 2;

// Out-of-context notifications arrive on the registering thread. Wake
// GetMessage immediately, then recheck when the minimize animation settles.
unsafe extern "system" fn desktop_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if let Some(hwnd) = LISTENER.get() {
        unsafe {
            let _ = PostMessageW(Some(hwnd), CHECK_DESKTOP, WPARAM(0), LPARAM(0));
            SetTimer(Some(hwnd), SETTLE_TIMER, 90, None);
        }
    }
}

unsafe extern "system" fn surface_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let event = match msg {
        WM_TIMER if w.0 == SETTLE_TIMER => {
            unsafe {
                let _ = KillTimer(Some(hwnd), SETTLE_TIMER);
            }
            Event::Tick
        }
        WM_TIMER | CHECK_DESKTOP => Event::Tick,
        WM_COMMAND => Event::Command(w.0),
        WM_CLOSE => Event::Command(tray::EXIT),
        WM_DISPLAYCHANGE => Event::Reload,
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => Event::Lock(true),
            WTS_SESSION_UNLOCK => Event::Lock(false),
            _ => Event::Tick,
        },
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE && l.0 != 0 => {
            // Windows owns the payload only for the duration of this message.
            let info = unsafe { &*(l.0 as *const POWERBROADCAST_SETTING) };
            if info.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && info.DataLength >= 4 {
                Event::DisplayOff(info.Data[0] == 0)
            } else {
                Event::Tick
            }
        }
        WM_POWERBROADCAST => Event::Tick,
        media::READY | media::FAILED | media::STARTED => Event::Media(msg, w.0, l.0 as u32),
        tray::TRAY if matches!(l.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) => Event::Menu,
        id if id != 0 && id == TASKBAR_CREATED.get() => Event::ShellRestart,
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    };
    EVENTS.with_borrow_mut(|q| q.push_back(event));
    if matches!(
        msg,
        WM_WTSSESSION_CHANGE | WM_POWERBROADCAST | WM_DISPLAYCHANGE
    ) {
        // Synchronously sent messages can run while GetMessage is still blocked.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
    LRESULT((msg == WM_POWERBROADCAST) as isize)
}

pub struct Controller {
    pub window: HWND,
    pub instance: HINSTANCE,
    power: Option<HPOWERNOTIFY>,
    hooks: Vec<HWINEVENTHOOK>,
}

impl Controller {
    pub fn new(renderer: bool) -> Result<Self> {
        let class_name = if renderer { RENDERER } else { CLASS };
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            for (name, proc) in [
                (class_name, Some(procedure as _)),
                (desktop::SURFACE, Some(surface_proc as _)),
            ] {
                let class = WNDCLASSW {
                    lpfnWndProc: proc,
                    hInstance: instance,
                    lpszClassName: name,
                    ..Default::default()
                };
                if RegisterClassW(&class) == 0 {
                    return Err(Error::from_thread());
                }
            }
            TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class_name,
                w!("The Wallpaper Incident"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?;
            let power = if !renderer {
                let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
                RegisterPowerSettingNotification(
                    HANDLE(window.0),
                    &GUID_CONSOLE_DISPLAY_STATE,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
                .ok()
            } else {
                None
            };
            let mut hooks = Vec::new();
            if !renderer {
                LISTENER.set(Some(window));
                for (first, last) in [
                    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                    (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                    (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
                ] {
                    let hook = SetWinEventHook(
                        first,
                        last,
                        None,
                        Some(desktop_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );
                    if !hook.0.is_null() {
                        hooks.push(hook);
                    }
                }
            }
            let controller = Self {
                window,
                instance,
                power,
                hooks,
            };
            // Fallback for missed notifications and a renderer health check.
            if SetTimer(Some(window), 1, 1000, None) == 0 {
                return Err(Error::from_thread());
            }
            Ok(controller)
        }
    }

    pub fn next(&self) -> Result<Event> {
        loop {
            if let Some(event) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
                return Ok(event);
            }
            let mut message = MSG::default();
            unsafe {
                match GetMessageW(&mut message, None, 0, 0).0 {
                    -1 => return Err(Error::from_thread()),
                    0 => return Ok(Event::Command(tray::EXIT)),
                    _ => {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
    }

    // Let the local benchmark sample playback time without writing a log.
    pub fn publish_position(&self, milliseconds: u32) {
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, milliseconds as isize);
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        unsafe {
            LISTENER.set(None);
            for hook in self.hooks.drain(..) {
                let _ = UnhookWinEvent(hook);
            }
            let _ = KillTimer(Some(self.window), 1);
            if let Some(power) = self.power {
                let _ = UnregisterPowerSettingNotification(power);
            }
            let _ = WTSUnRegisterSessionNotification(self.window);
            let _ = DestroyWindow(self.window);
        }
    }
}
