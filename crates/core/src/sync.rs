//! Runs of the sync engine. It works the same way from the app and from a background worker.

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    Result,
    files::Files,
    model::{SyncTrigger, Timestamp},
    outbox,
    provider::{MailProvider, Synced},
    storage::Database,
};

pub fn now() -> Timestamp {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Sends all local changes that are due.
pub async fn push(
    database: &Database,
    files: &Files,
    provider: &dyn MailProvider,
    account_id: i64,
) -> Result<bool> {
    let mut any = false;
    while let Some(operation) = database.take_operation(account_id, now())? {
        any = true;
        outbox::perform(database, files, provider, account_id, &operation, now()).await?;
    }
    Ok(any)
}

/// Syncs the given accounts once and records the run.
///
/// One failing account does not stop the others. Returns the number of new messages, or the first
/// error after every account was tried.
pub async fn sync_once(
    database: &Database,
    files: &Files,
    accounts: &[(i64, Arc<dyn MailProvider>)],
    trigger: SyncTrigger,
    ui_started: bool,
) -> Result<i64> {
    let run = database.start_sync_run(trigger, ui_started, now())?;
    let mut added = 0;
    let mut first_error = None;
    for (account_id, provider) in accounts {
        match sync_account(database, files, *account_id, provider.as_ref()).await {
            Ok(synced) => added += synced.added as i64,
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    let error = first_error.as_ref().map(ToString::to_string);
    database.finish_sync_run(run, now(), added, error.as_deref())?;
    first_error.map_or(Ok(added), Err)
}

async fn sync_account(
    database: &Database,
    files: &Files,
    account_id: i64,
    provider: &dyn MailProvider,
) -> Result<Synced> {
    push(database, files, provider, account_id).await?;
    provider.sync(database, account_id, &|| {}).await
}
