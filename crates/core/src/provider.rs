//! Traits that every provider implements. The UI reads capabilities, never provider names.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use serde::Serialize;

use crate::{
    Error, Result,
    model::{FolderChange, Message},
    outbox::Outgoing,
    query::Term,
    storage::{
        ContactChange, Database, EventChange, Imported, NewCalendar, NewContactList, NewTaskList,
        RemoteContact, RemoteEvent, RemoteTask, SeriesChange, TaskChange,
    },
};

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
    /// The sync has stopped early and wants to go on.
    pub more: Option<More>,
}

/// What a sync has left for later, so that other work gets its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct More {
    /// The server allows nothing more before that.
    pub wait: Duration,
    /// Messages that are still missing.
    pub messages: usize,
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

    /// Deletes everything in the trash of the server for good, also what is not known here.
    async fn empty_trash(&self, _database: &Database, _account_id: i64) -> Result<()> {
        Err(unsupported())
    }

    /// Creates, renames or deletes a folder on the server and here. The mail of a deleted folder
    /// goes to the archive if messages have labels, and to the trash otherwise.
    async fn change_folder(
        &self,
        _database: &Database,
        _account_id: i64,
        _change: &FolderChange,
    ) -> Result<()> {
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

/// What became of a change of an event, a task or a contact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pushed<T = RemoteEvent> {
    /// The item as the server has it now.
    Saved(T),
    Deleted,
    /// Somebody else has changed the item since the last sync, or deleted it. Nothing was done.
    Conflict(Option<T>),
}

/// Calendars of one account.
///
/// The errors of `push` mean the same as for mail: `Refused` is final, everything else is tried
/// again later. See `calendar::push`.
#[async_trait]
pub trait CalendarProvider: Send + Sync {
    /// Brings calendars and events up to date. Returns whether anything visible is different.
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool>;

    /// Saves or deletes an event on the server. Repeating it must not create a second event.
    async fn push(&self, change: &EventChange) -> Result<Pushed>;

    /// Creates, changes or deletes a series or the rest of it. Repeating it must not change anything
    /// twice. The calendar is read again afterwards.
    async fn push_series(&self, change: &SeriesChange) -> Result<()>;

    /// Creates a calendar and returns it as the server has it, perhaps with another color.
    async fn create_calendar(&self, name: &str, color: &str) -> Result<NewCalendar>;

    async fn rename_calendar(&self, remote_id: &str, name: &str) -> Result<()>;

    async fn delete_calendar(&self, remote_id: &str) -> Result<()>;

    /// The whole calendar as an iCalendar file, with repeating events as such.
    async fn export_calendar(&self, remote_id: &str, name: &str) -> Result<String>;

    /// Adds the events of an iCalendar file, but none that is there already. Sends no invitations.
    async fn import_calendar(&self, remote_id: &str, text: &str) -> Result<Imported>;

    /// How often to look for changes that the server does not announce.
    fn poll_interval(&self) -> Duration;
}

/// Tasks of one account. The errors of `push` mean the same as for calendars.
#[async_trait]
pub trait TaskProvider: Send + Sync {
    /// Brings lists and tasks up to date. Returns whether anything visible is different.
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool>;

    /// Saves or deletes a task on the server. Repeating it must not create a second task.
    async fn push(&self, database: &Database, change: &TaskChange) -> Result<Pushed<RemoteTask>>;

    async fn create_list(&self, name: &str) -> Result<NewTaskList>;

    async fn rename_list(&self, remote_id: &str, name: &str) -> Result<()>;

    async fn delete_list(&self, remote_id: &str) -> Result<()>;

    /// How often to look for changes that the server does not announce.
    fn poll_interval(&self) -> Duration;
}

/// Contacts of one account. The errors of `push` mean the same as for calendars.
#[async_trait]
pub trait ContactProvider: Send + Sync {
    /// Brings lists and contacts up to date. Returns whether anything visible is different.
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool>;

    /// Saves or deletes a contact on the server. Repeating it must not create a second one.
    async fn push(
        &self,
        database: &Database,
        change: &ContactChange,
    ) -> Result<Pushed<RemoteContact>>;

    async fn create_list(&self, name: &str) -> Result<NewContactList>;

    async fn rename_list(&self, remote_id: &str, name: &str) -> Result<()>;

    async fn delete_list(&self, remote_id: &str) -> Result<()>;

    /// The lists as vCards with everything that the server knows. `None` if this device knows as
    /// much as the app could learn from the server.
    async fn export(&self, _remote_ids: &[String]) -> Result<Option<String>> {
        Ok(None)
    }

    /// How often to look for changes that the server does not announce.
    fn poll_interval(&self) -> Duration;
}

/// The services of an account that are switched on and need a server.
#[derive(Clone, Default)]
pub struct Services {
    pub mail: Option<Arc<dyn MailProvider>>,
    pub calendar: Option<Arc<dyn CalendarProvider>>,
    pub tasks: Option<Arc<dyn TaskProvider>>,
    pub contacts: Option<Arc<dyn ContactProvider>>,
}

fn unsupported() -> Error {
    Error::Refused("this account cannot do that".into())
}
