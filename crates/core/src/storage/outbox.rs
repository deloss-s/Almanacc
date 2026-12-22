//! Local changes that wait for the server. They survive restarts and are undone when refused.
//!
//! There is at most one operation of a kind per message. It says what kind of thing changed; the
//! message itself holds the wanted state. Changing a message twice therefore sends only the last
//! state.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Serialize, de::DeserializeOwned};

use super::{
    Database,
    mail::{find_message, outgoing_html, write_state},
};
use crate::{
    Result,
    model::{Message, MessageState, Timestamp, mailbox},
};

/// The user may still be writing, so a draft is uploaded a little later.
pub(super) const DRAFT_DELAY: i64 = 8;

/// An operation that was taken but not finished, because the app stopped, is free again after this.
const LEASE: i64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    /// Read and starred marks.
    Marks,
    Move,
    /// Deliver a message.
    Send,
    /// Put a delivered message into the Sent folder, unless the server already did.
    KeepSent,
    /// Upload a draft in place of its earlier copy.
    Draft,
    /// Delete a copy on the server whose local message is gone.
    Delete,
}

impl OperationKind {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Marks, "marks"),
        (Self::Move, "move"),
        (Self::Send, "send"),
        (Self::KeepSent, "keep_sent"),
        (Self::Draft, "draft"),
        (Self::Delete, "delete"),
    ];

    fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or("", |(_, name)| name)
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, other)| *other == name)
            .map(|(kind, _)| *kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub id: i64,
    pub kind: OperationKind,
    /// `None` for `Delete`.
    pub message: Option<Message>,
    pub message_id: String,
    /// Where the message is on the server.
    pub remote: Option<(String, u32)>,
    pub attempts: u32,
    pub created_at: Timestamp,
    /// An earlier attempt to send ended without an answer.
    pub uncertain: bool,
    version: i64,
}

