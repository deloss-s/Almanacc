use serde::Serialize;

/// Seconds since the Unix epoch.
pub type Timestamp = i64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub color: String,
}

/// A message as a provider delivers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessage {
    /// Identifier that is stable within the account. Syncing the same id again updates the row.
    pub remote_id: String,
    pub sender_name: String,
    pub sender_address: String,
    pub subject: String,
    pub snippet: String,
    pub body_html: String,
    pub received_at: Timestamp,
    pub unread: bool,
}

/// A message row for the list. It has no body, so that lists stay cheap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSummary {
    pub id: i64,
    pub account_id: i64,
    pub sender_name: String,
    pub sender_address: String,
    pub subject: String,
    pub snippet: String,
    pub received_at: Timestamp,
    pub unread: bool,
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
