//! Runs of the sync engine. It works the same way from the app and from a background worker.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    Result, calendar, contacts,
    files::Files,
    model::{SyncTrigger, Timestamp},
    outbox,
    provider::{MailProvider, Services, Synced},
    storage::Database,
    tasks,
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

/// Syncs the given accounts once and records the run. `tell` learns of new messages at once, so that
/// a later account that fails or hangs cannot hold them back.
///
/// One failing account does not stop the others. Returns the number of new messages, or the first
/// error after every account was tried.
pub async fn sync_once(
    database: &Database,
    files: &Files,
    accounts: &[(i64, Services)],
    trigger: SyncTrigger,
    ui_started: bool,
    tell: &(dyn Fn(&[i64]) + Sync),
) -> Result<i64> {
    let run = database.start_sync_run(trigger, ui_started, now())?;
    let mut added = 0;
    let mut first_error = None;
    for (account_id, services) in accounts {
        if let Some(mail) = &services.mail {
            match sync_mail(database, files, *account_id, mail.as_ref()).await {
                Ok(synced) => {
                    added += synced.added as i64;
                    tell(&synced.new);
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if let Some(provider) = &services.calendar {
            let result = match calendar::push(database, provider.as_ref(), *account_id, now()).await
            {
                Ok(_) => provider.sync(database, *account_id).await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        if let Some(provider) = &services.tasks {
            let result = match tasks::push(database, provider.as_ref(), *account_id, now()).await {
                Ok(_) => provider.sync(database, *account_id).await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        if let Some(provider) = &services.contacts {
            let result = match contacts::push(database, provider.as_ref(), *account_id, now()).await
            {
                Ok(_) => provider.sync(database, *account_id).await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
    }
    let error = first_error.as_ref().map(ToString::to_string);
    database.finish_sync_run(run, now(), added, error.as_deref())?;
    first_error.map_or(Ok(added), Err)
}

async fn sync_mail(
    database: &Database,
    files: &Files,
    account_id: i64,
    provider: &dyn MailProvider,
) -> Result<Synced> {
    push(database, files, provider, account_id).await?;
    provider.sync(database, account_id, &|| {}).await
}
