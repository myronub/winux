//! Real taskbar control via the Windows shell (SHAppBarMessage). Only compiled on Windows.
//! No registry edit and no Explorer restart needed. Verified only by CI (see tests/).

use crate::{CoreError, TaskbarStore};
use windows_sys::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

pub struct ShellTaskbar;

/// The taskbar's own window. SHAppBarMessage wants a window handle; "Shell_TrayWnd" is the taskbar.
fn taskbar_window() -> Result<isize, CoreError> {
    let class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if hwnd.is_null() {
        Err(CoreError::Store("no taskbar found (is Explorer running?)".into()))
    } else {
        Ok(hwnd as isize)
    }
}

fn data(hwnd: isize, state: u32) -> APPBARDATA {
    let mut d: APPBARDATA = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
    d.hWnd = hwnd as _;
    d.lParam = state as isize;
    d
}

fn current_state(hwnd: isize) -> u32 {
    let mut d = data(hwnd, 0);
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 }
}

impl TaskbarStore for ShellTaskbar {
    fn auto_hide(&self) -> Result<bool, CoreError> {
        let hwnd = taskbar_window()?;
        Ok(current_state(hwnd) & ABS_AUTOHIDE != 0)
    }

    fn set_auto_hide(&mut self, hide: bool) -> Result<(), CoreError> {
        let hwnd = taskbar_window()?;
        // Keep the other state bits (e.g. "always on top"), change only the auto-hide bit.
        let cur = current_state(hwnd);
        let new = if hide { cur | ABS_AUTOHIDE } else { cur & !ABS_AUTOHIDE };
        let mut d = data(hwnd, new);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
        // Read back: the shell does not return an error code, so verify it really changed.
        if (current_state(hwnd) & ABS_AUTOHIDE != 0) == hide {
            Ok(())
        } else {
            Err(CoreError::Store("Windows did not accept the taskbar change".into()))
        }
    }
}
