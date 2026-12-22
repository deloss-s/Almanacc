//! Which database is in use. Demo data lives in its own file and never mixes with real mail.

use std::path::Path;

use almanacc_core::{Result, model::SyncTrigger, storage::Database};

use crate::{demo, sync_all};

const DEMO_MODE: &str = "demo_mode";
const UI_STATE: &str = "ui_state";

pub struct Profile {
    main: Database,
    demo: Database,
}

impl Profile {
    /// Opens the databases in `directory`, which must exist.
    pub fn open(directory: &Path) -> Result<Self> {
        let profile = Self {
            main: Database::open(&directory.join("almanacc.sqlite"))?,
            demo: Database::open(&directory.join("demo.sqlite"))?,
        };
        if profile.demo_mode()? {
            demo::prepare(&profile.demo)?;
        }
        Ok(profile)
    }

    pub fn demo_mode(&self) -> Result<bool> {
        Ok(self.main.setting(DEMO_MODE)?.as_deref() == Some("true"))
    }

    pub fn set_demo_mode(&self, enabled: bool) -> Result<()> {
        if enabled {
            demo::prepare(&self.demo)?;
        }
        self.main
            .set_setting(DEMO_MODE, if enabled { "true" } else { "false" })
    }

    /// Appearance and layout as the UI saved them. They are shared by real and demo data.
    pub fn ui_state(&self) -> Result<Option<String>> {
        self.main.setting(UI_STATE)
    }

    pub fn set_ui_state(&self, state: &str) -> Result<()> {
        self.main.set_setting(UI_STATE, state)
    }

    pub fn active(&self) -> Result<&Database> {
        Ok(if self.demo_mode()? {
            &self.demo
        } else {
            &self.main
        })
    }

    pub async fn sync(&self, trigger: SyncTrigger, ui_started: bool) -> Result<i64> {
        sync_all(self.active()?, trigger, ui_started).await
    }
}
