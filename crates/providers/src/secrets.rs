//! Passwords. They are kept only in the secret storage of the system.

use std::{collections::HashMap, sync::Mutex};

use almanacc_core::{Error, Result};

pub trait Secrets: Send + Sync {
    /// Whether accounts with a password can be used on this device.
    fn available(&self) -> bool;
    fn get(&self, account_id: i64) -> Result<Option<String>>;
    fn set(&self, account_id: i64, secret: &str) -> Result<()>;
    fn delete(&self, account_id: i64) -> Result<()>;
}

/// macOS Keychain or Windows Credential Manager.
#[cfg(not(target_os = "android"))]
pub struct SystemSecrets;

#[cfg(not(target_os = "android"))]
impl SystemSecrets {
    const SERVICE: &str = "io.github.deloss-s.almanacc";

    fn entry(account_id: i64) -> Result<keyring::Entry> {
        keyring::Entry::new(Self::SERVICE, &format!("account-{account_id}")).map_err(failure)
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

    fn get(&self, account_id: i64) -> Result<Option<String>> {
        match Self::entry(account_id)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(failure(error)),
        }
    }

    fn set(&self, account_id: i64, secret: &str) -> Result<()> {
        Self::entry(account_id)?
            .set_password(secret)
            .map_err(failure)
    }

    fn delete(&self, account_id: i64) -> Result<()> {
        match Self::entry(account_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }
}

/// For systems without a supported storage. Nothing is ever kept.
pub struct NoSecrets;

impl Secrets for NoSecrets {
    fn available(&self) -> bool {
        false
    }

    fn get(&self, _account_id: i64) -> Result<Option<String>> {
        Ok(None)
    }

    fn set(&self, _account_id: i64, _secret: &str) -> Result<()> {
        Err(Error::Invalid("passwords cannot be stored on this device"))
    }

    fn delete(&self, _account_id: i64) -> Result<()> {
        Ok(())
    }
}

/// For tests.
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<i64, String>>);

impl Secrets for MemorySecrets {
    fn available(&self) -> bool {
        true
    }

    fn get(&self, account_id: i64) -> Result<Option<String>> {
        Ok(self.0.lock().expect("no panics").get(&account_id).cloned())
    }

    fn set(&self, account_id: i64, secret: &str) -> Result<()> {
        let mut secrets = self.0.lock().expect("no panics");
        secrets.insert(account_id, secret.to_owned());
        Ok(())
    }

    fn delete(&self, account_id: i64) -> Result<()> {
        self.0.lock().expect("no panics").remove(&account_id);
        Ok(())
    }
}
