//! Carries out the operations that `storage::outbox` keeps.
//!
//! The rules: a temporary failure is tried again with growing pauses; a refusal is undone here and
//! reported; and a message is never sent twice, even if that means asking the user.

use crate::{
    Error, Result,
    files::Files,
    mime,
    model::{Message, Timestamp, mailbox},
    provider::MailProvider,
    storage::{Database, Operation, OperationKind},
};

/// Pause before the first new attempt, in seconds. Every further one is twice as long.
const FIRST_PAUSE: i64 = 10;
const LONGEST_PAUSE: i64 = 1800;
/// How often a server may answer with an error that does not say whether it is final.
pub(crate) const MOST_ATTEMPTS: u32 = 8;
/// How long to try to send a message that the server declines for now.
const SEND_FOR: i64 = 48 * 3600;

/// A message ready for the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub from: String,
    /// Everybody who gets it, including the hidden recipients.
    pub recipients: Vec<String>,
    /// What the recipients get.
    pub raw: Vec<u8>,
    /// What the sender keeps. It also names the hidden recipients.
    pub own_copy: Vec<u8>,
    /// The conversation that the message belongs to here.
    pub thread_id: String,
}

/// Carries out one operation and records the outcome.
///
/// Returns an error only when the connection or the sign-in failed, so that the caller stops for
/// now. The operation is kept in that case.
pub async fn perform(
    database: &Database,
    files: &Files,
    provider: &dyn MailProvider,
    account_id: i64,
    operation: &Operation,
    now: Timestamp,
) -> Result<()> {
    if provider.is_local() {
        return match operation.kind {
            OperationKind::Send => database.mark_delivered(account_id, operation, now),
            _ => database.finish_operation(operation),
        };
    }
    let attempt = Attempt {
        database,
        files,
        provider,
        account_id,
        now,
    };
    let result = match operation.kind {
        OperationKind::Send => return attempt.send(operation).await,
        OperationKind::Marks => attempt.marks(operation).await,
        OperationKind::Move => attempt.move_message(operation).await,
        OperationKind::KeepSent => attempt.keep_sent(operation).await,
        OperationKind::Draft => attempt.draft(operation).await,
        OperationKind::Delete => match &operation.remote {
            Some(place) => provider.delete_message(place).await,
            None => Ok(()),
        },
    };
    match result {
        Ok(()) => database.finish_operation(operation),
        Err(error) => attempt.failed(operation, error),
    }
}

struct Attempt<'a> {
    database: &'a Database,
    files: &'a Files,
    provider: &'a dyn MailProvider,
    account_id: i64,
    now: Timestamp,
}

