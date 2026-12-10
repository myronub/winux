use crate::CoreError;

/// One numeric (DWORD) setting that may be absent.
///
/// On Windows this is a registry value; in tests it is a plain variable.
/// Having a trait lets us test the backup/revert logic without touching a real registry.
pub trait SettingStore {
    /// `Ok(None)` means "the value does not exist" - which is different from 0!
    fn get(&self) -> Result<Option<u32>, CoreError>;
    fn set(&mut self, value: u32) -> Result<(), CoreError>;
    /// Removing a value that is already absent must succeed.
    fn delete(&mut self) -> Result<(), CoreError>;
}

/// A fake store living only in memory. Used by tests, and on non-Windows systems.
#[derive(Debug, Default)]
pub struct InMemoryStore {
    pub value: Option<u32>,
}

impl InMemoryStore {
    pub fn new(value: Option<u32>) -> Self {
        Self { value }
    }
}

impl SettingStore for InMemoryStore {
    fn get(&self) -> Result<Option<u32>, CoreError> {
        Ok(self.value)
    }
    fn set(&mut self, value: u32) -> Result<(), CoreError> {
        self.value = Some(value);
        Ok(())
    }
    fn delete(&mut self) -> Result<(), CoreError> {
        self.value = None;
        Ok(())
    }
}
