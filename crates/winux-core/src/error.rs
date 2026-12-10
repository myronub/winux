use std::fmt;

/// Everything that can go wrong in the core. The UI shows `to_string()` to the user,
/// so messages are written in plain language.
#[derive(Debug)]
pub enum CoreError {
    /// Reading or writing the Windows setting failed.
    Store(String),
    /// Reading or writing the backup file failed.
    Backup(String),
    /// Reading or writing the active portable profile failed.
    Profile(String),
    /// This setting only exists on Windows.
    Unsupported,
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Store(m) => write!(f, "Could not access the Windows setting: {m}"),
            CoreError::Backup(m) => write!(f, "Backup problem (nothing was changed): {m}"),
            CoreError::Profile(m) => write!(f, "Profile problem: {m}"),
            CoreError::Unsupported => write!(f, "This setting is only available on Windows."),
        }
    }
}

impl std::error::Error for CoreError {}
