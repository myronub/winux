//! Portable Winux rice profiles.
//!
//! A profile is a normal directory ending in `.winux` whose `rice.toml` file is
//! intentionally pleasant to edit by hand. The GUI reads this same file before
//! showing a profile and writes it atomically, so it never maintains a second,
//! competing configuration format.

use crate::atomic_file;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

pub const PROFILE_SCHEMA_VERSION: u32 = 1;
pub const PROFILE_FILE_NAME: &str = "rice.toml";

#[derive(Debug)]
pub enum ProfileError {
    Io(std::io::Error),
    Parse(toml::de::Error),
    Encode(toml::ser::Error),
    UnsupportedSchema(u32),
    UnsafeProfilePath(PathBuf),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "could not read or write the profile: {e}"),
            Self::Parse(e) => write!(f, "rice.toml is not valid: {e}"),
            Self::Encode(e) => write!(f, "could not prepare rice.toml: {e}"),
            Self::UnsupportedSchema(v) => write!(f, "this profile needs Winux schema version {v}"),
            Self::UnsafeProfilePath(path) => {
                write!(f, "profile folders must end in .winux: {}", path.display())
            }
        }
    }
}
impl std::error::Error for ProfileError {}
impl From<std::io::Error> for ProfileError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiceProfile {
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub taskbar: TaskbarConfig,
    #[serde(default)]
    pub widgets: Vec<WidgetConfig>,
    #[serde(default)]
    pub window_manager: WindowManagerConfig,
}

impl RiceProfile {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            name: name.into(),
            description: String::new(),
            appearance: Appearance::default(),
            taskbar: TaskbarConfig::default(),
            widgets: Vec::new(),
            window_manager: WindowManagerConfig::default(),
        }
    }

    fn validate(&self) -> Result<(), ProfileError> {
        if self.schema_version > PROFILE_SCHEMA_VERSION {
            Err(ProfileError::UnsupportedSchema(self.schema_version))
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default)]
    pub wallpaper: Option<String>,
}
fn default_mode() -> String {
    "system".into()
}
fn default_accent() -> String {
    "#4cc2ff".into()
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            accent: default_accent(),
            wallpaper: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskbarConfig {
    #[serde(default)]
    pub auto_hide: bool,
    #[serde(default = "default_taskbar_alignment")]
    pub alignment: String,
}
fn default_taskbar_alignment() -> String {
    "center".into()
}
impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            auto_hide: false,
            alignment: default_taskbar_alignment(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetConfig {
    pub id: String,
    #[serde(default = "enabled")]
    pub enabled: bool,
}
fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowManagerConfig {
    #[serde(default = "enabled")]
    pub style_titlebars: bool,
    #[serde(default)]
    pub animate_tiling: bool,
    #[serde(default)]
    pub rules: Vec<WindowRuleConfig>,
}

impl Default for WindowManagerConfig {
    fn default() -> Self {
        Self {
            style_titlebars: true,
            animate_tiling: false,
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRuleConfig {
    #[serde(default = "default_match_field")]
    pub match_field: String,
    pub pattern: String,
    #[serde(default)]
    pub float: bool,
    #[serde(default)]
    pub borderless: bool,
}

fn default_match_field() -> String {
    "class".into()
}

/// Owns one profile directory. `load` always rereads disk, which is the basis
/// for direct edits appearing in the GUI on its next refresh.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    root: PathBuf,
}

impl ProfileStore {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, ProfileError> {
        let root = root.into();
        if root.extension().and_then(|v| v.to_str()) != Some("winux") {
            return Err(ProfileError::UnsafeProfilePath(root));
        }
        Ok(Self { root })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn profile_file(&self) -> PathBuf {
        self.root.join(PROFILE_FILE_NAME)
    }
    pub fn load(&self) -> Result<RiceProfile, ProfileError> {
        let profile: RiceProfile = toml::from_str(&std::fs::read_to_string(self.profile_file())?)
            .map_err(ProfileError::Parse)?;
        profile.validate()?;
        Ok(profile)
    }
    /// Writes a complete replacement atomically, so a crash cannot leave a
    /// half-written profile behind.
    pub fn save(&self, profile: &RiceProfile) -> Result<(), ProfileError> {
        profile.validate()?;
        let text = toml::to_string_pretty(profile).map_err(ProfileError::Encode)?;
        let target = self.profile_file();
        atomic_file::write(&target, text.as_bytes()).map_err(ProfileError::Io)
    }
    pub fn initialize(&self, name: impl Into<String>) -> Result<RiceProfile, ProfileError> {
        let profile = RiceProfile::new(name);
        self.save(&profile)?;
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store(label: &str) -> ProfileStore {
        ProfileStore::open(
            std::env::temp_dir()
                .join(format!("winux-profile-{label}-{}", std::process::id()))
                .join("test.winux"),
        )
        .unwrap()
    }
    #[test]
    fn profile_round_trips_through_the_hand_editable_file() {
        let store = store("round-trip");
        let mut p = RiceProfile::new("Midnight");
        p.taskbar.auto_hide = true;
        p.widgets.push(WidgetConfig {
            id: "clock".into(),
            enabled: true,
        });
        store.save(&p).unwrap();
        assert_eq!(store.load().unwrap(), p);
        let _ = std::fs::remove_dir_all(store.root());
    }
    #[test]
    fn edited_file_is_reloaded_instead_of_using_a_cache() {
        let store = store("edit");
        store.initialize("Before").unwrap();
        std::fs::write(store.profile_file(), "schema_version = 1\nname = 'After'\n").unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.name, "After");
        assert_eq!(loaded.window_manager, WindowManagerConfig::default());
        let _ = std::fs::remove_dir_all(store.root());
    }
    #[test]
    fn future_schema_is_rejected_without_guessing() {
        let store = store("future");
        std::fs::create_dir_all(store.root()).unwrap();
        std::fs::write(
            store.profile_file(),
            "schema_version = 99\nname = 'Future'\n",
        )
        .unwrap();
        assert!(matches!(
            store.load(),
            Err(ProfileError::UnsupportedSchema(99))
        ));
        let _ = std::fs::remove_dir_all(store.root());
    }
    #[test]
    fn profiles_must_be_explicitly_named_winux() {
        assert!(matches!(
            ProfileStore::open("ordinary-folder"),
            Err(ProfileError::UnsafeProfilePath(_))
        ));
    }
}
