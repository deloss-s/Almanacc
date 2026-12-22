//! Domain model, storage, sync engine and HTML sanitizing.
//!
//! This crate knows nothing about Tauri, so that background workers can use it without a UI.

pub mod calendar;
pub mod contacts;
pub mod error;
pub mod files;
pub mod mime;
pub mod model;
pub mod outbox;
pub mod provider;
pub mod query;
pub mod sanitize;
pub mod storage;
pub mod sync;
pub mod tasks;

pub use error::{Error, Result};

/// Display name of the app. The UI reads it from here; do not repeat it elsewhere in code.
pub const APP_NAME: &str = "Almanacc";

/// 32 random hexadecimal digits.
pub fn random_id() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