/// The message is no longer, or not yet, at a known place on the server.
pub(super) fn forget_place(connection: &Connection, id: i64) -> Result<()> {
    connection.execute(
        "UPDATE messages SET remote_folder = NULL, remote_uid = NULL,
                remote_id = 'local-' || lower(hex(randomblob(16))) WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

pub(super) fn return_to_drafts(connection: &Connection, id: i64, now: Timestamp) -> Result<()> {
    let account_id = connection.query_row(
        "UPDATE messages SET mailbox = 'drafts' WHERE id = ?1 RETURNING account_id",
        [id],
        |row| row.get(0),
    )?;
    add(connection, account_id, id, OperationKind::Draft, now, now)
}

pub(super) fn add(
    connection: &Connection,
    account_id: i64,
    message: i64,
    kind: OperationKind,
    now: Timestamp,
    next_at: Timestamp,
) -> Result<()> {
    insert(
        connection,
        account_id,
        Some(message),
        kind,
        "{}",
        now,
        next_at,
    )
}

fn insert(
    connection: &Connection,
    account_id: i64,
    message: Option<i64>,
    kind: OperationKind,
    payload: &str,
    now: Timestamp,
    next_at: Timestamp,
) -> Result<()> {
    // The first payload stays: it holds the last state that the server is known to have.
    connection.execute(
        "INSERT INTO outbox (account_id, message, kind, payload, created_at, next_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (message, kind) DO UPDATE SET
             next_at = excluded.next_at, version = version + 1, attempts = 0, taken = 0",
        params![account_id, message, kind.as_str(), payload, now, next_at],
    )?;
    Ok(())
}

/// Queues what differs between two states of a message.
pub(super) fn add_changes(
    connection: &Connection,
    account_id: i64,
    old: &MessageState,
    new: &MessageState,
) -> Result<()> {
    let payload = to_json(old);
    let queue = |kind| insert(connection, account_id, Some(old.id), kind, &payload, 0, 0);
    if (old.unread, old.starred) != (new.unread, new.starred) {
        queue(OperationKind::Marks)?;
    }
    if old.mailbox != new.mailbox {
        queue(OperationKind::Move)?;
    }
    Ok(())
}

/// Remembers to delete the server's copy of a message that is about to go or change its place.
pub(super) fn add_deletion(connection: &Connection, id: i64, now: Timestamp) -> Result<()> {
    let remote: Option<(i64, String, u32)> = connection
        .query_row(
            "SELECT account_id, remote_folder, remote_uid FROM messages
             WHERE id = ?1 AND remote_uid IS NOT NULL",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((account_id, folder, uid)) = remote {
        let payload = to_json(&(folder, uid));
        insert(
            connection,
            account_id,
            None,
            OperationKind::Delete,
            &payload,
            now,
            now,
        )?;
    }
    Ok(())
}

impl Database {
    /// Takes the next operation that is due. Until it is finished, nobody else gets it.
    pub fn take_operation(&self, account_id: i64, now: Timestamp) -> Result<Option<Operation>> {
        let connection = self.lock();
        let Some((id, message, kind, payload, version, attempts, created_at, uncertain)) =
            connection
                .query_row(
                    "UPDATE outbox SET next_at = ?2 + ?3, taken = 1
                     WHERE id = (SELECT id FROM outbox WHERE account_id = ?1 AND next_at <= ?2
                                 ORDER BY id LIMIT 1)
                     RETURNING id, message, kind, payload, version, attempts, created_at, uncertain",
                    params![account_id, now, LEASE],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, Option<i64>>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, i64>(4)?,
                            row.get::<_, u32>(5)?,
                            row.get::<_, i64>(6)?,
                            row.get::<_, bool>(7)?,
                        ))
                    },
                )
                .optional()?
        else {
            return Ok(None);
        };
        let (found, message_id, remote) = match message {
            Some(message) => {
                let (message_id, remote) = connection.query_row(
                    "SELECT message_id, remote_folder, remote_uid FROM messages WHERE id = ?1",
                    [message],
                    |row| Ok((row.get(0)?, remote(row, 1)?)),
                )?;
                (
                    Some(find_message(&connection, message)?),
                    message_id,
                    remote,
                )
            }
            None => (None, String::new(), from_json(&payload)),
        };
        Ok(OperationKind::parse(&kind).map(|kind| Operation {
            id,
            kind,
            message: found,
            message_id,
            remote,
            attempts,
            created_at,
            uncertain,
            version,
        }))
    }

    /// Frees operations that were taken before the app stopped.
    pub fn release_operations(&self, account_id: i64) -> Result<()> {
        self.lock().execute(
            "UPDATE outbox SET taken = 0, next_at = 0 WHERE account_id = ?1 AND taken",
            [account_id],
        )?;
        Ok(())
    }

    /// The server can be reached again, so what waited for that is due now.
    pub fn hurry_operations(&self, account_id: i64) -> Result<()> {
        self.lock().execute(
            "UPDATE outbox SET next_at = 0 WHERE account_id = ?1 AND attempts > 0 AND NOT taken",
            [account_id],
        )?;
        Ok(())
    }

    /// When the next operation is due.
    pub fn next_operation_at(&self, account_id: i64) -> Result<Option<Timestamp>> {
        Ok(self.lock().query_row(
            "SELECT min(next_at) FROM outbox WHERE account_id = ?1",
            [account_id],
            |row| row.get(0),
        )?)
    }

    /// The server has done it. An operation that changed meanwhile stays for the new state.
    pub fn finish_operation(&self, operation: &Operation) -> Result<()> {
        let connection = self.lock();
        let done = connection.execute(
            "DELETE FROM outbox WHERE id = ?1 AND version = ?2",
            params![operation.id, operation.version],
        )?;
        if let (0, Some(message)) = (done, &operation.message) {
            // The server now has the state that was just sent, so a refusal returns to that one.
            connection.execute(
                "UPDATE outbox SET payload = ?2, uncertain = 0 WHERE id = ?1",
                params![operation.id, to_json(&state_of(message))],
            )?;
        }
        Ok(())
    }

    /// Tries again later.
    pub fn postpone_operation(&self, operation: &Operation, next_at: Timestamp) -> Result<()> {
        self.lock().execute(
            "UPDATE outbox SET attempts = attempts + 1, taken = 0, next_at = CASE WHEN version = ?3 THEN ?2 ELSE next_at END
             WHERE id = ?1",
            params![operation.id, next_at, operation.version],
        )?;
        Ok(())
    }

    /// Must be called right before a message is handed to the server, and again when the server
    /// has refused it for certain.
    pub fn set_uncertain(&self, operation: &Operation, uncertain: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE outbox SET uncertain = ?2 WHERE id = ?1",
            params![operation.id, uncertain],
        )?;
        Ok(())
    }

    /// The server refused for good: returns the message to its earlier state and tells the user.
    pub fn reject_operation(
        &self,
        account_id: i64,
        operation: &Operation,
        notice: &str,
        now: Timestamp,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let payload: Option<String> = transaction
            .query_row(
                "DELETE FROM outbox WHERE id = ?1 RETURNING payload",
                [operation.id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(message) = &operation.message
            && let Ok(current) = find_message(&transaction, message.id)
        {
            let mut state = state_of(&current);
            let before = payload.as_deref().and_then(from_json::<MessageState>);
            match (operation.kind, before) {
                (OperationKind::Marks, Some(before)) => {
                    state.unread = before.unread;
                    state.starred = before.starred;
                }
                (OperationKind::Move, Some(before)) => state.mailbox = before.mailbox,
                (OperationKind::Send, _) => {
                    return_to_drafts(&transaction, message.id, now)?;
                    state.mailbox = mailbox::DRAFTS.into();
                }
                _ => {}
            }
            write_state(&transaction, &state)?;
        }
        transaction.execute(
            "INSERT INTO notices (account_id, text) VALUES (?1, ?2)",
            params![account_id, notice],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// The message has left. It moves to Sent and waits to be kept on the server.
    pub fn mark_delivered(
        &self,
        account_id: i64,
        operation: &Operation,
        now: Timestamp,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        transaction.execute("DELETE FROM outbox WHERE id = ?1", [operation.id])?;
        if let Some(message) = &operation.message {
            let html = outgoing_html(&transaction, message.id)?;
            transaction.execute(
                "UPDATE messages SET mailbox = 'sent', body_html = ?2 WHERE id = ?1",
                params![message.id, html],
            )?;
            // Servers that keep sent mail by themselves need a moment to do so.
            add(
                &transaction,
                account_id,
                message.id,
                OperationKind::KeepSent,
                now,
                now + 5,
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}

fn state_of(message: &Message) -> MessageState {
    MessageState {
        id: message.id,
        mailbox: message.mailbox.clone(),
        unread: message.unread,
        starred: message.starred,
    }
}

pub(super) fn remote(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<(String, u32)>> {
    let folder: Option<String> = row.get(first)?;
    let uid: Option<u32> = row.get(first + 1)?;
    Ok(folder.zip(uid))
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("operations are plain values")
}

fn from_json<T: DeserializeOwned>(json: &str) -> Option<T> {
    serde_json::from_str(json).ok()
}
