//! Where the OpenAI API key lives: the operating system's credential store (Windows Credential
//! Manager, macOS Keychain, Linux keyutils). It never goes into the database or the web UI.

use std::sync::Mutex;

use tudoli_core::{Error, Result};

pub trait SecretStore: Send + Sync {
    fn get(&self) -> Result<Option<String>>;
    fn set(&self, secret: &str) -> Result<()>;
    fn delete(&self) -> Result<()>;
}

fn store_err(e: impl std::fmt::Display) -> Error {
    Error::validation(format!("system keychain error: {e}"))
}

/// OS credential store.
pub struct KeyringStore {
    service: String,
    user: String,
}

impl KeyringStore {
    pub fn new() -> Self {
        KeyringStore {
            service: "dev.tudoli.app".into(),
            user: "openai-api-key".into(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, &self.user).map_err(store_err)
    }
}

impl Default for KeyringStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for KeyringStore {
    fn get(&self) -> Result<Option<String>> {
        match self.entry()?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(store_err(e)),
        }
    }

    fn set(&self, secret: &str) -> Result<()> {
        self.entry()?.set_password(secret).map_err(store_err)
    }

    fn delete(&self) -> Result<()> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(store_err(e)),
        }
    }
}

/// In-memory store for tests, headless machines without a keychain and the browser dev bridge.
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(secret: &str) -> Self {
        MemoryStore(Mutex::new(Some(secret.to_string())))
    }
}

impl SecretStore for MemoryStore {
    fn get(&self) -> Result<Option<String>> {
        Ok(self.0.lock().expect("poisoned").clone())
    }

    fn set(&self, secret: &str) -> Result<()> {
        *self.0.lock().expect("poisoned") = Some(secret.to_string());
        Ok(())
    }

    fn delete(&self) -> Result<()> {
        *self.0.lock().expect("poisoned") = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let s = MemoryStore::new();
        assert_eq!(s.get().unwrap(), None);
        s.set("sk-test").unwrap();
        assert_eq!(s.get().unwrap().as_deref(), Some("sk-test"));
        s.delete().unwrap();
        assert_eq!(s.get().unwrap(), None);
    }
}