impl Attempt<'_> {
    async fn marks(&self, operation: &Operation) -> Result<()> {
        let message = wanted(operation)?;
        self.provider.set_marks(place(operation)?, message).await
    }

    async fn move_message(&self, operation: &Operation) -> Result<()> {
        let message = wanted(operation)?;
        let old = place(operation)?;
        let new = self
            .provider
            .move_message(self.database, message, old, &operation.message_id)
            .await?;
        if new.is_none() && operation.message_id.is_empty() {
            // Nothing could match it with the moved copy, which the next sync brings.
            return self
                .database
                .remove_remote_messages(self.account_id, &old.0, &[old.1]);
        }
        self.database
            .set_remote_place(message.id, borrowed(&new), false)
    }

    async fn draft(&self, operation: &Operation) -> Result<()> {
        let message = wanted(operation)?;
        if message.mailbox != mailbox::DRAFTS {
            return Ok(());
        }
        // Every version gets its own identifier, so that it can be told from the one it replaces.
        let message_id = new_message_id(&message.sender_address);
        self.database.set_message_id(message.id, &message_id)?;
        let content = mime::compose(self.database, self.files, message.id)?;
        let new = self
            .provider
            .store(
                self.database,
                self.account_id,
                mailbox::DRAFTS,
                &content,
                &message_id,
            )
            .await?;
        // A download would now bring the new version.
        self.files.forget(message.id);
        self.database
            .set_remote_place(message.id, borrowed(&new), true)
    }

    async fn keep_sent(&self, operation: &Operation) -> Result<()> {
        let message = wanted(operation)?;
        if operation.remote.is_some() {
            return Ok(());
        }
        let (database, account, id) = (self.database, self.account_id, &operation.message_id);
        let content = mime::compose(database, self.files, message.id)?;
        let kept = match self
            .provider
            .find(database, account, mailbox::SENT, id)
            .await?
        {
            Some(place) => Some(place),
            None => {
                self.provider
                    .store(database, account, mailbox::SENT, &content, id)
                    .await?
            }
        };
        database.set_remote_place(message.id, borrowed(&kept), false)?;
        // The files are part of the kept message now.
        if kept.is_some()
            && let Some(parsed) = mime::parse(&content.own_copy)
        {
            self.files.cache(message.id, &content.own_copy)?;
            database.replace_content(message.id, &parsed)?;
        }
        Ok(())
    }

    async fn send(&self, operation: &Operation) -> Result<()> {
        let database = self.database;
        let message = wanted(operation)?;
        if operation.uncertain {
            // An earlier attempt broke off. Only the Sent folder can tell whether it arrived.
            let found = self
                .provider
                .find(
                    database,
                    self.account_id,
                    mailbox::SENT,
                    &operation.message_id,
                )
                .await;
            return match found {
                Ok(Some(_)) => database.mark_delivered(self.account_id, operation, self.now),
                Ok(None) => self.give_up(
                    operation,
                    "the connection broke while sending, so the message may or may not have \
                     arrived. It is back in Drafts",
                ),
                Err(error) => self.postpone(operation, error),
            };
        }
        let content = match mime::compose(database, self.files, message.id) {
            Ok(content) => content,
            Err(error) => return self.give_up(operation, &error.to_string()),
        };
        // If the app stops from here on, the next start knows that the message may have left.
        database.set_uncertain(operation, true)?;
        match self.provider.send(&content).await {
            Ok(()) => database.mark_delivered(self.account_id, operation, self.now),
            Err(error @ Error::Unconfirmed) => self.postpone(operation, error),
            Err(error) => {
                database.set_uncertain(operation, false)?;
                let too_late = self.now - operation.created_at > SEND_FOR;
                match error {
                    Error::Refused(reason) => self.give_up(operation, &reason),
                    Error::Provider(reason) if too_late => self.give_up(operation, &reason),
                    error => self.postpone(operation, error),
                }
            }
        }
    }

    fn failed(&self, operation: &Operation, error: Error) -> Result<()> {
        match error {
            // The message is gone, so there is nothing left to change.
            Error::NotFound => self.database.finish_operation(operation),
            Error::Refused(reason) => self.give_up(operation, &reason),
            Error::Provider(reason) if operation.attempts + 1 >= MOST_ATTEMPTS => {
                self.give_up(operation, &reason)
            }
            Error::Invalid(_) | Error::File(_) => self.give_up(operation, &error.to_string()),
            error => self.postpone(operation, error),
        }
    }

    fn postpone(&self, operation: &Operation, error: Error) -> Result<()> {
        self.database
            .postpone_operation(operation, self.now + pause(operation.attempts))?;
        match error {
            Error::Offline(_) | Error::SignIn(_) | Error::Certificate { .. } => Err(error),
            _ => Ok(()),
        }
    }

    fn give_up(&self, operation: &Operation, reason: &str) -> Result<()> {
        let subject = operation
            .message
            .as_ref()
            .map_or("", |message| message.subject.as_str());
        let action = match operation.kind {
            OperationKind::Send => "Not sent",
            OperationKind::KeepSent => "Sent, but not saved in Sent on the server",
            OperationKind::Draft => "Draft not saved on the server",
            OperationKind::Marks => "Not marked",
            OperationKind::Move => "Not moved",
            OperationKind::Delete => "Not deleted",
        };
        let notice = format!("{action}: “{subject}”. Reason: {reason}");
        self.database
            .reject_operation(self.account_id, operation, &notice, self.now)
    }
}

/// How long to wait after a failed attempt, in seconds.
pub(crate) fn pause(attempts: u32) -> i64 {
    (FIRST_PAUSE << attempts.min(10)).min(LONGEST_PAUSE)
}

/// The message of an operation. Without one, the operation has nothing to do.
fn wanted(operation: &Operation) -> Result<&Message> {
    operation.message.as_ref().ok_or(Error::NotFound)
}

/// A message without a place was moved or sent a moment ago. The next sync finds it.
fn place(operation: &Operation) -> Result<&(String, u32)> {
    operation
        .remote
        .as_ref()
        .ok_or_else(|| Error::Provider("the message is not on the server yet".into()))
}

fn borrowed(place: &Option<(String, u32)>) -> Option<(&str, u32)> {
    place.as_ref().map(|(path, uid)| (path.as_str(), *uid))
}

/// A Message-ID that nobody else has.
pub fn new_message_id(address: &str) -> String {
    let host = address.rsplit('@').next().unwrap_or("local");
    format!("{}@{host}", crate::random_id())
}
