// Winux entry point: connects the Slint window (ui/app.slint) to the logic in winux-core.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

slint::include_modules!(); // brings in the `AppWindow` type generated from ui/app.slint

use winux_core::{
    AppsTheme, CoreError, ProfileStore, TaskbarAutoHide, Wallpaper, WidgetConfig, WindowsAppTheme,
};

// On Windows we use the real stores. Elsewhere we use in-memory stand-ins that are never
// reachable from the UI (the Windows switches are disabled there).
#[cfg(windows)]
type ThemeStore = winux_core::RegistryStore;
#[cfg(not(windows))]
type ThemeStore = winux_core::InMemoryStore;
#[cfg(windows)]
type TaskbarStore = winux_core::ShellTaskbar;
#[cfg(not(windows))]
type TaskbarStore = winux_core::InMemoryTaskbar;

/// Everything the UI can change. One struct so both callbacks and refresh() share it.
struct Settings {
    theme: WindowsAppTheme<ThemeStore>,
    taskbar: TaskbarAutoHide<TaskbarStore>,
    profile: ProfileStore,
    wallpaper: Wallpaper,
}

/// Backups live in the user's config folder, e.g. %APPDATA%\Winux on Windows.
fn backup_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Winux")
}

fn make_settings() -> Settings {
    let dir = backup_dir();
    let profile = ProfileStore::open(dir.join("profiles").join("Default.winux"))
        .expect("the built-in profile path always ends in .winux");
    #[cfg(windows)]
    let (theme_store, notify, taskbar_store): (ThemeStore, Box<dyn Fn()>, TaskbarStore) = (
        winux_core::RegistryStore,
        Box::new(winux_core::broadcast_theme_change),
        winux_core::ShellTaskbar,
    );
    #[cfg(not(windows))]
    let (theme_store, notify, taskbar_store): (ThemeStore, Box<dyn Fn()>, TaskbarStore) = (
        winux_core::InMemoryStore::new(None),
        Box::new(|| {}),
        winux_core::InMemoryTaskbar::default(),
    );
    Settings {
        theme: WindowsAppTheme::new(theme_store, dir.join("apps-theme-backup.json"), notify),
        taskbar: TaskbarAutoHide::new(taskbar_store, dir.join("taskbar-backup.json")),
        profile,
        wallpaper: Wallpaper::new(dir.join("wallpaper-backup.txt")),
    }
}

/// A profile is configuration only. Creating or editing it never applies a Windows change;
/// the existing, explicit switches remain the only path that changes the operating system.
fn profile_status(profile: &ProfileStore) -> String {
    if !profile.profile_file().exists() {
        return match profile.initialize("Default") {
            Ok(p) => format!("{} — created at {}", p.name, profile.root().display()),
            Err(e) => format!("Could not create the default profile: {e}"),
        };
    }
    match profile.load() {
        Ok(p) => format!("{} — {}", p.name, profile.root().display()),
        Err(e) => format!("Profile needs attention: {e}"),
    }
}

/// Push the current real state into the window. `result` is the outcome of the last action.
fn refresh(ui: &AppWindow, s: &Settings, result: Result<(), CoreError>) {
    ui.set_windows_supported(cfg!(windows));
    ui.set_profile_status(profile_status(&s.profile).into());
    if let Ok(profile) = s.profile.load() {
        ui.set_app_dark(profile.appearance.mode == "dark");
        ui.set_wallpaper_path(profile.appearance.wallpaper.unwrap_or_default().into());
        ui.set_clock_widget_enabled(profile.widgets.iter().any(|w| w.id == "clock" && w.enabled));
    }
    ui.set_clock_text(clock_text().into());
    ui.set_wallpaper_can_restore(s.wallpaper.can_revert());
    ui.set_wallpaper_info(
        if cfg!(windows) {
            "Choose a local image, then apply. Winux keeps the original wallpaper for recovery."
        } else {
            "Windows only: wallpaper changes are unavailable on this computer."
        }
        .into(),
    );
    ui.set_error(
        result
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
            .into(),
    );
    if !cfg!(windows) {
        ui.set_windows_status("Not available - Winux is not running on Windows".into());
        ui.set_can_restore(false);
        return;
    }
    match s.theme.current() {
        Ok(t) => {
            ui.set_windows_dark(t == AppsTheme::Dark);
            ui.set_windows_status(
                if t == AppsTheme::Dark {
                    "Dark"
                } else {
                    "Light"
                }
                .into(),
            );
        }
        Err(e) => ui.set_windows_status(e.to_string().into()),
    }
    if let Ok(hidden) = s.taskbar.current() {
        ui.set_taskbar_hide(hidden);
        ui.set_taskbar_mode(if hidden { "Auto-hide" } else { "Default" }.into());
    }
    ui.set_can_restore(s.theme.can_revert() || s.taskbar.can_revert() || s.wallpaper.can_revert());
}

