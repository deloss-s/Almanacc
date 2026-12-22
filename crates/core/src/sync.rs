//! Sync engine. It runs the same way from the app and from a background worker.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    Result,
    model::{SyncTrigger, Timestamp},
    provider::MailProvider,
    storage::Database,
};

pub fn now() -> Timestamp {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Syncs the given accounts and records the run.
///
/// One failing account does not stop the others. Returns the number of new messages, or the first
/// error after every account was tried.
pub async fn sync_mail(
    database: &Database,
    accounts: &[(i64, Box<dyn MailProvider>)],
    trigger: SyncTrigger,
    ui_started: bool,
) -> Result<i64> {
    let run = database.start_sync_run(trigger, ui_started, now())?;
    let mut added = 0;
    let mut first_error = None;
    for (account_id, provider) in accounts {
        match sync_account(database, *account_id, provider.as_ref()).await {
            Ok(count) => added += count,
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
    account_id: i64,
    provider: &dyn MailProvider,
) -> Result<i64> {
    let cursor = database.mail_cursor(account_id)?;
    let changes = provider.changes(cursor.as_deref()).await?;
    database.apply_mail_changes(account_id, &changes.messages, &changes.cursor)
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;
    use crate::{
        Error,
        model::NewMessage,
        provider::{MailCapabilities, MailChanges},
    };

    struct Working;
    struct Failing;

    #[async_trait]
    impl MailProvider for Working {
        fn capabilities(&self) -> MailCapabilities {
            MailCapabilities::default()
        }

        async fn changes(&self, cursor: Option<&str>) -> Result<MailChanges> {
            let next = cursor.map_or(1, |cursor| cursor.parse::<i64>().unwrap() + 1);
            let message = NewMessage {
                remote_id: next.to_string(),
                sender_name: String::new(),
                sender_address: String::new(),
                subject: String::new(),
                snippet: String::new(),
                body_html: String::new(),
                received_at: next,
                unread: true,
            };
            Ok(MailChanges {
                messages: vec![message],
                cursor: next.to_string(),
            })
        }
    }

    #[async_trait]
    impl MailProvider for Failing {
        fn capabilities(&self) -> MailCapabilities {
            MailCapabilities::default()
        }

        async fn changes(&self, _cursor: Option<&str>) -> Result<MailChanges> {
            Err(Error::Provider("offline".into()))
        }
    }

    #[tokio::test]
    async fn continues_from_the_cursor_and_survives_a_failing_account() {
        let database = Database::open_in_memory().unwrap();
        let bad = database
            .ensure_account("demo", "Bad", "bad@example.com", "#000000")
            .unwrap();
        let good = database
            .ensure_account("demo", "Good", "good@example.com", "#000000")
            .unwrap();
        let accounts: Vec<(i64, Box<dyn MailProvider>)> =
            vec![(bad, Box::new(Failing)), (good, Box::new(Working))];

        for _ in 0..2 {
            assert!(
                sync_mail(&database, &accounts, SyncTrigger::Background, false)
                    .await
                    .is_err()
            );
        }

        assert_eq!(database.messages(10, 0).unwrap().len(), 2);
        let run = &database.sync_runs(1).unwrap()[0];
        assert_eq!(
            (run.trigger.as_str(), run.ui_started, run.new_messages),
            ("background", false, 1)
        );
        assert_eq!(run.error.as_deref(), Some("provider error: offline"));
        assert!(run.finished_at.is_some());
    }
}
