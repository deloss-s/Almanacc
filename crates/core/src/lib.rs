//! Domain model, storage, sync engine and HTML sanitizing.
//!
//! This crate knows nothing about Tauri, so that background workers can use it without a UI.

pub mod error;
pub mod model;
pub mod provider;
pub mod sanitize;
pub mod storage;
pub mod sync;

pub use error::{Error, Result};

/// Display name of the app. The UI reads it from here; do not repeat it elsewhere in code.
pub const APP_NAME: &str = "Almanacc";
