//! Taskbar auto-hide ("Automatically hide the taskbar" in Windows Settings).
//!
//! Same safety pattern as the dark-mode setting: remember the original state in a backup file
//! BEFORE the first change, and let the user restore it exactly.

use crate::CoreError;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Reads and writes whether the taskbar auto-hides. On Windows this talks to the shell;
/// in tests it is a plain variable.
pub trait TaskbarStore {
    fn auto_hide(&self) -> Result<bool, CoreError>;
    fn set_auto_hide(&mut self, hide: bool) -> Result<(), CoreError>;
}

#[derive(Debug, Default)]
pub struct InMemoryTaskbar {
    pub hidden: bool,
}

impl TaskbarStore for InMemoryTaskbar {
    fn auto_hide(&self) -> Result<bool, CoreError> {
        Ok(self.hidden)
    }
    fn set_auto_hide(&mut self, hide: bool) -> Result<(), CoreError> {
        self.hidden = hide;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TaskbarBackup {
    was_auto_hide: bool,
}

pub struct TaskbarAutoHide<S: TaskbarStore> {
    store: S,
    backup_path: PathBuf,
}

impl<S: TaskbarStore> TaskbarAutoHide<S> {
    pub fn new(store: S, backup_path: PathBuf) -> Self {
        Self { store, backup_path }
    }

    pub fn current(&self) -> Result<bool, CoreError> {
        self.store.auto_hide()
    }

    pub fn can_revert(&self) -> bool {
        self.backup_path.exists()
    }

    pub fn apply(&mut self, hide: bool) -> Result<(), CoreError> {
        // Save the original first, and only once. If saving fails, change nothing.
        if !self.backup_path.exists() {
            let original = TaskbarBackup { was_auto_hide: self.store.auto_hide()? };
            if let Some(dir) = self.backup_path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| CoreError::Backup(e.to_string()))?;
            }
            let json = serde_json::to_string(&original).map_err(|e| CoreError::Backup(e.to_string()))?;
            std::fs::write(&self.backup_path, json).map_err(|e| CoreError::Backup(e.to_string()))?;
        }
        self.store.set_auto_hide(hide)
    }

    pub fn revert(&mut self) -> Result<(), CoreError> {
        if !self.backup_path.exists() {
            return Ok(());
        }
        let text = std::fs::read_to_string(&self.backup_path).map_err(|e| CoreError::Backup(e.to_string()))?;
        let b: TaskbarBackup = serde_json::from_str(&text)
            .map_err(|e| CoreError::Backup(format!("backup file is damaged ({e})")))?;
        self.store.set_auto_hide(b.was_auto_hide)?;
        std::fs::remove_file(&self.backup_path).map_err(|e| CoreError::Backup(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);

    fn make(initial: bool) -> TaskbarAutoHide<InMemoryTaskbar> {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("winux-tb-{}-{n}", std::process::id())).join("b.json");
        TaskbarAutoHide::new(InMemoryTaskbar { hidden: initial }, path)
    }

    #[test]
    fn apply_then_revert_restores_original_off() {
        let mut t = make(false);
        t.apply(true).unwrap();
        assert!(t.current().unwrap());
        assert!(t.can_revert());
        t.revert().unwrap();
        assert!(!t.current().unwrap());
        assert!(!t.can_revert());
    }

    #[test]
    fn apply_then_revert_restores_original_on() {
        let mut t = make(true);
        t.apply(false).unwrap();
        t.apply(true).unwrap();
        t.apply(false).unwrap();
        t.revert().unwrap(); // original was ON, even after several changes
        assert!(t.current().unwrap());
    }

    #[test]
    fn revert_without_backup_does_nothing() {
        let mut t = make(true);
        t.revert().unwrap();
        assert!(t.current().unwrap());
    }

    #[test]
    fn corrupt_backup_errors_and_changes_nothing() {
        let mut t = make(false);
        std::fs::create_dir_all(t.backup_path.parent().unwrap()).unwrap();
        std::fs::write(&t.backup_path, "oops").unwrap();
        assert!(t.revert().unwrap_err().to_string().contains("damaged"));
        assert!(!t.current().unwrap());
    }
}
