//! Provider implementations. Real providers arrive with milestones 2 to 5.

pub mod demo;
pub mod profile;

use almanacc_core::{Result, model::SyncTrigger, provider::MailProvider, storage::Database, sync};

/// Creates the provider for an account kind, or `None` when this version does not support it.
pub fn mail_provider(kind: &str, address: &str) -> Option<Box<dyn MailProvider>> {
    match kind {
        demo::KIND => Some(Box::new(demo::DemoMail::new(address))),
        _ => None,
    }
}

/// Syncs every account in the database. The app and background workers both call this.
pub async fn sync_all(database: &Database, trigger: SyncTrigger, ui_started: bool) -> Result<i64> {
    let providers: Vec<_> = database
        .accounts()?
        .into_iter()
        .filter_map(|account| Some((account.id, mail_provider(&account.kind, &account.address)?)))
        .collect();
    sync::sync_mail(database, &providers, trigger, ui_started).await
}
