//! What is known about the folders and messages on a mail server.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};

use super::{
    Database,
    mail::{insert_message, to_json},
    outbox,
};
use crate::{
    Error, Result,
    model::{Attachment, NewMessage, Timestamp, mailbox},
    provider::Place,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteFolder {
    /// Name as the server writes it.
    pub path: String,
    /// Mailbox in which the app shows its messages.
    pub mailbox: String,
    pub uid_validity: Option<u32>,
    pub uid_next: Option<u32>,
    pub modseq: Option<u64>,
    pub message_count: Option<u32>,
    pub unseen: Option<u32>,
    /// All older messages are here too.
    pub complete: bool,
}

/// Marks of a message as they are stored here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownMessage {
    pub id: i64,
    pub unread: bool,
    pub starred: bool,
}

/// Marks and mailboxes of a message, for servers on which it can be in several places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteState {
    pub id: i64,
    pub unread: bool,
    pub starred: bool,
    /// Where the message can be shown. If it is in one of these already, it stays there.
    pub mailboxes: Vec<String>,
}

impl Database {
    pub fn remote_folders(&self, account_id: i64) -> Result<Vec<RemoteFolder>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT path, mailbox, uid_validity, uid_next, modseq, message_count, unseen, complete
             FROM remote_folders WHERE account_id = ?1
             ORDER BY mailbox <> 'inbox', mailbox LIKE 'folder:%', path",
        )?;
        let rows = statement.query_map([account_id], |row| {
            Ok(RemoteFolder {
                path: row.get(0)?,
                mailbox: row.get(1)?,
                uid_validity: row.get(2)?,
                uid_next: row.get(3)?,
                modseq: row.get::<_, Option<i64>>(4)?.map(i64::cast_unsigned),
                message_count: row.get(5)?,
                unseen: row.get(6)?,
                complete: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the list of folders. `found` has pairs of a path and a mailbox. Messages of folders
    /// that no longer exist are deleted.
    pub fn set_remote_folders(&self, account_id: i64, found: &[(String, String)]) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let known: HashMap<String, String> = transaction
            .prepare("SELECT path, mailbox FROM remote_folders WHERE account_id = ?1")?
            .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let paths: HashSet<&str> = found.iter().map(|(path, _)| path.as_str()).collect();
        for path in known.keys().filter(|path| !paths.contains(path.as_str())) {
            forget_messages(&transaction, account_id, path)?;
            transaction.execute(
                "DELETE FROM remote_folders WHERE account_id = ?1 AND path = ?2",
                params![account_id, path],
            )?;
        }
        for (path, place) in found {
            if known.get(path) == Some(place) {
                continue;
            }
            transaction.execute(
                "INSERT INTO remote_folders (account_id, path, mailbox) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET mailbox = excluded.mailbox",
                params![account_id, path, place],
            )?;
            transaction.execute(
                "UPDATE messages SET mailbox = ?3 WHERE account_id = ?1 AND remote_folder = ?2
                 AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.message = messages.id AND o.kind = 'move')",
                params![account_id, path, place],
            )?;
        }
        transaction.execute("DELETE FROM folders WHERE account_id = ?1", [account_id])?;
        for (_, place) in found {
            if let Some(name) = place.strip_prefix(mailbox::FOLDER) {
                transaction.execute(
                    "INSERT OR IGNORE INTO folders VALUES (?1, ?2)",
                    params![account_id, name],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Saves how far a folder is synced.
    pub fn update_remote_folder(&self, account_id: i64, folder: &RemoteFolder) -> Result<()> {
        self.lock().execute(
            "UPDATE remote_folders SET uid_validity = ?3, uid_next = ?4, modseq = ?5,
                    message_count = ?6, unseen = ?7, complete = ?8
             WHERE account_id = ?1 AND path = ?2",
            params![
                account_id,
                folder.path,
                folder.uid_validity,
                folder.uid_next,
                folder.modseq.map(u64::cast_signed),
                folder.message_count,
                folder.unseen,
                folder.complete,
            ],
        )?;
        Ok(())
    }

    /// Deletes the messages of a folder whose numbers the server has made invalid.
    pub fn forget_remote_folder(&self, account_id: i64, path: &str) -> Result<()> {
        forget_messages(&self.lock(), account_id, path)
    }

    pub fn known_messages(
        &self,
        account_id: i64,
        path: &str,
    ) -> Result<HashMap<u32, KnownMessage>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT remote_uid, id, unread, starred FROM messages
             WHERE account_id = ?1 AND remote_folder = ?2 AND remote_uid IS NOT NULL",
        )?;
        let rows = statement.query_map(params![account_id, path], |row| {
            Ok((
                row.get(0)?,
                KnownMessage {
                    id: row.get(1)?,
                    unread: row.get(2)?,
                    starred: row.get(3)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores downloaded messages of one folder. Returns the ids of those that are new here.
    ///
    /// A message that this device moved or sent itself is recognized by its Message-ID and only
    /// gets its place on the server.
    pub fn add_remote_messages(
        &self,
        account_id: i64,
        path: &str,
        messages: Vec<(u32, NewMessage)>,
    ) -> Result<Vec<i64>> {
        let placed = messages
            .into_iter()
            .map(|(uid, message)| ((path.to_owned(), uid), message))
            .collect();
        self.add_placed_messages(account_id, placed)
    }

    /// The same for messages at different places.
    pub fn add_placed_messages(
        &self,
        account_id: i64,
        messages: Vec<(Place, NewMessage)>,
    ) -> Result<Vec<i64>> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut added = Vec::new();
        for ((path, uid), mut message) in messages {
            let path = path.as_str();
            if is_deleted_here(&transaction, account_id, path, uid)? {
                continue;
            }
            let known: Option<i64> = transaction
                .query_row(
                    "SELECT id FROM messages
                     WHERE account_id = ?1 AND remote_folder = ?2 AND remote_uid = ?3",
                    params![account_id, path, uid],
                    |row| row.get(0),
                )
                .optional()?;
            if known.is_some() {
                continue;
            }
            if !message.own_message_id.is_empty()
                && let Some(id) = adopt(&transaction, account_id, &message)?
            {
                set_place(&transaction, id, Some((path, uid)))?;
                continue;
            }
            let own: Option<i64> = transaction
                .query_row(
                    "SELECT id FROM messages m
                     WHERE account_id = ?1 AND message_id = ?2 AND message_id <> ''
                       AND remote_uid IS NULL
                       AND (mailbox = ?3 OR EXISTS (SELECT 1 FROM outbox o
                                                    WHERE o.message = m.id AND o.kind = 'move'))
                     LIMIT 1",
                    params![account_id, message.message_id, message.mailbox],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = own {
                set_place(&transaction, id, Some((path, uid)))?;
                continue;
            }
            message.remote_id = remote_id(path, uid);
            let id = insert_message(&transaction, account_id, &message)?;
            set_place(&transaction, id, Some((path, uid)))?;
            added.push(id);
        }
        transaction.commit()?;
        Ok(added)
    }

    /// Takes over marks from the server, except where a local change still waits to be sent.
    /// Returns how many messages changed.
    pub fn apply_remote_marks(&self, marks: &[KnownMessage]) -> Result<usize> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut changed = 0;
        for mark in marks {
            changed += transaction
                .prepare_cached(
                    "UPDATE messages SET unread = ?2, starred = ?3
                     WHERE id = ?1 AND (unread <> ?2 OR starred <> ?3)
                       AND NOT EXISTS (SELECT 1 FROM outbox WHERE message = ?1 AND kind = 'marks')",
                )?
                .execute(params![mark.id, mark.unread, mark.starred])?;
        }
        transaction.commit()?;
        Ok(changed)
    }

    /// Deletes messages that the server no longer has at the given place.
    pub fn remove_remote_messages(&self, account_id: i64, path: &str, uids: &[u32]) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        for uid in uids {
            // A draft with unsaved changes is uploaded again instead.
            transaction.execute(
                "UPDATE messages SET remote_folder = NULL, remote_uid = NULL,
                        remote_id = 'local-' || lower(hex(randomblob(16)))
                 WHERE account_id = ?1 AND remote_folder = ?2 AND remote_uid = ?3
                   AND EXISTS (SELECT 1 FROM outbox o
                               WHERE o.message = messages.id AND o.kind = 'draft')",
                params![account_id, path, uid],
            )?;
            transaction.execute(
                "DELETE FROM messages WHERE account_id = ?1 AND remote_folder = ?2 AND remote_uid = ?3",
                params![account_id, path, uid],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Notes where a message is on the server now, or that this is not known yet. With
    /// `delete_old`, the copy at the earlier place is deleted.
    pub fn set_remote_place(
        &self,
        id: i64,
        place: Option<(&str, u32)>,
        delete_old: bool,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        if delete_old {
            outbox::add_deletion(&transaction, id, 0)?;
        }
        if let Some((path, uid)) = place {
            // A sync may have been faster and stored the message a second time.
            transaction.execute(
                "DELETE FROM messages WHERE remote_folder = ?2 AND remote_uid = ?3 AND id <> ?1
                 AND account_id = (SELECT account_id FROM messages WHERE id = ?1)",
                params![id, path, uid],
            )?;
        }
        set_place(&transaction, id, place)?;
        transaction.commit()?;
        Ok(())
    }

    /// Messages that are on the server, by the first part of their place.
    pub fn placed_messages(&self, account_id: i64) -> Result<HashMap<String, i64>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT remote_folder, id FROM messages
             WHERE account_id = ?1 AND remote_uid IS NOT NULL",
        )?;
        let rows = statement.query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Takes over marks and mailboxes, except where a local change still waits to be sent. Returns
    /// how many messages changed.
    pub fn apply_remote_states(&self, states: &[RemoteState]) -> Result<usize> {
        let marks: Vec<_> = states
            .iter()
            .map(|state| KnownMessage {
                id: state.id,
                unread: state.unread,
                starred: state.starred,
            })
            .collect();
        let mut changed = self.apply_remote_marks(&marks)?;
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        for state in states {
            let current: Option<String> = transaction
                .prepare_cached(
                    "SELECT mailbox FROM messages WHERE id = ?1
                     AND NOT EXISTS (SELECT 1 FROM outbox WHERE message = ?1 AND kind = 'move')",
                )?
                .query_row([state.id], |row| row.get(0))
                .optional()?;
            if let (Some(current), Some(first)) = (current, state.mailboxes.first())
                && !state.mailboxes.contains(&current)
            {
                changed += transaction.execute(
                    "UPDATE messages SET mailbox = ?2 WHERE id = ?1",
                    params![state.id, first],
                )?;
            }
        }
        transaction.commit()?;
        Ok(changed)
    }

    /// Follows a new name on the server, so that nothing has to be downloaded again. `renamed` has
    /// the old path, the new path and the new mailbox of each folder.
    pub fn rename_remote_folders(
        &self,
        account_id: i64,
        renamed: &[(String, String, String)],
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        for (old, new, place) in renamed {
            // Messages on their way into the folder are still at another path.
            transaction.execute(
                "UPDATE messages SET mailbox = ?3 WHERE account_id = ?1 AND mailbox =
                     (SELECT mailbox FROM remote_folders WHERE account_id = ?1 AND path = ?2)",
                params![account_id, old, place],
            )?;
            transaction.execute(
                "UPDATE messages SET remote_folder = ?3 WHERE account_id = ?1 AND remote_folder = ?2",
                params![account_id, old, new],
            )?;
            transaction.execute(
                "UPDATE remote_folders SET path = ?3, mailbox = ?4
                 WHERE account_id = ?1 AND path = ?2",
                params![account_id, old, new, place],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Moves messages along when their folder gets another name.
    pub fn rename_mailbox(&self, account_id: i64, old: &str, new: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE messages SET mailbox = ?3 WHERE account_id = ?1 AND mailbox = ?2",
            params![account_id, old, new],
        )?;
        Ok(())
    }

    /// Takes over the Message-ID and the thread that the server gave a message of this device.
    /// `message` names it by `own_message_id`.
    pub fn adopt_message(&self, account_id: i64, message: &NewMessage) -> Result<()> {
        adopt(&self.lock(), account_id, message)?;
        Ok(())
    }

    /// When the oldest message of a mailbox arrived.
    pub fn oldest_message_at(&self, account_id: i64, mailbox: &str) -> Result<Option<Timestamp>> {
        Ok(self.lock().query_row(
            "SELECT min(received_at) FROM messages WHERE account_id = ?1 AND remote_uid IS NOT NULL
             AND (mailbox = ?2 OR (?2 = 'starred' AND starred))",
            params![account_id, mailbox],
            |row| row.get(0),
        )?)
    }

    pub fn set_mail_cursor(&self, account_id: i64, cursor: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE accounts SET mail_cursor = ?2 WHERE id = ?1",
            params![account_id, cursor],
        )?;
        Ok(())
    }

    pub fn message_ids(&self, account_id: i64) -> Result<Vec<i64>> {
        let connection = self.lock();
        let mut statement = connection.prepare("SELECT id FROM messages WHERE account_id = ?1")?;
        let rows = statement.query_map([account_id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn remote_place(&self, id: i64) -> Result<Option<(String, u32)>> {
        self.lock()
            .query_row(
                "SELECT remote_folder, remote_uid FROM messages WHERE id = ?1",
                [id],
                |row| outbox::remote(row, 0),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// Message-ID and hidden recipients.
    pub fn outgoing_headers(&self, id: i64) -> Result<(String, String)> {
        self.lock()
            .query_row(
                "SELECT message_id, bcc FROM messages WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// Names of all local files that messages use.
    pub fn draft_files(&self) -> Result<HashSet<String>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT json_extract(a.value, '$.file') FROM messages, json_each(attachments) a
             WHERE attachments LIKE '%\"file\"%'",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, Option<String>>(0))?;
        Ok(rows
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect())
    }

    pub fn set_message_id(&self, id: i64, message_id: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE messages SET message_id = ?2 WHERE id = ?1",
            params![id, message_id],
        )?;
        Ok(())
    }

    /// Replaces the text and attachments, after more of the message has been downloaded.
    pub fn replace_content(&self, id: i64, message: &NewMessage) -> Result<()> {
        self.lock().execute(
            "UPDATE messages SET body_html = ?2, attachments = ?3 WHERE id = ?1",
            params![id, message.body_html, to_json(&message.attachments)],
        )?;
        Ok(())
    }

    pub fn set_attachments(&self, id: i64, attachments: &[Attachment]) -> Result<()> {
        self.lock().execute(
            "UPDATE messages SET attachments = ?2 WHERE id = ?1",
            params![id, to_json(attachments)],
        )?;
        Ok(())
    }

    /// Message-IDs that an answer to a message must mention, oldest first.
    pub fn answer_references(&self, draft_id: i64) -> Result<Vec<String>> {
        let connection = self.lock();
        let quoted: Option<(i64, String)> = connection
            .query_row(
                "SELECT q.id, q.message_id FROM messages d JOIN messages q ON q.id = d.quoted_id
                 WHERE d.id = ?1 AND q.message_id <> ''",
                [draft_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((id, last)) = quoted else {
            return Ok(Vec::new());
        };
        // The references of the thread in the order in which their messages arrived.
        let mut list: Vec<String> = connection
            .prepare(
                "SELECT r.reference FROM message_refs r
                 LEFT JOIN messages m ON m.account_id = r.account_id AND m.message_id = r.reference
                 WHERE r.message = ?1 AND r.reference <> ?2
                 GROUP BY r.reference ORDER BY min(m.received_at)",
            )?
            .query_map(params![id, last], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        list.push(last);
        Ok(list)
    }

    /// Unread messages in the inbox among `ids`, newest first, that arrived after `since`.
    pub fn worth_a_notification(&self, ids: &[i64], since: Timestamp) -> Result<Vec<i64>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT m.received_at FROM messages m JOIN accounts a ON a.id = m.account_id
             WHERE m.id = ?1 AND m.mailbox = 'inbox' AND m.unread AND a.notify
               AND m.received_at >= ?2",
        )?;
        let mut found = Vec::new();
        for id in ids {
            let at: Option<Timestamp> = statement
                .query_row(params![id, since], |row| row.get(0))
                .optional()?;
            found.extend(at.map(|at| (at, *id)));
        }
        found.sort_unstable();
        Ok(found.into_iter().rev().map(|(_, id)| id).collect())
    }

    pub fn trust_images_from(&self, address: &str) -> Result<()> {
        self.lock().execute(
            "INSERT OR IGNORE INTO image_senders VALUES (lower(?1))",
            [address],
        )?;
        Ok(())
    }

    /// Whether the user wants to see remote images of the sender of a message.
    pub fn images_trusted(&self, message: i64) -> Result<bool> {
        Ok(self.lock().query_row(
            "SELECT EXISTS (SELECT 1 FROM messages m JOIN image_senders s
                            ON s.address = lower(m.sender_address)
                            WHERE m.id = ?1 AND m.mailbox NOT IN ('spam', 'trash'))",
            [message],
            |row| row.get(0),
        )?)
    }
}

/// Returns the row of the message, if it is known.
fn adopt(connection: &Connection, account_id: i64, message: &NewMessage) -> Result<Option<i64>> {
    let id: Option<i64> = connection
        .query_row(
            "UPDATE messages SET message_id = ?3, thread_id = coalesce(nullif(?4, ''), thread_id)
             WHERE id = (SELECT id FROM messages WHERE account_id = ?1 AND message_id = ?2
                         AND mailbox NOT IN ('drafts', 'outbox') LIMIT 1)
             RETURNING id",
            params![
                account_id,
                message.own_message_id,
                message.message_id,
                message.thread_id,
            ],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        connection.execute(
            "INSERT OR IGNORE INTO message_refs VALUES (?1, ?2, ?3)",
            params![id, account_id, message.message_id],
        )?;
    }
    Ok(id)
}

fn remote_id(path: &str, uid: u32) -> String {
    format!("{uid}@{path}")
}

fn set_place(connection: &Connection, id: i64, place: Option<(&str, u32)>) -> Result<()> {
    let (path, uid) = place.unzip();
    connection.execute(
        "UPDATE messages SET remote_folder = ?2, remote_uid = ?3,
                remote_id = coalesce(?4, 'local-' || lower(hex(randomblob(16)))) WHERE id = ?1",
        params![id, path, uid, place.map(|(path, uid)| remote_id(path, uid))],
    )?;
    Ok(())
}

fn forget_messages(connection: &Connection, account_id: i64, path: &str) -> Result<()> {
    connection.execute(
        "DELETE FROM messages WHERE account_id = ?1 AND remote_folder = ?2",
        params![account_id, path],
    )?;
    Ok(())
}

/// Whether the user deleted a message that the server still has.
fn is_deleted_here(connection: &Connection, account_id: i64, path: &str, uid: u32) -> Result<bool> {
    Ok(connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM outbox WHERE account_id = ?1 AND kind = 'delete'
                            AND payload = json_array(?2, ?3))",
        )?
        .query_row(params![account_id, path, uid], |row| row.get(0))?)
}
