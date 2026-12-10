use std::{fmt, path::PathBuf};

#[derive(Debug)]
pub enum WallpaperError { Unsupported, Io(std::io::Error), Windows(String) }
impl fmt::Display for WallpaperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { match self { Self::Unsupported => write!(f, "wallpaper changes are available on Windows"), Self::Io(e) => write!(f, "wallpaper recovery file: {e}"), Self::Windows(e) => write!(f, "Windows wallpaper change failed: {e}") } }
}
impl std::error::Error for WallpaperError {}

/// Changes the current user's wallpaper and records the previous path once for recovery.
pub struct Wallpaper { backup: PathBuf }
impl Wallpaper {
    pub fn new(backup: PathBuf) -> Self { Self { backup } }
    pub fn apply(&self, path: &str) -> Result<(), WallpaperError> {
        let candidate = PathBuf::from(path.trim());
        if !candidate.is_file() { return Err(WallpaperError::Io(std::io::Error::new(std::io::ErrorKind::NotFound, "choose an existing image file"))); }
        #[cfg(not(windows))] { let _ = candidate; return Err(WallpaperError::Unsupported); }
        #[cfg(windows)] {
            if !self.backup.exists() {
                let old = read_wallpaper().unwrap_or_default();
                if let Some(parent) = self.backup.parent() { std::fs::create_dir_all(parent).map_err(WallpaperError::Io)?; }
                std::fs::write(&self.backup, old).map_err(WallpaperError::Io)?;
            }
            set_wallpaper(&candidate.to_string_lossy())
        }
    }
    pub fn revert(&self) -> Result<(), WallpaperError> {
        if !self.backup.exists() { return Ok(()); }
        #[cfg(not(windows))] { Err(WallpaperError::Unsupported) }
        #[cfg(windows)] { let old = std::fs::read_to_string(&self.backup).map_err(WallpaperError::Io)?; set_wallpaper(&old)?; std::fs::remove_file(&self.backup).map_err(WallpaperError::Io) }
    }
    pub fn can_revert(&self) -> bool { self.backup.exists() }
}

#[cfg(windows)]
fn read_wallpaper() -> Result<String, WallpaperError> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
    let mut buffer = vec![0u16; 32768];
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buffer.len() as u32, buffer.as_mut_ptr().cast(), 0) };
    if ok == 0 { return Err(WallpaperError::Windows("could not read current wallpaper".into())); }
    Ok(String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())]))
}
#[cfg(windows)]
fn set_wallpaper(path: &str) -> Result<(), WallpaperError> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW};
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let ok = unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, wide.as_ptr().cast(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
    if ok == 0 { Err(WallpaperError::Windows("Windows rejected the wallpaper path".into())) } else { Ok(()) }
}
