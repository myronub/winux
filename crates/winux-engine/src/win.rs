//! The Windows-only part of winuxd: find windows, move them, color their borders, listen for hotkeys.
//! Everything that decides WHERE windows go lives in `layout.rs` (tested everywhere); this file
//! only talks to Windows. It has NOT been run on a real desktop yet (written on a Mac).
//!
//! How it works, in short:
//!   1. Register every `bind` as a global hotkey.
//!   2. Sit in a message loop. When a hotkey arrives, run its action.
//!   3. `tile`: list windows, remember where each was, move them to the computed rectangles.
//!   4. `untile` / quit / Ctrl+C: put every window back where it was.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::core::BOOL;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::bind::Action;
use crate::layout::{Rect, dwindle};
use crate::settings::EngineSettings;

/// "Don't fire again while the key is held down."
const MOD_NOREPEAT: u32 = 0x4000;
/// Tells DWM "use the normal border color again".
const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;

/// Thread id of the main loop, so Ctrl+C (which arrives on another thread) can wake it up.
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);

struct State {
    settings: EngineSettings,
    /// Windows we are currently tiling, in layout order. Stored as numbers: a window handle is just an id.
    tiled: Vec<isize>,
    /// Where each tiled window was before we touched it (position, size, maximized or not).
    saved: HashMap<isize, WINDOWPLACEMENT>,
    /// The window that currently has the "active" border color.
    active: isize,
}

thread_local! {
    // Only the main thread touches this (hotkeys and focus events are delivered to it).
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn hwnd(id: isize) -> HWND {
    id as HWND
}

// ---------------------------------------------------------------- finding windows

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Should this window be tiled? Only normal, visible, resizable app windows - not the taskbar,
/// tool windows, pop-ups, minimized windows or windows hidden on another virtual desktop.
fn is_tileable(h: HWND) -> bool {
    unsafe {
        if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            return false;
        }
        if !GetWindow(h, GW_OWNER).is_null() {
            return false; // dialogs and pop-ups belong to another window
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
            return false;
        }
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        if style & WS_THICKFRAME == 0 {
            return false; // fixed-size window (e.g. Calculator): leave it alone
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        // "Cloaked" = technically visible but hidden (other virtual desktop, suspended UWP app).
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut u32 as *mut c_void, size_of::<u32>() as u32);
        if hr == 0 && cloaked != 0 {
            return false;
        }
    }
    !matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

unsafe extern "system" fn collect(h: HWND, lparam: LPARAM) -> BOOL {
    // `lparam` carries a pointer to our Vec, passed in by `visible_windows` below.
    let list = unsafe { &mut *(lparam as *mut Vec<isize>) };
    if is_tileable(h) {
        list.push(h as isize);
    }
    1 // keep enumerating
}

fn visible_windows() -> Vec<isize> {
    let mut list: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut list as *mut Vec<isize> as LPARAM) };
    list
}

/// The usable screen area of the main monitor (screen minus the taskbar).
fn work_area() -> Rect {
    let mut r: RECT = unsafe { zeroed() };
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut c_void, 0) };
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

// ---------------------------------------------------------------- moving windows

/// Windows 10/11 windows have an invisible border around them. To make the VISIBLE edges line up
/// with our rectangles we grow the target by the size of that invisible part.
fn invisible_frame(h: HWND) -> (i32, i32, i32, i32) {
    let mut outer: RECT = unsafe { zeroed() };
    let mut visible: RECT = unsafe { zeroed() };
    unsafe {
        GetWindowRect(h, &mut outer);
        let hr = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut visible as *mut RECT as *mut c_void, size_of::<RECT>() as u32);
        if hr != 0 {
            return (0, 0, 0, 0);
        }
    }
    (visible.left - outer.left, visible.top - outer.top, outer.right - visible.right, outer.bottom - visible.bottom)
}

