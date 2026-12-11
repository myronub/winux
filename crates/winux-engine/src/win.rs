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
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::core::BOOL;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::Threading::{GetCurrentThreadId, Sleep};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::bind::Action;
use crate::layout::{Rect, dwindle};
use crate::settings::{EngineSettings, WindowRule};

/// "Don't fire again while the key is held down."
const MOD_NOREPEAT: u32 = 0x4000;
/// Tells DWM "use the normal border color again".
const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
const WM_TILE_NOW: u32 = WM_APP + 1;
const WM_UNTILE_NOW: u32 = WM_APP + 2;

/// Thread id of the main loop, so Ctrl+C (which arrives on another thread) can wake it up.
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);

struct State {
    settings: EngineSettings,
    /// Windows we are currently tiling, in layout order. Stored as numbers: a window handle is just an id.
    tiled: Vec<isize>,
    /// Where each tiled window was before we touched it (position, size, maximized or not).
    saved: HashMap<isize, SavedWindow>,
    /// The window that currently has the "active" border color.
    active: isize,
}

#[derive(Default)]
struct SavedWindow {
    placement: Option<WINDOWPLACEMENT>,
    style: Option<i32>,
    border_color: Option<u32>,
    caption_color: Option<u32>,
}

struct EnumContext<'a> {
    windows: &'a mut Vec<isize>,
    settings: &'a EngineSettings,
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

fn window_title(h: HWND) -> String {
    let length = unsafe { GetWindowTextLengthW(h) }.max(0) as usize;
    let mut buffer = vec![0u16; length + 1];
    let read = unsafe { GetWindowTextW(h, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..read.max(0) as usize])
}

fn rule_matches(settings: &EngineSettings, h: HWND, select: impl Fn(&WindowRule) -> bool) -> bool {
    let class = class_name(h);
    let title = window_title(h);
    settings
        .window_rules
        .iter()
        .any(|rule| select(rule) && rule.matches(&class, &title))
}

