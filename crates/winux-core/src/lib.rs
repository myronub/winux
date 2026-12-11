//! winux-core: the logic behind Winux, with no UI code in it.
//!
//! Keeping this separate from the egui UI means we can unit-test it on any
//! computer (even a Mac) and the UI only has to call a few simple functions.

mod atomic_file;
mod config;
mod error;
mod profile;
mod store;
mod taskbar;
mod theme_setting;
mod wallpaper;
#[cfg(windows)]
mod windows_store;
#[cfg(windows)]
mod windows_taskbar;

pub use config::{Config, ConfigError};
pub use error::CoreError;
pub use profile::{
    Appearance, PROFILE_FILE_NAME, PROFILE_SCHEMA_VERSION, ProfileError, ProfileStore, RiceProfile,
    TaskbarConfig, WidgetConfig, WindowManagerConfig, WindowRuleConfig,
};
pub use store::{InMemoryStore, SettingStore};
pub use taskbar::{InMemoryTaskbar, TaskbarAutoHide, TaskbarStore};
pub use theme_setting::{AppsTheme, Backup, WindowsAppTheme};
pub use wallpaper::{Wallpaper, WallpaperError};
#[cfg(windows)]
pub use windows_store::{RegistryStore, broadcast_theme_change};
#[cfg(windows)]
pub use windows_taskbar::ShellTaskbar;
