use crate::{CoreError, SettingStore};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What the Windows setting looked like BEFORE Winux first touched it.
/// `Absent` and `Dword(1)` are different on purpose: to undo properly we must
/// delete the value in one case and restore it in the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backup {
    Absent,
    Dword(u32),
}

/// Light or dark, as Windows apps see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsTheme {
    Light,
    Dark,
}

/// The "Windows apps use dark mode" setting (registry value `AppsUseLightTheme`:
/// 0 = dark, 1 = light, missing = light). It is per-user and needs no admin rights.
pub struct WindowsAppTheme<S: SettingStore> {
    store: S,
    backup_path: PathBuf,
    /// Called after a successful change so Windows can tell open apps. A no-op in tests.
    notify: Box<dyn Fn()>,
}

impl<S: SettingStore> WindowsAppTheme<S> {
    pub fn new(store: S, backup_path: PathBuf, notify: Box<dyn Fn()>) -> Self {
        Self { store, backup_path, notify }
    }

    /// What Windows apps are using right now.
    pub fn current(&self) -> Result<AppsTheme, CoreError> {
        Ok(match self.store.get()? {
            Some(0) => AppsTheme::Dark,
            _ => AppsTheme::Light, // 1, missing, or anything unexpected = light
        })
    }

    /// True if we have a backup, i.e. Winux changed this setting and it can be restored.
    pub fn can_revert(&self) -> bool {
        self.backup_path.exists()
    }

    pub fn apply(&mut self, theme: AppsTheme) -> Result<(), CoreError> {
        // 1. Save the original value FIRST, and only if we have not already.
        //    If saving fails we stop here and change nothing.
        if !self.backup_path.exists() {
            let original = match self.store.get()? {
                None => Backup::Absent,
                Some(n) => Backup::Dword(n),
            };
            self.write_backup(original)?;
        }
        // 2. Now it is safe to change the setting.
        let value = if theme == AppsTheme::Dark { 0 } else { 1 };
        self.store.set(value)?;
        (self.notify)();
        Ok(())
    }

    /// Put the setting back exactly as it was before Winux. No backup = nothing to undo.
    pub fn revert(&mut self) -> Result<(), CoreError> {
        if !self.backup_path.exists() {
            return Ok(());
        }
        match self.read_backup()? {
            Backup::Absent => self.store.delete()?,
            Backup::Dword(n) => self.store.set(n)?,
        }
        std::fs::remove_file(&self.backup_path).map_err(|e| CoreError::Backup(e.to_string()))?;
        (self.notify)();
        Ok(())
    }

    fn write_backup(&self, b: Backup) -> Result<(), CoreError> {
        if let Some(dir) = self.backup_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| CoreError::Backup(e.to_string()))?;
        }
        let json = serde_json::to_string(&b).map_err(|e| CoreError::Backup(e.to_string()))?;
        std::fs::write(&self.backup_path, json).map_err(|e| CoreError::Backup(e.to_string()))
    }

    fn read_backup(&self) -> Result<Backup, CoreError> {
        let text = std::fs::read_to_string(&self.backup_path)
            .map_err(|e| CoreError::Backup(e.to_string()))?;
        serde_json::from_str(&text)
            .map_err(|e| CoreError::Backup(format!("backup file is damaged ({e})")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InMemoryStore;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A fresh backup path per test so tests don't interfere when run in parallel.
    fn temp_backup() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("winux-test-{}-{n}", std::process::id())).join("backup.json")
    }

    fn setting(initial: Option<u32>) -> WindowsAppTheme<InMemoryStore> {
        WindowsAppTheme::new(InMemoryStore::new(initial), temp_backup(), Box::new(|| {}))
    }

    #[test]
    fn absent_means_light() {
        assert_eq!(setting(None).current().unwrap(), AppsTheme::Light);
    }

    #[test]
    fn apply_dark_when_absent_then_revert_deletes_value() {
        let mut s = setting(None);
        s.apply(AppsTheme::Dark).unwrap();
        assert_eq!(s.store.value, Some(0));
        assert_eq!(s.current().unwrap(), AppsTheme::Dark);
        assert_eq!(s.read_backup().unwrap(), Backup::Absent);
        s.revert().unwrap();
        assert_eq!(s.store.value, None);
        assert!(!s.can_revert());
    }

    #[test]
    fn apply_when_value_is_1_then_revert_restores_1() {
        let mut s = setting(Some(1));
        s.apply(AppsTheme::Dark).unwrap();
        assert_eq!(s.read_backup().unwrap(), Backup::Dword(1));
        s.revert().unwrap();
        assert_eq!(s.store.value, Some(1));
    }

    #[test]
    fn second_apply_keeps_the_original_backup() {
        let mut s = setting(Some(1));
        s.apply(AppsTheme::Dark).unwrap();
        s.apply(AppsTheme::Light).unwrap();
        s.apply(AppsTheme::Dark).unwrap(); // value is now 0, but the backup must still say 1
        assert_eq!(s.read_backup().unwrap(), Backup::Dword(1));
        s.revert().unwrap();
        assert_eq!(s.store.value, Some(1));
    }

    #[test]
    fn revert_without_backup_does_nothing() {
        let mut s = setting(Some(0));
        s.revert().unwrap();
        assert_eq!(s.store.value, Some(0));
    }

    #[test]
    fn corrupt_backup_gives_clear_error_and_changes_nothing() {
        let mut s = setting(Some(0));
        std::fs::create_dir_all(s.backup_path.parent().unwrap()).unwrap();
        std::fs::write(&s.backup_path, "not json").unwrap();
        let err = s.revert().unwrap_err().to_string();
        assert!(err.contains("damaged"), "{err}");
        assert_eq!(s.store.value, Some(0));
    }

    #[test]
    fn backup_json_round_trips() {
        for b in [Backup::Absent, Backup::Dword(0), Backup::Dword(1)] {
            let back: Backup = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
            assert_eq!(b, back);
        }
    }

    #[test]
    fn notify_is_called_on_apply_and_revert() {
        use std::rc::Rc;
        use std::cell::Cell;
        let calls = Rc::new(Cell::new(0));
        let c = calls.clone();
        let mut s = WindowsAppTheme::new(InMemoryStore::new(None), temp_backup(), Box::new(move || c.set(c.get() + 1)));
        s.apply(AppsTheme::Dark).unwrap();
        s.revert().unwrap();
        assert_eq!(calls.get(), 2);
    }
}