/// Should this window be tiled? Only normal, visible, resizable app windows - not the taskbar,
/// tool windows, pop-ups, minimized windows or windows hidden on another virtual desktop.
fn is_tileable(h: HWND, settings: &EngineSettings) -> bool {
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
        if style & WS_THICKFRAME == 0
            && !rule_matches(settings, h, |rule| rule.borderless)
        {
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
    let context = unsafe { &mut *(lparam as *mut EnumContext<'_>) };
    if is_tileable(h, context.settings) {
        context.windows.push(h as isize);
    }
    1 // keep enumerating
}

fn visible_windows(settings: &EngineSettings) -> Vec<isize> {
    let mut list: Vec<isize> = Vec::new();
    let mut context = EnumContext { windows: &mut list, settings };
    unsafe { EnumWindows(Some(collect), &mut context as *mut EnumContext<'_> as LPARAM) };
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

fn current_rect(h: HWND) -> Rect {
    let mut outer: RECT = unsafe { zeroed() };
    let mut visible: RECT = unsafe { zeroed() };
    unsafe {
        GetWindowRect(h, &mut outer);
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut visible as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        ) == 0
        {
            return Rect::new(visible.left, visible.top, visible.right - visible.left, visible.bottom - visible.top);
        }
    }
    Rect::new(outer.left, outer.top, outer.right - outer.left, outer.bottom - outer.top)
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
        unsafe {
            DwmSetWindowAttribute(
                h,
                DWMWA_BORDER_COLOR as u32,
                &c as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
            DwmSetWindowAttribute(
                h,
                DWMWA_CAPTION_COLOR as u32,
                &c as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }
    }
}

fn get_dwm_color(h: HWND, attribute: i32) -> Option<u32> {
    let mut color = 0u32;
    let result = unsafe {
        DwmGetWindowAttribute(
            h,
            attribute as u32,
            &mut color as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    (result == 0).then_some(color)
}

fn set_dwm_color(h: HWND, attribute: i32, color: u32) {
    unsafe {
        DwmSetWindowAttribute(
            h,
            attribute as u32,
            &color as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

fn remember_window(saved: &mut HashMap<isize, SavedWindow>, h: HWND) {
    let state = saved.entry(h as isize).or_default();
    if state.style.is_none() {
        state.style = Some(unsafe { GetWindowLongW(h, GWL_STYLE) });
        state.border_color = get_dwm_color(h, DWMWA_BORDER_COLOR);
        state.caption_color = get_dwm_color(h, DWMWA_CAPTION_COLOR);
    }
}

fn apply_borderless(h: HWND) {
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    let mask = (WS_CAPTION | WS_THICKFRAME) as i32;
    let new_style = style & !mask;
    if new_style != style {
        unsafe {
            SetWindowLongW(h, GWL_STYLE, new_style);
            SetWindowPos(
                h,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
        }
    }
}

// ---------------------------------------------------------------- actions

impl State {
    fn tile(&mut self) {
        let found = visible_windows(&self.settings);
        for &w in &found {
            let h = hwnd(w);
            if rule_matches(&self.settings, h, |rule| rule.borderless) {
                remember_window(&mut self.saved, h);
                apply_borderless(h);
            }
        }
        let found: Vec<_> = found
            .into_iter()
            .filter(|w| !rule_matches(&self.settings, hwnd(*w), |rule| rule.float))
            .collect();
        // Keep the old order for windows we already tile, add new ones at the end, drop closed ones.
        self.tiled.retain(|w| found.contains(w));
        for w in found {
            if !self.tiled.contains(&w) {
                self.tiled.push(w);
            }
        }
        self.saved.retain(|w, _| unsafe { IsWindow(hwnd(*w)) != 0 });

        let rects = dwindle(work_area(), self.tiled.len(), self.settings.gap);
        let mut moves = Vec::new();
        for (&w, r) in self.tiled.iter().zip(rects) {
            let h = hwnd(w);
            remember_window(&mut self.saved, h);
            let state = self.saved.get_mut(&w).unwrap();
            if state.placement.is_none() {
                let mut placement: WINDOWPLACEMENT = unsafe { zeroed() };
                placement.length = size_of::<WINDOWPLACEMENT>() as u32;
                if unsafe { GetWindowPlacement(h, &mut placement) } == 0 {
                    eprintln!("could not save the placement of window {w}; leaving it unchanged");
                    continue;
                }
                state.placement = Some(placement);
            }
            let start = current_rect(h);
            moves.push((h, start, r));
            if self.settings.style_titlebars {
                set_border(h, self.settings.inactive_border);
            }
        }
        if self.settings.animate_tiling {
            const FRAMES: i32 = 8;
            for frame in 1..=FRAMES {
                for (h, start, target) in &moves {
                    place(
                        *h,
                        Rect::new(
                            start.x + (target.x - start.x) * frame / FRAMES,
                            start.y + (target.y - start.y) * frame / FRAMES,
                            start.w + (target.w - start.w) * frame / FRAMES,
                            start.h + (target.h - start.h) * frame / FRAMES,
                        ),
                    );
                }
                unsafe { Sleep(15) };
            }
        } else {
            for (h, _, target) in moves {
                place(h, target);
            }
        }
        self.mark_active(unsafe { GetForegroundWindow() } as isize);
        println!("tiled {} window(s)", self.tiled.len());
    }

    fn untile(&mut self) {
        for (w, saved) in self.saved.drain() {
            let h = hwnd(w);
            // Skip windows that were closed meanwhile.
            if unsafe { IsWindow(h) } != 0 {
                if let Some(style) = saved.style {
                    unsafe {
                        let current = GetWindowLongW(h, GWL_STYLE);
                        let mask = (WS_CAPTION | WS_THICKFRAME) as i32;
                        SetWindowLongW(h, GWL_STYLE, (current & !mask) | (style & mask));
                        SetWindowPos(
                            h,
                            null_mut(),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
                        );
                    }
                }
                if self.settings.style_titlebars {
                    set_dwm_color(h, DWMWA_BORDER_COLOR, saved.border_color.unwrap_or(COLOR_DEFAULT));
                    set_dwm_color(h, DWMWA_CAPTION_COLOR, saved.caption_color.unwrap_or(COLOR_DEFAULT));
                }
                if let Some(placement) = saved.placement {
                    unsafe { SetWindowPlacement(h, &placement) };
                }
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
        if self.settings.style_titlebars {
            set_border(hwnd(w), self.settings.active_border);
        }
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

pub struct EngineHandle {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn start(settings: EngineSettings) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("winux-window-engine".into())
            .spawn(move || run_inner(settings, Some(ready_tx)))
            .map_err(|e| format!("could not start window engine: {e}"))?;
        let thread_id = match ready_rx.recv() {
            Ok(id) => id,
            Err(e) => {
                let _ = thread.join();
                return Err(format!("window engine stopped during startup: {e}"));
            }
        };
        Ok(Self {
            thread_id,
            thread: Some(thread),
        })
    }

    pub fn stop(&mut self) -> Result<(), String> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        if !thread.is_finished()
            && unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) } == 0
        {
            self.thread = Some(thread);
            return Err("could not signal the window engine to stop".into());
        }
        thread
            .join()
            .map_err(|_| "window engine thread panicked while stopping".into())
    }

    pub fn tile_now(&self) -> Result<(), String> {
        self.post_command(WM_TILE_NOW, "could not send tile command")
    }

    pub fn untile_now(&self) -> Result<(), String> {
        self.post_command(WM_UNTILE_NOW, "could not send restore command")
    }

    fn post_command(&self, message: u32, error: &str) -> Result<(), String> {
        if unsafe { PostThreadMessageW(self.thread_id, message, 0, 0) } == 0 {
            Err(error.into())
        } else {
            Ok(())
        }
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub fn run(settings: EngineSettings) {
    run_inner(settings, None);
}

fn run_inner(settings: EngineSettings, ready: Option<SyncSender<u32>>) {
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
    if let Some(ready) = ready {
        unsafe {
            let mut queue_message: MSG = zeroed();
            PeekMessageW(&mut queue_message, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
        }
        let _ = ready.send(MAIN_THREAD.load(Ordering::SeqCst));
    }

    // The message loop: Windows delivers hotkeys (and focus events) here, one at a time.
    unsafe {
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TILE_NOW || msg.message == WM_UNTILE_NOW {
                let action = if msg.message == WM_TILE_NOW {
                    Action::Tile
                } else {
                    Action::Untile
                };
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.run_action(action);
                    }
                });
            } else if msg.message == WM_HOTKEY {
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
        SetConsoleCtrlHandler(Some(on_ctrl), 0);
    }
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.untile();
        }
    });
    MAIN_THREAD.store(0, Ordering::SeqCst);
    println!("winuxd stopped.");
}

#[allow(non_snake_case)]
unsafe fn SetProcessDpiAwarenessContext_wrapper() {
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
