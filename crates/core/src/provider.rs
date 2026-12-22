//! Traits that every provider implements. The UI reads capabilities, never provider names.

use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;

use crate::{Error, Result, model::Message, outbox::Outgoing, query::Term, storage::Database};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailCapabilities {
    /// Messages can carry several labels, as opposed to living in one folder.
    pub labels: bool,
    /// The provider can search messages that were not downloaded.
    pub server_search: bool,
    /// More messages can be loaded than the first sync brings.
    pub older_messages: bool,
}

/// What a sync has done.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synced {
    /// New messages worth telling the user about. Empty for the first sync of a folder.
    pub new: Vec<i64>,
    /// How many messages were stored.
    pub added: usize,
    /// Anything visible is different now.
    pub changed: bool,
}

/// Where a message is on the server: a folder and a number in it.
pub type Place = (String, u32);

/// Mail of one account.
///
/// Errors tell the outbox what to do: `Refused` means that trying again is pointless, everything
/// else is tried again later. See `outbox::perform`.
#[async_trait]
pub trait MailProvider: Send + Sync {
    fn capabilities(&self) -> MailCapabilities;

    /// Whether the account exists only on this device, so that changes need no server.
    fn is_local(&self) -> bool {
        false
    }

    /// Brings the messages stored here up to date. `progress` is called when some have arrived.
    async fn sync(
        &self,
        database: &Database,
        account_id: i64,
        progress: &(dyn Fn() + Sync),
    ) -> Result<Synced>;

    /// How often to look for changes that the server does not announce.
    fn poll_interval(&self) -> Option<Duration> {
        None
    }

    /// Returns when the server announces a change.
    async fn wait(&self) -> Result<()> {
        std::future::pending().await
    }

    /// Makes the read and starred marks on the server the same as in `message`.
    async fn set_marks(&self, _place: &Place, _message: &Message) -> Result<()> {
        Err(unsupported())
    }

    /// Moves a message to `mailbox`. Returns its new place, if that is known.
    async fn move_message(
        &self,
        _database: &Database,
        _message: &Message,
        _place: &Place,
        _message_id: &str,
    ) -> Result<Option<Place>> {
        Err(unsupported())
    }

    /// Deletes a message. It is no error when it is already gone.
    async fn delete_message(&self, _place: &Place) -> Result<()> {
        Err(unsupported())
    }

    /// Hands a message to the server for delivery. An error other than `Unconfirmed` promises that
    /// the message was not delivered.
    async fn send(&self, _message: &Outgoing) -> Result<()> {
        Err(unsupported())
    }

    /// Looks for a message in the mailbox `sent` or `drafts`.
    async fn find(
        &self,
        _database: &Database,
        _account_id: i64,
        _mailbox: &str,
        _message_id: &str,
    ) -> Result<Option<Place>> {
        Err(unsupported())
    }

    /// Stores a message in the mailbox `sent` or `drafts`.
    async fn store(
        &self,
        _database: &Database,
        _account_id: i64,
        _mailbox: &str,
        _message: &Outgoing,
        _message_id: &str,
    ) -> Result<Option<Place>> {
        Err(unsupported())
    }

    /// Downloads the whole message.
    async fn download(&self, _place: &Place) -> Result<Vec<u8>> {
        Err(Error::NotFound)
    }

    /// Loads messages of a mailbox that are older than those stored here. Returns how many.
    async fn load_older(
        &self,
        _database: &Database,
        _account_id: i64,
        _mailbox: &str,
    ) -> Result<usize> {
        Ok(0)
    }

    /// Finds messages on the server and stores those that are missing here. Returns how many.
    async fn search(
        &self,
        _database: &Database,
        _account_id: i64,
        _terms: &[Term],
    ) -> Result<usize> {
        Ok(0)
    }
}

fn unsupported() -> Error {
    Error::Refused("this account cannot do that".into())
}

// CalendarProvider and TaskProvider are added with the first provider that needs them (milestone 3).
