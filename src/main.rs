// Winux entry point: connects the Slint window (ui/app.slint) to the logic in winux-core.

use std::cell::RefCell;
use std::rc::Rc;

slint::include_modules!(); // brings in the `AppWindow` type generated from ui/app.slint

use winux_core::{AppsTheme, CoreError, WindowsAppTheme};

#[cfg(windows)]
type Store = winux_core::RegistryStore;
#[cfg(not(windows))]
type Store = winux_core::InMemoryStore; // never used for real changes: UI is disabled off Windows

/// Create the Windows theme setting. Where the backup file lives: the user's config folder.
fn make_setting() -> WindowsAppTheme<Store> {
    let dir = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Winux");
    #[cfg(windows)]
    let (store, notify): (Store, Box<dyn Fn()>) =
        (winux_core::RegistryStore, Box::new(winux_core::broadcast_theme_change));
    #[cfg(not(windows))]
    let (store, notify): (Store, Box<dyn Fn()>) = (winux_core::InMemoryStore::new(None), Box::new(|| {}));
    WindowsAppTheme::new(store, dir.join("apps-theme-backup.json"), notify)
}

/// Push the current real state into the window.
fn refresh(ui: &AppWindow, setting: &WindowsAppTheme<Store>, result: Result<(), CoreError>) {
    ui.set_windows_supported(cfg!(windows));
    ui.set_error(result.err().map(|e| e.to_string()).unwrap_or_default().into());
    if cfg!(windows) {
        match setting.current() {
            Ok(t) => {
                ui.set_windows_dark(t == AppsTheme::Dark);
                ui.set_windows_status(if t == AppsTheme::Dark { "Dark" } else { "Light" }.into());
            }
            Err(e) => ui.set_windows_status(e.to_string().into()),
        }
        ui.set_can_restore(setting.can_revert());
    } else {
        ui.set_windows_status("Not available - Winux is not running on Windows".into());
        ui.set_can_restore(false);
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    // Rc<RefCell<..>> lets both button callbacks share and change the same setting.
    let setting = Rc::new(RefCell::new(make_setting()));
    refresh(&ui, &setting.borrow(), Ok(()));

    let (weak, s) = (ui.as_weak(), setting.clone());
    ui.on_windows_dark_toggled(move |dark| {
        let theme = if dark { AppsTheme::Dark } else { AppsTheme::Light };
        let result = s.borrow_mut().apply(theme);
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let (weak, s) = (ui.as_weak(), setting.clone());
    ui.on_restore_windows_default(move || {
        let result = s.borrow_mut().revert();
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    ui.run()
}
