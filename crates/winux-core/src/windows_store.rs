//! Real Windows registry access. Only compiled on Windows.
//! UNVERIFIED on a real Windows machine as of 2026-12-07 (written on a Mac).

use crate::{CoreError, SettingStore};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

const KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const VALUE_NAME: &str = "AppsUseLightTheme";

/// HKCU\...\Personalize\AppsUseLightTheme. HKCU = current user only, no admin needed.
pub struct RegistryStore;

impl SettingStore for RegistryStore {
    fn get(&self) -> Result<Option<u32>, CoreError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        // If the whole key is missing, the value is missing too.
        let key = match hkcu.open_subkey_with_flags(KEY_PATH, KEY_READ) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(CoreError::Store(e.to_string())),
        };
        match key.get_value::<u32, _>(VALUE_NAME) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(CoreError::Store(e.to_string())),
        }
    }

    fn set(&mut self, value: u32) -> Result<(), CoreError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(KEY_PATH).map_err(|e| CoreError::Store(e.to_string()))?;
        key.set_value(VALUE_NAME, &value).map_err(|e| CoreError::Store(e.to_string()))
    }

    fn delete(&mut self) -> Result<(), CoreError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = match hkcu.open_subkey_with_flags(KEY_PATH, KEY_SET_VALUE) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(CoreError::Store(e.to_string())),
        };
        match key.delete_value(VALUE_NAME) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CoreError::Store(e.to_string())),
        }
    }
}

/// Tell running apps that the theme changed (same thing Windows Settings does), so they
/// refresh without a logoff. A timeout keeps us from hanging on a frozen app.
pub fn broadcast_theme_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let text: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
    let mut result: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            text.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            &mut result,
        );
    }
}
