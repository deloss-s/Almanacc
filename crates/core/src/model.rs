use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Seconds since the Unix epoch.
pub type Timestamp = i64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub color: String,
    /// Show notifications for new mail.
    pub notify: bool,
    /// Why the account does not sync now.
    pub problem: Option<String>,
    /// Whether mail is switched on. `None` if the account has no mail.
    pub mail: Option<bool>,
    /// The same for calendars.
    pub calendar: Option<bool>,
    /// The same for tasks.
    pub tasks: Option<bool>,
    /// The same for contacts.
    pub contacts: Option<bool>,
    /// How the user calls the account. Empty if it has no name of its own.
    pub label: String,
    /// Whether the calendars that are visible are shown at all.
    pub calendars_visible: bool,
}

/// How to protect a connection to a mail server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Security {
    /// Encrypted from the first byte.
    #[default]
    Tls,
    /// Starts in the clear and must switch to encryption before the sign-in.
    StartTls,
    /// Not encrypted. The user has to confirm it.
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
    /// SHA-256 of the one certificate that the user trusts although no authority vouches for it.
    pub certificate: Option<String>,
}

/// Everything needed to reach an account, except the password.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MailSettings {
    /// The address of a CalDAV server. Its certificate is in `incoming`.
    pub url: String,
    pub login: String,
    pub incoming: Server,
    pub outgoing: Server,
    /// How far back the first sync goes.
    pub days: u32,
}

pub mod mailbox {
    pub const INBOX: &str = "inbox";
    pub const DRAFTS: &str = "drafts";
    pub const SENT: &str = "sent";
    pub const ARCHIVE: &str = "archive";
    pub const SPAM: &str = "spam";
    pub const TRASH: &str = "trash";
    /// Messages on their way to the server. It exists only on this device.
    pub const OUTBOX: &str = "outbox";
    /// Not a place: every starred message outside spam and trash.
    pub const STARRED: &str = "starred";
    /// Prefix of the account's own folders.
    pub const FOLDER: &str = "folder:";
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
    pub name: String,
    pub size: u64,
    /// Name of the local copy, for files that the user attached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The message that has the content, for forwarded files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentSource>,
    /// Set for images that the text of the message shows, see `cid:` addresses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentSource {
    pub message: i64,
    pub index: usize,
}

/// A message as a provider delivers it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewMessage {
    /// Identifier that is stable within the account. Syncing the same id again updates the row.
    pub remote_id: String,
    /// Empty when the provider has no threads. Then `message_id` and `references` decide.
    pub thread_id: String,
    pub message_id: String,
    /// The Message-ID that this device gave a message that it sent, if the server changed it.
    pub own_message_id: String,
    pub references: Vec<String>,
    pub mailbox: String,
    pub sender_name: String,
    pub sender_address: String,
    pub recipients: String,
    pub cc: String,
    pub bcc: String,
    pub reply_to: String,
    pub subject: String,
    pub snippet: String,
    pub body_html: String,
    pub received_at: Timestamp,
    pub unread: bool,
    pub starred: bool,
    pub attachments: Vec<Attachment>,
}

/// A message without its body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    pub account_id: i64,
    pub thread_id: String,
    pub mailbox: String,
    pub sender_name: String,
    pub sender_address: String,
    pub recipients: String,
    pub cc: String,
    /// Where the sender wants answers, if not at the own address.
    pub reply_to: String,
    pub subject: String,
    pub snippet: String,
    pub received_at: Timestamp,
    pub unread: bool,
    pub starred: bool,
    pub attachments: Vec<Attachment>,
}

/// One row of the message list: a thread, described by its newest message in the mailbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub account_id: i64,
    pub thread_id: String,
    /// The newest message. For drafts, the draft itself.
    pub message_id: i64,
    pub sender_name: String,
    pub sender_address: String,
    pub recipients: String,
    pub subject: String,
    pub snippet: String,
    pub received_at: Timestamp,
    pub message_count: i64,
    pub unread: bool,
    pub starred: bool,
    pub has_attachments: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRef {
    pub account_id: i64,
    pub thread_id: String,
}

/// A change to whole threads. Fields that are `None` stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MailChange {
    pub mailbox: Option<String>,
    pub unread: Option<bool>,
    pub starred: Option<bool>,
}

/// What a message was like before a change, for undo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageState {
    pub id: i64,
    pub mailbox: String,
    pub unread: bool,
    pub starred: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadCount {
    pub account_id: i64,
    pub mailbox: String,
    pub unread: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub account_id: i64,
    pub name: String,
}

/// What the user does with a folder. `/` separates the levels of a name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FolderChange {
    Create {
        name: String,
    },
    /// Folders inside it come along.
    Rename {
        name: String,
        to: String,
    },
    /// Folders inside it stay. No mail is lost.
    Delete {
        name: String,
    },
}

impl FolderChange {
    /// Brings new names into their usual form and refuses those that no server would take.
    pub fn checked(mut self) -> Result<Self> {
        if let Self::Create { name } | Self::Rename { to: name, .. } = &mut self {
            let levels: Vec<_> = name.split('/').map(str::trim).collect();
            if levels.iter().any(|level| level.is_empty()) {
                return Err(Error::Invalid("enter a name for the folder"));
            }
            let tidy = levels.join("/");
            if tidy.chars().any(char::is_control) || tidy.chars().count() > 200 {
                return Err(Error::Invalid("this name cannot be used for a folder"));
            }
            *name = tidy;
        }
        Ok(self)
    }
}

/// What the user wants to do with a whole calendar, task list or contact list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CollectionChange {
    Create {
        name: String,
        /// Not for contacts.
        color: Option<String>,
    },
    Rename {
        id: i64,
        name: String,
    },
    /// Everything in it goes, too.
    Delete {
        id: i64,
    },
}