fn clock_text() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let minutes = (seconds / 60) % (24 * 60);
    format!("{:02}:{:02} UTC", minutes / 60, minutes % 60)
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    // Rc<RefCell<..>> lets several callbacks share and change the same settings.
    let settings = Rc::new(RefCell::new(make_settings()));
    refresh(&ui, &settings.borrow(), Ok(()));

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_app_theme_toggled(move |dark| {
        let result = s
            .borrow()
            .profile
            .load()
            .map_err(|e| CoreError::Profile(e.to_string()))
            .and_then(|mut p| {
                p.appearance.mode = if dark { "dark" } else { "light" }.into();
                s.borrow()
                    .profile
                    .save(&p)
                    .map_err(|e| CoreError::Profile(e.to_string()))
            });
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_clock_widget_toggled(move |enabled| {
        let result = (|| {
            let st = s.borrow();
            let mut profile = st
                .profile
                .load()
                .map_err(|e| CoreError::Profile(e.to_string()))?;
            profile.widgets.retain(|w| w.id != "clock");
            if enabled {
                profile.widgets.push(WidgetConfig {
                    id: "clock".into(),
                    enabled: true,
                });
            }
            st.profile
                .save(&profile)
                .map_err(|e| CoreError::Profile(e.to_string()))
        })();
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_windows_dark_toggled(move |dark| {
        let theme = if dark {
            AppsTheme::Dark
        } else {
            AppsTheme::Light
        };
        let result = s.borrow_mut().theme.apply(theme);
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_taskbar_hide_toggled(move |hide| {
        let result = (|| {
            let mut settings = s.borrow_mut();
            // Write the profile first. A failed disk write must never make a Windows change.
            let original = settings
                .profile
                .load()
                .map_err(|e| CoreError::Profile(e.to_string()))?;
            let mut profile = original.clone();
            profile.taskbar.auto_hide = hide;
            settings
                .profile
                .save(&profile)
                .map_err(|e| CoreError::Profile(e.to_string()))?;
            // If Windows rejects the change, put rice.toml back as it was. The taskbar
            // implementation itself has its own recovery backup.
            if let Err(error) = settings.taskbar.apply(hide) {
                let _ = settings.profile.save(&original);
                return Err(error);
            }
            Ok(())
        })();
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_taskbar_mode_selected(move |mode| {
        let hide = mode == "Auto-hide";
        let result = s.borrow_mut().taskbar.apply(hide);
        if result.is_ok() {
            let st = s.borrow();
            if let Ok(mut profile) = st.profile.load() {
                profile.taskbar.auto_hide = hide;
                if let Err(e) = st.profile.save(&profile) {
                    if let Some(ui) = weak.upgrade() {
                        refresh(&ui, &st, Err(CoreError::Profile(e.to_string())));
                    }
                    return;
                }
            }
        }
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_restore_windows_default(move || {
        // Try both even if the first fails, then report the first error (if any).
        let mut st = s.borrow_mut();
        let r1 = st.theme.revert();
        let r2 = st.taskbar.revert();
        let r3 = st
            .wallpaper
            .revert()
            .map_err(|e| CoreError::Store(e.to_string()));
        drop(st);
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), r1.and(r2).and(r3));
        }
    });

    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_wallpaper_apply(move |path| {
        let result = (|| {
            let st = s.borrow();
            let original = st
                .profile
                .load()
                .map_err(|e| CoreError::Profile(e.to_string()))?;
            let mut updated = original.clone();
            updated.appearance.wallpaper = Some(path.to_string());
            st.profile
                .save(&updated)
                .map_err(|e| CoreError::Profile(e.to_string()))?;
            if let Err(e) = st.wallpaper.apply(path.as_str()) {
                let _ = st.profile.save(&original);
                return Err(CoreError::Store(e.to_string()));
            }
            Ok(())
        })();
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });
    let (weak, s) = (ui.as_weak(), settings.clone());
    ui.on_wallpaper_restore(move || {
        let result = s
            .borrow()
            .wallpaper
            .revert()
            .map_err(|e| CoreError::Store(e.to_string()))
            .and_then(|()| {
                let st = s.borrow();
                let mut profile = st
                    .profile
                    .load()
                    .map_err(|e| CoreError::Profile(e.to_string()))?;
                profile.appearance.wallpaper = None;
                st.profile
                    .save(&profile)
                    .map_err(|e| CoreError::Profile(e.to_string()))
            });
        if let Some(ui) = weak.upgrade() {
            refresh(&ui, &s.borrow(), result);
        }
    });

    let timer = slint::Timer::default();
    let clock_ui = ui.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(30),
        move || {
            if let Some(ui) = clock_ui.upgrade() {
                ui.set_clock_text(clock_text().into());
            }
        },
    );
    ui.run()
}
