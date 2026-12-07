//! Runs ONLY on Windows (and in CI on a real Windows machine). It touches the real registry
//! value HKCU\...\Personalize\AppsUseLightTheme, then puts it back exactly as it was.
#![cfg(windows)]

use winux_core::{AppsTheme, RegistryStore, SettingStore, WindowsAppTheme, broadcast_theme_change};

#[test]
fn apply_dark_then_revert_restores_the_real_registry_value() {
    let dir = std::env::temp_dir().join(format!("winux-reg-test-{}", std::process::id()));
    let backup = dir.join("backup.json");

    // Remember what the machine had before we start (None = value did not exist).
    let original = RegistryStore.get().expect("read original value");

    let mut setting = WindowsAppTheme::new(RegistryStore, backup, Box::new(broadcast_theme_change));

    setting.apply(AppsTheme::Dark).expect("apply dark");
    assert_eq!(RegistryStore.get().unwrap(), Some(0), "dark = 0 in the registry");
    assert_eq!(setting.current().unwrap(), AppsTheme::Dark);

    setting.apply(AppsTheme::Light).expect("apply light");
    assert_eq!(RegistryStore.get().unwrap(), Some(1), "light = 1 in the registry");

    setting.revert().expect("revert");
    assert_eq!(RegistryStore.get().unwrap(), original, "revert must restore the exact original");
    assert!(!setting.can_revert());

    let _ = std::fs::remove_dir_all(dir);
}
