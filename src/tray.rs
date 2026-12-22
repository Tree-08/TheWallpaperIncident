use std::{
    env,
    ffi::OsString,
    io::{Read, Write},
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::{self, JoinHandle},
};
use windows::{
    Win32::{
        Foundation::*,
        UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{Error, HSTRING, PCWSTR, PWSTR, Result, w},
};

use crate::policy::Policy;

pub const TRAY: u32 = WM_APP + 4;
pub const OPEN: usize = 1;
pub const TOGGLE: usize = 2;
pub const BATTERY: usize = 3;
pub const COVER: usize = 4;
pub const EXIT: usize = 5;
pub const PAUSE: usize = 6;
pub const RESUME: usize = 7;
pub const OPTIMIZE: usize = 8;

// Shell extensions loaded by the common dialog should not remain in the
// controller's working set after the user has picked a file.
pub struct Picker {
    child: Child,
    output: Option<JoinHandle<std::io::Result<Vec<u8>>>>,
}

impl Picker {
    pub fn open() -> Result<Self> {
        let mut child = Command::new(env::current_exe()?)
            .arg("--pick")
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdout.take().expect("stdout pipe was requested");
        // Drain even paths longer than the default pipe buffer while the
        // controller stays responsive to pause and exit.
        let output = thread::spawn(move || {
            let mut data = Vec::new();
            pipe.read_to_end(&mut data)?;
            Ok(data)
        });
        Ok(Self {
            child,
            output: Some(output),
        })
    }

    pub fn finished(&self) -> bool {
        self.output.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub fn wait(mut self) -> Result<Option<PathBuf>> {
        let status = self.child.wait()?;
        let data = self
            .output
            .take()
            .unwrap()
            .join()
            .map_err(|_| Error::new(E_FAIL, "Could not read the selected file."))??;
        if !status.success() || !data.len().is_multiple_of(2) {
            return Err(Error::new(E_FAIL, "The video picker failed."));
        }
        if data.is_empty() {
            return Ok(None);
        }
        let path: Vec<_> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_le_bytes(b))
            .collect();
        Ok(Some(OsString::from_wide(&path).into()))
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        if self.child.try_wait().is_ok_and(|s| s.is_none()) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn show_picker() -> Result<()> {
    let mut name = vec![0u16; 32768];
    let mut open = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrTitle: w!("The Wallpaper Incident | Choose a video wallpaper"),
        lpstrFilter: w!(
            "Video files\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm\0All files\0*.*\0"
        ),
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    unsafe {
        if GetOpenFileNameW(&mut open).as_bool() {
            let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            let bytes: Vec<_> = name[..len].iter().flat_map(|c| c.to_le_bytes()).collect();
            std::io::stdout().write_all(&bytes)?;
            return Ok(());
        }
        let code = CommDlgExtendedError().0;
        if code != 0 {
            return Err(Error::new(
                E_FAIL,
                format!("Could not open the video picker ({code})."),
            ));
        }
    }
    Ok(())
}

pub fn error(text: &str) {
    unsafe {
        let _ = MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("The Wallpaper Incident"),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub struct Tray {
    data: NOTIFYICONDATAW,
    state: (&'static str, bool),
    label: HSTRING,
    installed: bool,
}

impl Tray {
    pub fn new(window: HWND, instance: HINSTANCE) -> Result<Self> {
        // MAKEINTRESOURCEW encodes a numeric resource ID in the low word.
        let icon = unsafe { LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))? };
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            hIcon: icon,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        Ok(Self {
            data,
            state: ("", false),
            label: HSTRING::new(),
            installed: false,
        })
    }

    pub fn update(&mut self, status: &'static str, sleeping: bool) {
        if self.state == (status, sleeping) && self.installed {
            return;
        }
        self.state = (status, sleeping);
        let suffix = if sleeping { " · Sleeping" } else { "" };
        self.label = HSTRING::from(format!("The Wallpaper Incident | {status}{suffix}"));
        let title = &self.label;
        self.data.szTip.fill(0);
        let n = title.len().min(self.data.szTip.len() - 1);
        self.data.szTip[..n].copy_from_slice(&title[..n]);
        unsafe {
            let _ = SetWindowTextW(self.data.hWnd, title);
            let action = if self.installed { NIM_MODIFY } else { NIM_ADD };
            self.installed = Shell_NotifyIconW(action, &self.data).as_bool();
        }
    }

    pub fn restore(&mut self) {
        self.installed = false;
    }

    pub fn menu(&self, policy: &Policy, smaller: bool, encoding: bool) -> Result<usize> {
        unsafe {
            let window = self.data.hWnd;
            let mut pt = POINT::default();
            GetCursorPos(&mut pt)?;
            let menu = CreatePopupMenu()?;
            let check = |enabled: bool| if enabled { MF_CHECKED } else { MF_UNCHECKED };
            let result = (|| {
                AppendMenuW(menu, MF_GRAYED, 0, &self.label)?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(menu, MF_STRING, OPEN, w!("Choose video…"))?;
                if encoding {
                    AppendMenuW(menu, MF_GRAYED, 0, w!("Creating low-memory copy…"))?;
                } else {
                    AppendMenuW(
                        menu,
                        check(smaller),
                        OPTIMIZE,
                        w!("Use low-memory copy (up to 1080p)"),
                    )?;
                }
                AppendMenuW(
                    menu,
                    MF_STRING,
                    TOGGLE,
                    if policy.manual {
                        w!("Resume")
                    } else {
                        w!("Pause")
                    },
                )?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(
                    menu,
                    check(!policy.keep_playing),
                    COVER,
                    w!("Pause when covered"),
                )?;
                AppendMenuW(
                    menu,
                    check(policy.pause_on_battery),
                    BATTERY,
                    w!("Pause on battery"),
                )?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(menu, MF_STRING, EXIT, w!("Exit The Wallpaper Incident"))?;
                let _ = SetForegroundWindow(window);
                let chosen = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    pt.x,
                    pt.y,
                    None,
                    window,
                    None,
                );
                let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
                Ok(chosen.0 as usize)
            })();
            let _ = DestroyMenu(menu);
            result
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
        }
    }
}
