//! Traits that every provider implements. The UI reads capabilities, never provider names.

use async_trait::async_trait;
use serde::Serialize;

use crate::{Result, model::NewMessage};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailCapabilities {
    /// Messages can carry several labels, as opposed to living in one folder.
    pub labels: bool,
    /// The provider can search messages that were not downloaded.
    pub server_search: bool,
}

/// One page of changes since a cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailChanges {
    pub messages: Vec<NewMessage>,
    /// Opaque position to continue from. The engine stores it with the messages.
    pub cursor: String,
}

#[async_trait]
pub trait MailProvider: Send + Sync {
    fn capabilities(&self) -> MailCapabilities;

    /// Returns changes after `cursor`, or the initial set when there is none.
    async fn changes(&self, cursor: Option<&str>) -> Result<MailChanges>;
}

// CalendarProvider and TaskProvider are added with the first provider that needs them (milestone 3).
