//! Which database is in use. Demo data lives in its own file and never mixes with real mail.

use std::path::Path;

use almanacc_core::{Result, model::SyncTrigger, storage::Database};

use crate::{demo, sync_all};

const DEMO_MODE: &str = "demo_mode";

pub struct Profile {
    main: Database,
    demo: Database,
}

impl Profile {
    /// Opens the databases in `directory`, which must exist.
    pub fn open(directory: &Path) -> Result<Self> {
        Ok(Self {
            main: Database::open(&directory.join("almanacc.sqlite"))?,
            demo: Database::open(&directory.join("demo.sqlite"))?,
        })
    }

    pub fn demo_mode(&self) -> Result<bool> {
        Ok(self.main.setting(DEMO_MODE)?.as_deref() == Some("true"))
    }

    pub fn set_demo_mode(&self, enabled: bool) -> Result<()> {
        if enabled {
            demo::add_accounts(&self.demo)?;
        }
        self.main
            .set_setting(DEMO_MODE, if enabled { "true" } else { "false" })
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