impl CollectionChange {
    /// Refuses names that no server would take.
    pub fn checked(mut self) -> Result<Self> {
        if let Self::Create { name, .. } | Self::Rename { name, .. } = &mut self {
            *name = name.trim().to_owned();
            if name.is_empty() {
                return Err(Error::Invalid("enter a name"));
            }
            if name.chars().any(char::is_control) || name.chars().count() > 200 {
                return Err(Error::Invalid("this name cannot be used"));
            }
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    pub id: Option<i64>,
    pub account_id: i64,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub html: String,
    pub attachments: Vec<Attachment>,
    /// The message this one answers or forwards. It is quoted when the draft is sent.
    pub quoted_id: Option<i64>,
}

/// Somebody to write to, as a suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recipient {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Calendar {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    pub color: String,
    /// The user has chosen the color.
    pub own_color: bool,
    /// The calendar that belongs to the account itself. It cannot be deleted.
    pub is_main: bool,
    pub visible: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EventTime {
    Timed {
        starts_at: Timestamp,
        ends_at: Timestamp,
    },
    /// ISO dates. The end is the last day, inclusive.
    AllDay {
        start_date: String,
        end_date: String,
    },
}

/// Brings reminders into their usual order, so that the same ones are equal.
pub fn reminders(minutes: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let sorted: BTreeSet<_> = minutes.into_iter().filter(|one| *one >= 0).collect();
    sorted.into_iter().collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// `None` for an event that is not saved yet.
    pub id: Option<i64>,
    pub calendar_id: i64,
    pub title: String,
    pub time: EventTime,
    pub location: String,
    pub description: String,
    pub guests: String,
    /// Minutes before the start, or before the midnight with which a whole day begins. See
    /// `reminders`.
    pub reminders: Vec<i64>,
    /// The server's name of the series that this is a date of. Only the storage sets it.
    #[serde(default)]
    pub series: Option<String>,
    /// How the series repeats: the value of an `RRULE`. Empty if it has only single dates.
    #[serde(default)]
    pub repeat: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskList {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    /// The one of the account, unless the user has chosen another.
    pub color: String,
    pub own_color: bool,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// `None` for a task that is not saved yet.
    pub id: Option<i64>,
    pub list_id: i64,
    pub title: String,
    pub notes: String,
    pub due_date: Option<String>,
    /// `HH:MM` on the clock of this device. Only with a date.
    pub due_time: Option<String>,
    pub completed: bool,
}

/// An address book of a CardDAV server or a label of Google.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactList {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    /// Holds the contacts that are in no other list of the account. If an account has such a list,
    /// its contacts can be in several of the others.
    pub is_main: bool,
    pub visible: bool,
    pub read_only: bool,
}

/// An email address or a phone number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Detail {
    /// `home`, `work`, `mobile`, another word, or nothing.
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostalAddress {
    /// As in `Detail`.
    pub label: String,
    pub street: String,
    pub city: String,
    pub region: String,
    pub postal_code: String,
    pub country: String,
}

/// What is known about a person. Servers may know more, which stays there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    pub given_name: String,
    pub middle_name: String,
    pub family_name: String,
    pub company: String,
    pub job_title: String,
    pub emails: Vec<Detail>,
    pub phones: Vec<Detail>,
    pub addresses: Vec<PostalAddress>,
    /// `1990-05-01`, or `--05-01` without a year.
    pub birthday: Option<String>,
    pub notes: String,
}

impl Card {
    /// The name to show, or whatever else identifies the person.
    pub fn title(&self) -> String {
        let name = [&self.given_name, &self.middle_name, &self.family_name]
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let first = |list: &[Detail]| list.first().map(|detail| detail.value.clone());
        [name, self.company.clone()]
            .into_iter()
            .find(|text| !text.is_empty())
            .or_else(|| first(&self.emails))
            .or_else(|| first(&self.phones))
            .unwrap_or_default()
    }

    /// Removes spaces around texts, and details without content.
    pub fn tidy(&mut self) {
        let trim = |text: &mut String| {
            if text.trim().len() != text.len() {
                *text = text.trim().to_owned();
            }
        };
        for text in [
            &mut self.given_name,
            &mut self.middle_name,
            &mut self.family_name,
            &mut self.company,
            &mut self.job_title,
            &mut self.notes,
        ] {
            trim(text);
        }
        for detail in self.emails.iter_mut().chain(&mut self.phones) {
            trim(&mut detail.label);
            trim(&mut detail.value);
        }
        self.emails.retain(|detail| !detail.value.is_empty());
        self.phones.retain(|detail| !detail.value.is_empty());
        for address in &mut self.addresses {
            for text in [
                &mut address.label,
                &mut address.street,
                &mut address.city,
                &mut address.region,
                &mut address.postal_code,
                &mut address.country,
            ] {
                trim(text);
            }
        }
        self.addresses.retain(|address| {
            *address
                != PostalAddress {
                    label: address.label.clone(),
                    ..PostalAddress::default()
                }
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    /// `None` for a contact that is not saved yet.
    pub id: Option<i64>,
    pub account_id: i64,
    /// The lists that have the contact, in ascending order.
    pub lists: Vec<i64>,
    #[serde(flatten)]
    pub card: Card,
}

/// What started a sync run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTrigger {
    /// The user or the running app.
    App,
    /// The operating system's scheduler.
    Background,
}

impl SyncTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Background => "background",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRun {
    pub id: i64,
    pub trigger: String,
    /// Whether the UI had been started in the process that ran the sync.
    pub ui_started: bool,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub new_messages: i64,
    pub error: Option<String>,
}

/// A message to tell the user, which stays until the UI has shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: i64,
    pub account_id: i64,
    pub text: String,
}
