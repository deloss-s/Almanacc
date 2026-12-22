//! Passwords. They are kept only in the secret storage of the system.

use std::{collections::HashMap, sync::Mutex};

use almanacc_core::{Error, Result};

/// The name of the password, or token, of an account.
pub fn of_account(id: i64) -> String {
    format!("account-{id}")
}

pub trait Secrets: Send + Sync {
    /// Whether accounts with a password can be used on this device.
    fn available(&self) -> bool;
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, secret: &str) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
}

/// macOS Keychain or Windows Credential Manager.
#[cfg(not(target_os = "android"))]
pub struct SystemSecrets {
    /// Under which all entries are listed.
    service: String,
}

#[cfg(not(target_os = "android"))]
impl SystemSecrets {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, name).map_err(failure)
    }
}

#[cfg(not(target_os = "android"))]
fn failure(error: keyring::Error) -> Error {
    Error::Provider(format!("the system's password storage: {error}"))
}

#[cfg(not(target_os = "android"))]
impl Secrets for SystemSecrets {
    fn available(&self) -> bool {
        cfg!(any(target_os = "macos", windows))
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        match self.entry(name)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(failure(error)),
        }
    }

    fn set(&self, name: &str, secret: &str) -> Result<()> {
        self.entry(name)?.set_password(secret).map_err(failure)
    }

    fn delete(&self, name: &str) -> Result<()> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }
}

/// For Linux, which is only used to test the app. Nothing is ever kept.
pub struct NoSecrets;

impl Secrets for NoSecrets {
    fn available(&self) -> bool {
        false
    }

    fn get(&self, _name: &str) -> Result<Option<String>> {
        Ok(None)
    }

    fn set(&self, _name: &str, _secret: &str) -> Result<()> {
        Err(Error::Invalid("passwords cannot be stored on this device"))
    }

    fn delete(&self, _name: &str) -> Result<()> {
        Ok(())
    }
}

/// For tests.
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl Secrets for MemorySecrets {
    fn available(&self) -> bool {
        true
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.0.lock().expect("no panics").get(name).cloned())
    }

    fn set(&self, name: &str, secret: &str) -> Result<()> {
        let mut secrets = self.0.lock().expect("no panics");
        secrets.insert(name.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<()> {
        self.0.lock().expect("no panics").remove(name);
        Ok(())
    }
}