fn place(h: HWND, r: Rect) {
    let (l, t, rt, b) = invisible_frame(h);
    unsafe {
        if IsZoomed(h) != 0 {
            ShowWindow(h, SW_RESTORE); // a maximized window ignores SetWindowPos
        }
        SetWindowPos(h, null_mut(), r.x - l, r.y - t, r.w + l + rt, r.h + t + b, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn set_border(h: HWND, color: Option<u32>) {
    if let Some(c) = color {
        // Windows 11 only. On Windows 10 this call fails harmlessly and borders just stay as they are.
        unsafe { DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &c as *const u32 as *const c_void, size_of::<u32>() as u32) };
    }
}

fn reset_border(h: HWND, settings: &EngineSettings) {
    if settings.active_border.is_some() || settings.inactive_border.is_some() {
        unsafe { DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &COLOR_DEFAULT as *const u32 as *const c_void, size_of::<u32>() as u32) };
    }
}

// ---------------------------------------------------------------- actions

impl State {
    fn tile(&mut self) {
        let found = visible_windows();
        // Keep the old order for windows we already tile, add new ones at the end, drop closed ones.
        self.tiled.retain(|w| found.contains(w));
        for w in found {
            if !self.tiled.contains(&w) {
                self.tiled.push(w);
            }
        }
        self.saved.retain(|w, _| self.tiled.contains(w));

        let rects = dwindle(work_area(), self.tiled.len(), self.settings.gap);
        for (&w, r) in self.tiled.iter().zip(rects) {
            let h = hwnd(w);
            self.saved.entry(w).or_insert_with(|| {
                let mut wp: WINDOWPLACEMENT = unsafe { zeroed() };
                wp.length = size_of::<WINDOWPLACEMENT>() as u32;
                unsafe { GetWindowPlacement(h, &mut wp) };
                wp
            });
            place(h, r);
            set_border(h, self.settings.inactive_border);
        }
        self.mark_active(unsafe { GetForegroundWindow() } as isize);
        println!("tiled {} window(s)", self.tiled.len());
    }

    fn untile(&mut self) {
        for (w, wp) in self.saved.drain() {
            let h = hwnd(w);
            // Skip windows that were closed meanwhile.
            if unsafe { IsWindow(h) } != 0 {
                unsafe { SetWindowPlacement(h, &wp) };
                reset_border(h, &self.settings);
            }
        }
        if !self.tiled.is_empty() {
            println!("restored {} window(s)", self.tiled.len());
        }
        self.tiled.clear();
        self.active = 0;
    }

    /// Give the focused tiled window the "active" border color and the previous one the "inactive" color.
    fn mark_active(&mut self, w: isize) {
        if !self.tiled.contains(&w) || w == self.active {
            return;
        }
        if self.active != 0 && self.tiled.contains(&self.active) {
            set_border(hwnd(self.active), self.settings.inactive_border);
        }
        set_border(hwnd(w), self.settings.active_border);
        self.active = w;
    }

    fn run_action(&mut self, action: Action) {
        match action {
            Action::Tile => self.tile(),
            Action::Untile => self.untile(),
            Action::Close => unsafe {
                let h = GetForegroundWindow();
                if !h.is_null() {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            },
            Action::Exec(cmd) => {
                use std::os::windows::process::CommandExt;
                // `start` lets Windows find programs by name (wt.exe, notepad ...). No console window flashes.
                let r = std::process::Command::new("cmd").args(["/C", "start", "", &cmd]).creation_flags(0x0800_0000).spawn();
                if let Err(e) = r {
                    eprintln!("exec '{cmd}' failed: {e}");
                }
            }
            Action::Quit => unsafe { PostQuitMessage(0) },
        }
    }
}

// ---------------------------------------------------------------- events

/// Called by Windows whenever another window gets focus.
unsafe extern "system" fn on_focus(_hook: HWINEVENTHOOK, _event: u32, h: HWND, _obj: i32, _child: i32, _thread: u32, _time: u32) {
    STATE.with(|s| {
        // try_borrow_mut: if we are in the middle of another action, skip instead of crashing.
        if let Ok(mut guard) = s.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.mark_active(h as isize);
            }
        }
    });
}

/// Ctrl+C / closing the console: wake the main loop so it can put the windows back before exiting.
unsafe extern "system" fn on_ctrl(_kind: u32) -> BOOL {
    unsafe { PostThreadMessageW(MAIN_THREAD.load(Ordering::SeqCst), WM_QUIT, 0, 0) };
    1
}

pub fn run(settings: EngineSettings) {
    unsafe {
        // Without this Windows would lie about window sizes on scaled (125%, 150%) screens.
        SetProcessDpiAwarenessContext_wrapper();
        MAIN_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        SetConsoleCtrlHandler(Some(on_ctrl), 1);
    }

    // Register hotkeys. The id of each hotkey is its index in the bind list.
    let mut registered = Vec::new();
    for (i, b) in settings.binds.iter().enumerate() {
        let ok = unsafe { RegisterHotKey(null_mut(), i as i32, b.mods | MOD_NOREPEAT, b.vk) } != 0;
        if ok {
            registered.push(i as i32);
        } else {
            eprintln!("warning: bind #{} could not be registered (already used by Windows or another program)", i + 1);
        }
    }
    println!("winuxd running: {} hotkey(s). Ctrl+C or your quit bind stops it and restores windows.", registered.len());

    STATE.with(|s| *s.borrow_mut() = Some(State { settings, tiled: Vec::new(), saved: HashMap::new(), active: 0 }));
    let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(on_focus), 0, 0, WINEVENT_OUTOFCONTEXT) };

    // The message loop: Windows delivers hotkeys (and focus events) here, one at a time.
    unsafe {
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam as usize;
                // Copy the action out first so we do not hold the state while running it.
                let action = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.settings.binds.get(id).map(|b| b.action.clone())));
                if let Some(action) = action {
                    STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.run_action(action);
                        }
                    });
                }
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    // Shutting down: always give the user their desktop back.
    unsafe {
        for id in registered {
            UnregisterHotKey(null_mut(), id);
        }
        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
    }
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.untile();
        }
    });
    println!("winuxd stopped.");
}

#[allow(non_snake_case)]
unsafe fn SetProcessDpiAwarenessContext_wrapper() {
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
