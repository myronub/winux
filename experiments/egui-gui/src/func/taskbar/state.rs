#[cfg(windows)]
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, APPBARDATA, ABM_SETSTATE,
    ABS_AUTOHIDE, ABS_ALWAYSONTOP,
};

#[cfg(windows)]
use super::hider;

#[derive(PartialEq, Clone, Copy, Default)]
pub enum TaskbarMode {
    #[default]
    Default,
    HoverPopup,
    Hidden,
}

#[cfg(windows)]
pub fn apply_taskbar_mode(mode: TaskbarMode) {
    let mut data = APPBARDATA::default();
    data.cbSize = std::mem::size_of::<APPBARDATA>() as u32;

    match mode {
        TaskbarMode::Default => {
            hider::show();
            data.lParam = ABS_ALWAYSONTOP as isize;
        }
        TaskbarMode::HoverPopup => {
            hider::show();
            data.lParam = ABS_AUTOHIDE as isize;
        }
        TaskbarMode::Hidden => {
            hider::hide();
            return;
        }
    }

    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut data);
    }
}

#[cfg(not(windows))]
pub fn apply_taskbar_mode(_mode: TaskbarMode) {}
