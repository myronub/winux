// Windows-only: these call Win32 directly. On other systems (e.g. a Mac used
// for UI work) they do nothing, so the egui test app still builds and runs.
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, ShowWindow, SW_HIDE, SW_SHOW,
};

#[cfg(windows)]
pub fn hide() {
    let class = "Shell_TrayWnd\0".encode_utf16().collect::<Vec<_>>();

    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());

        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

#[cfg(windows)]
pub fn show() {
    let class = "Shell_TrayWnd\0".encode_utf16().collect::<Vec<_>>();

    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());

        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_SHOW);
        }
    }
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn hide() {}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn show() {}
