//! Which data is in use. Demo data lives in its own files and never mixes with real mail.

use std::{
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

use almanacc_core::{Result, files::Files, storage::Database};
use chrono::NaiveTime;
use serde::{Deserialize, Serialize};

use crate::demo;

/// Android runs the background check in the process of the window, and both open the data. Changing
/// the journal, the migrations and the demo data must not overlap. On a computer the app runs once.
static PREPARING: Mutex<()> = Mutex::new(());

const DEMO_MODE: &str = "demo_mode";
const UI_STATE: &str = "ui_state";
const APP_SETTINGS: &str = "app_settings";

/// Settings that work even while no window is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// About new mail.
    pub notifications: bool,
    /// About events and tasks. Only Android has them so far.
    pub reminders: bool,
    /// `HH:MM`, for what has no time of its own.
    pub remind_at: String,
    /// How long before its time a task rings.
    pub task_minutes: i64,
    pub quiet_hours: bool,
    /// Local time as `HH:MM`.
    pub quiet_from: String,
    pub quiet_to: String,
    /// Closing the window leaves the app in the menu bar or tray.
    pub keep_running: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            notifications: true,
            reminders: true,
            remind_at: "09:00".into(),
            task_minutes: 0,
            quiet_hours: false,
            quiet_from: "22:00".into(),
            quiet_to: "07:00".into(),
            keep_running: true,
        }
    }
}

impl AppSettings {
    /// Whether new mail may be announced at a local time.
    pub fn may_notify(&self, at: NaiveTime) -> bool {
        self.notifications && !self.is_quiet(at)
    }

    pub fn is_quiet(&self, at: NaiveTime) -> bool {
        let time = |text: &str| NaiveTime::parse_from_str(text, "%H:%M").ok();
        let quiet = match (time(&self.quiet_from), time(&self.quiet_to)) {
            (Some(from), Some(to)) if from <= to => from <= at && at < to,
            // Over midnight.
            (Some(from), Some(to)) => at >= from || at < to,
            _ => false,
        };
        self.quiet_hours && quiet
    }
}

/// A database and the files that belong to it.
pub struct Store {
    pub database: Database,
    pub files: Files,
}

pub struct Profile {
    main: Arc<Store>,
    demo: Arc<Store>,
}

impl Profile {
    /// Opens the data in `directory`, which must exist.
    pub fn open(directory: &Path) -> Result<Self> {
        let _turn = PREPARING.lock().unwrap_or_else(PoisonError::into_inner);
        let store = |database: &str, files: &str| -> Result<Arc<Store>> {
            Ok(Arc::new(Store {
                database: Database::open(&directory.join(database))?,
                files: Files::open(&directory.join(files))?,
            }))
        };
        let profile = Self {
            main: store("almanacc.sqlite", "files")?,
            demo: store("demo.sqlite", "demo-files")?,
        };
        if profile.demo_mode()? {
            demo::prepare(&profile.demo.database)?;
        }
        Ok(profile)
    }

    pub fn demo_mode(&self) -> Result<bool> {
        Ok(self.main.database.setting(DEMO_MODE)?.as_deref() == Some("true"))
    }

    pub fn set_demo_mode(&self, enabled: bool) -> Result<()> {
        if enabled {
            let _turn = PREPARING.lock().unwrap_or_else(PoisonError::into_inner);
            demo::prepare(&self.demo.database)?;
        }
        self.main
            .database
            .set_setting(DEMO_MODE, if enabled { "true" } else { "false" })
    }

    /// Appearance and layout as the UI saved them. They are shared by real and demo data.
    pub fn ui_state(&self) -> Result<Option<String>> {
        self.main.database.setting(UI_STATE)
    }

    pub fn set_ui_state(&self, state: &str) -> Result<()> {
        self.main.database.set_setting(UI_STATE, state)
    }

    pub fn app_settings(&self) -> Result<AppSettings> {
        let saved = self.main.database.setting(APP_SETTINGS)?;
        Ok(saved
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    pub fn set_app_settings(&self, settings: &AppSettings) -> Result<()> {
        let json = serde_json::to_string(settings).expect("settings are plain values");
        self.main.database.set_setting(APP_SETTINGS, &json)
    }

    pub fn active(&self) -> Result<&Arc<Store>> {
        Ok(if self.demo_mode()? {
            &self.demo
        } else {
            &self.main
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On Android the window and the background check may start at the same moment.
    #[test]
    fn the_window_and_a_background_check_can_open_the_data_together() {
        for _ in 0..20 {
            let directory = tempfile::tempdir().unwrap();
            let start = std::sync::Barrier::new(4);
            let open = || {
                start.wait();
                let profile = Profile::open(directory.path()).unwrap();
                profile.set_demo_mode(true).unwrap();
                drop(profile);
                Profile::open(directory.path()).unwrap();
            };
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(open);
                }
            });
        }
    }

    #[test]
    fn quiet_hours_can_span_midnight() {
        let at = |hour| NaiveTime::from_hms_opt(hour, 30, 0).unwrap();
        let mut settings = AppSettings {
            quiet_hours: true,
            ..AppSettings::default()
        };
        assert!(!settings.may_notify(at(23)) && !settings.may_notify(at(6)));
        assert!(settings.may_notify(at(7)) && settings.may_notify(at(21)));
        settings.quiet_from = "12:00".into();
        settings.quiet_to = "13:00".into();
        assert!(!settings.may_notify(at(12)) && settings.may_notify(at(23)));
        settings.quiet_hours = false;
        assert!(settings.may_notify(at(12)));
        settings.notifications = false;
        assert!(!settings.may_notify(at(9)));
    }
}
