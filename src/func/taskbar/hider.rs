use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, ShowWindow, SW_HIDE, SW_SHOW,
};

pub fn hide() {
    let class = "Shell_TrayWnd\0".encode_utf16().collect::<Vec<_>>();

    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());

        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

pub fn show() {
    let class = "Shell_TrayWnd\0".encode_utf16().collect::<Vec<_>>();

    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());

        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_SHOW);
        }
    }
}