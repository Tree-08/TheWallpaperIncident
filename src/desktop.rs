//! Explorer's wallpaper hierarchy is undocumented. Only attach to a known
//! layout. Never use a top-level full-screen window as a fallback.
use std::mem::size_of;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::*,
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        UI::WindowsAndMessaging::*,
    },
    core::{Error, PCWSTR, Result, w},
};

pub const SURFACE: PCWSTR = w!("TheWallpaperIncident.Surface");
const SPAWN_WORKER: u32 = 0x052c;

fn child(parent: HWND, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(Some(parent), None, class, None).ok() }
}

#[derive(Clone, Copy)]
struct Host {
    parent: HWND,
    icons_above: Option<HWND>,
}

fn find_host() -> Result<Host> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None)?;
        let raised =
            GetWindowLongPtrW(progman, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
        // Ask Explorer to split the icon and wallpaper layers. A hung shell
        // must not hold up the wallpaper controller indefinitely.
        if !raised || child(progman, w!("WorkerW")).is_none() {
            SendMessageTimeoutW(
                progman,
                SPAWN_WORKER,
                WPARAM(0xd),
                LPARAM(1),
                SMTO_ABORTIFHUNG,
                400,
                None,
            );
        }
        if raised {
            if let (Some(icons), Some(_)) = (
                child(progman, w!("SHELLDLL_DefView")),
                child(progman, w!("WorkerW")),
            ) {
                return Ok(Host {
                    parent: progman,
                    icons_above: Some(icons),
                });
            }
        } else {
            // Classic shell: the sibling below the icon host is the backdrop.
            let mut after = None;
            while let Ok(host) = FindWindowExW(None, after, w!("WorkerW"), None) {
                if child(host, w!("SHELLDLL_DefView")).is_some() {
                    let parent = FindWindowExW(None, Some(host), w!("WorkerW"), None)?;
                    return Ok(Host {
                        parent,
                        icons_above: None,
                    });
                }
                after = Some(host);
            }
            if child(progman, w!("SHELLDLL_DefView")).is_some() {
                let parent = FindWindowExW(None, Some(progman), w!("WorkerW"), None)?;
                return Ok(Host {
                    parent,
                    icons_above: None,
                });
            }
        }
        Err(Error::new(
            E_FAIL,
            "Explorer's desktop layers are unavailable.",
        ))
    }
}

pub struct Surface {
    pub hwnd: HWND,
    host: Host,
    pub width: i32,
    pub height: i32,
}

impl Surface {
    pub fn attach(instance: HINSTANCE) -> Result<Self> {
        Self::create(instance, find_host()?, w!("Incident video"))
    }

    fn create(instance: HINSTANCE, host: Host, title: PCWSTR) -> Result<Self> {
        unsafe {
            let mut style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT;
            if host.icons_above.is_some() {
                style |= WS_EX_LAYERED;
            }
            let width = GetSystemMetrics(SM_CXSCREEN);
            let height = GetSystemMetrics(SM_CYSCREEN);
            let mut origin = POINT::default();
            ScreenToClient(host.parent, &mut origin).ok()?;
            let hwnd = CreateWindowExW(
                style,
                SURFACE,
                title,
                WS_CHILD | WS_CLIPSIBLINGS,
                origin.x,
                origin.y,
                width,
                height,
                Some(host.parent),
                None,
                Some(instance),
                None,
            )?;
            let surface = Self {
                hwnd,
                host,
                width,
                height,
            };
            if host.icons_above.is_some() {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            }
            surface.order(false)?;
            Ok(surface)
        }
    }

    /// Preserve the last paused video frame in a separate desktop layer.
    /// Only copy The Wallpaper Incident's own video window. Never read the screen or other apps.
    pub fn freeze(instance: HINSTANCE, renderer: u32) -> Option<Self> {
        let host = find_host().ok()?;
        unsafe {
            let live =
                FindWindowExW(Some(host.parent), None, SURFACE, w!("Incident video")).ok()?;
            let mut pid = 0;
            GetWindowThreadProcessId(live, Some(&mut pid));
            if pid != renderer || IsHungAppWindow(live).as_bool() {
                return None;
            }
            let still = Self::create(instance, host, w!("Incident still")).ok()?;
            SetWindowPos(
                still.hwnd,
                Some(live),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .ok()?;
            let dc = GetDC(Some(still.hwnd));
            if dc.is_invalid() {
                return None;
            }
            // PW_RENDERFULLCONTENT also captures a hardware-rendered video.
            let copied = PrintWindow(live, dc, PRINT_WINDOW_FLAGS(2)).as_bool();
            ReleaseDC(Some(still.hwnd), dc);
            copied.then_some(still)
        }
    }

    pub fn valid(&self) -> bool {
        unsafe {
            GetParent(self.hwnd).ok() == Some(self.host.parent)
                && self
                    .host
                    .icons_above
                    .is_none_or(|h| IsWindow(Some(h)).as_bool())
        }
    }

    pub fn order(&self, show: bool) -> Result<()> {
        let mut flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
        if show {
            flags |= SWP_SHOWWINDOW;
        }
        unsafe {
            SetWindowPos(
                self.hwnd,
                self.host.icons_above.or(Some(HWND_TOP)),
                0,
                0,
                0,
                0,
                flags,
            )
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // DestroyWindow can only destroy a window created by this same thread.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

// A small floating window (including Task Manager) can have focus while a
// maximized app beneath it still completely hides the desktop.
struct Coverage {
    work: RECT,
    shell: HWND,
    covered: bool,
}

unsafe extern "system" fn check_window(hwnd: HWND, context: LPARAM) -> windows::core::BOOL {
    unsafe {
        let state = &mut *(context.0 as *mut Coverage);
        if hwnd == state.shell || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return true.into();
        }
        let mut rect = RECT::default();
        let work = state.work;
        if GetWindowRect(hwnd, &mut rect).is_err()
            || rect.left > work.left + 1
            || rect.top > work.top + 1
            || rect.right < work.right - 1
            || rect.bottom < work.bottom - 1
        {
            return true.into();
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        if [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ]
        .iter()
        .any(|name| class[..n].iter().copied().eq(name.encode_utf16()))
        {
            return true.into();
        }
        let styles = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if styles & WS_EX_TRANSPARENT.0 != 0
            || (styles & WS_EX_TOOLWINDOW.0 != 0 && hwnd != GetForegroundWindow())
        {
            return true.into();
        }
        if styles & WS_EX_LAYERED.0 != 0 {
            let mut alpha = 255;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                && flags.contains(LWA_ALPHA)
                && alpha < 255
            {
                return true.into();
            }
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked != 0 {
            return true.into();
        }
        state.covered = true;
        false.into()
    }
}

pub fn covered() -> bool {
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let mut state = Coverage {
            work: info.rcWork,
            shell: GetShellWindow(),
            covered: false,
        };
        // EnumWindows calls back synchronously, while state is still alive.
        let _ = EnumWindows(
            Some(check_window),
            LPARAM((&mut state as *mut Coverage) as isize),
        );
        state.covered
    }
}
