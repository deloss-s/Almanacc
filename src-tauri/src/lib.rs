//! The Tauri application: windows, commands and platform glue.

#[cfg(target_os = "android")]
mod android;
#[cfg(not(feature = "mail-probe"))]
mod app;
#[cfg(not(feature = "mail-probe"))]
mod attachments;
#[cfg(not(feature = "mail-probe"))]
mod commands;
#[cfg(all(desktop, not(feature = "mail-probe")))]
mod desktop;
mod mail_frame;
#[cfg(feature = "mail-probe")]
mod probe;

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether this process has started the UI. Background workers run without it.
static UI_STARTED: AtomicBool = AtomicBool::new(false);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    UI_STARTED.store(true, Ordering::Relaxed);
    #[cfg(not(feature = "mail-probe"))]
    app::run();
    #[cfg(feature = "mail-probe")]
    probe::run();
}
