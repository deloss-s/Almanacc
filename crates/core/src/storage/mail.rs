use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter, types::Type};

use super::{
    Database,
    outbox::{self, OperationKind},
    query::{self, Search},
};
use crate::{
    Error, Result,
    model::{
        Attachment, AttachmentSource, Conversation, Draft, Folder, FolderChange, MailChange,
        Message, MessageState, NewMessage, Recipient, ThreadRef, Timestamp, UnreadCount, mailbox,
    },
    sanitize::{RemoteImages, plain_text, sanitize},
};

/// How much text of a message the search can find.
const SEARCHABLE_CHARACTERS: usize = 100_000;
const KEPT_REFERENCES: usize = 30;

const MESSAGE_COLUMNS: &str = "id, account_id, mailbox, sender_name, sender_address, recipients, \
                               cc, subject, snippet, received_at, unread, starred, attachments, thread_id, \
                               reply_to";

/// Columns of a `Conversation`. The aggregates describe the whole thread, without deleted mail.
const CONVERSATION: &str = "
    SELECT m.account_id, m.thread_id, m.id, m.sender_name, m.sender_address, m.recipients,
           m.subject, m.snippet, m.received_at,
           count(t.id), max(t.unread), max(t.starred), 
           -- Images inside the text do not count.
           max(EXISTS (SELECT 1 FROM json_each(t.attachments) WHERE value ->> 'content_id' IS NULL))
    FROM messages m
    JOIN messages t ON t.account_id = m.account_id AND t.thread_id = m.thread_id
     AND (t.id = m.id OR t.mailbox NOT IN ('spam', 'trash', 'drafts'))";

/// Keeps only the newest message of each thread within the shown mailbox.
const NEWEST: &str = "
    NOT EXISTS (SELECT 1 FROM messages n
                WHERE n.account_id = m.account_id AND n.thread_id = m.thread_id
                  AND (n.received_at, n.id) > (m.received_at, m.id)
                  AND CASE WHEN ?1 = 'starred' THEN n.starred AND n.mailbox NOT IN ('spam', 'trash')
                           ELSE n.mailbox = ?1 END)";

impl Database {
    pub fn mail_cursor(&self, account_id: i64) -> Result<Option<String>> {
        self.lock()
            .query_row(
                "SELECT mail_cursor FROM accounts WHERE id = ?1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// Stores messages and the cursor in one transaction, so that a crash never loses either.
    /// Returns how many messages were not known before.
    pub fn apply_mail_changes(
        &self,
        account_id: i64,
        messages: &[NewMessage],
        cursor: &str,
    ) -> Result<i64> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let mut added = 0;
        {
            let mut exists = transaction
                .prepare("SELECT 1 FROM messages WHERE account_id = ?1 AND remote_id = ?2")?;
            for message in messages {
                if !exists.exists(params![account_id, message.remote_id])? {
                    added += 1;
                }
                insert_message(&transaction, account_id, message)?;
            }
            let updated = transaction.execute(
                "UPDATE accounts SET mail_cursor = ?2 WHERE id = ?1",
                params![account_id, cursor],
            )?;
            if updated == 0 {
                return Err(Error::NotFound);
            }
        }
        transaction.commit()?;
        Ok(added)
    }

    pub fn add_folder(&self, account_id: i64, name: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO folders (account_id, name) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
            params![account_id, name],
        )?;
        Ok(())
    }

    /// Changes a folder that exists only on this device.
    pub fn change_local_folder(&self, account_id: i64, change: &FolderChange) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let place = |name: &str| format!("{}{name}", mailbox::FOLDER);
        match change {
            FolderChange::Create { name } => {
                transaction.execute(
                    "INSERT INTO folders (account_id, name) VALUES (?1, ?2)",
                    params![account_id, name],
                )?;
            }
            FolderChange::Rename { name, to } => {
                for (table, column, old, new) in [
                    ("folders", "name", name.clone(), to.clone()),
                    ("messages", "mailbox", place(name), place(to)),
                ] {
                    transaction.execute(
                        &format!(
                            "UPDATE {table} SET {column} = ?3 || substr({column}, length(?2) + 1)
                             WHERE account_id = ?1 AND ({column} = ?2
                                 OR substr({column}, 1, length(?2) + 1) = ?2 || '/')"
                        ),
                        params![account_id, old, new],
                    )?;
                }
            }
            FolderChange::Delete { name } => {
                transaction.execute(
                    "DELETE FROM folders WHERE account_id = ?1 AND name = ?2",
                    params![account_id, name],
                )?;
                transaction.execute(
                    "UPDATE messages SET mailbox = ?3 WHERE account_id = ?1 AND mailbox = ?2",
                    params![account_id, place(name), mailbox::TRASH],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn folders(&self) -> Result<Vec<Folder>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT account_id, name FROM folders
             WHERE account_id IN (SELECT id FROM accounts WHERE mail) ORDER BY account_id, name",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Folder {
                account_id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn unread_counts(&self) -> Result<Vec<UnreadCount>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT account_id, mailbox, count(DISTINCT thread_id) FROM messages
             WHERE (unread OR mailbox = 'outbox')
               AND account_id IN (SELECT id FROM accounts WHERE mail) GROUP BY account_id, mailbox",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(UnreadCount {
                account_id: row.get(0)?,
                mailbox: row.get(1)?,
                unread: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Lists the threads of a mailbox, of one account or of all, newest first.
    pub fn conversations(
        &self,
        mailbox: &str,
        account_id: Option<i64>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Conversation>> {
        let connection = self.lock();
        let place = if mailbox == mailbox::STARRED {
            "m.starred AND m.mailbox NOT IN ('spam', 'trash')"
        } else {
            "m.mailbox = ?1"
        };
        let mut statement = connection.prepare(&format!(
            "{CONVERSATION}
             WHERE {place} AND (?2 IS NULL OR m.account_id = ?2) AND {NEWEST}
               AND m.account_id IN (SELECT id FROM accounts WHERE mail)
             GROUP BY m.id ORDER BY m.received_at DESC, m.id DESC LIMIT ?3 OFFSET ?4"
        ))?;
        let rows =
            statement.query_map(params![mailbox, account_id, limit, offset], conversation)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Finds threads with a message that fits the query. See `query.rs` for the operators.
    pub fn search(&self, text: &str, limit: u32) -> Result<Vec<Conversation>> {
        let Some(Search { conditions, values }) = query::search(text) else {
            return Ok(Vec::new());
        };
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "WITH matching AS (
                 SELECT x.id, x.account_id, x.thread_id,
                        row_number() OVER (PARTITION BY x.account_id, x.thread_id
                                           ORDER BY x.received_at DESC, x.id DESC) AS position
                 FROM messages x
                 WHERE x.account_id IN (SELECT id FROM accounts WHERE mail) AND {}),
             found AS (SELECT id FROM matching WHERE position = 1)
             {CONVERSATION}
             WHERE m.id IN (SELECT id FROM found)
             GROUP BY m.id ORDER BY m.received_at DESC, m.id DESC LIMIT {limit}",
            conditions.join(" AND ")
        ))?;
        let rows = statement.query_map(params_from_iter(values), conversation)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Messages of a thread, oldest first. Deleted ones appear only in their own mailbox.
    pub fn thread(&self, thread: &ThreadRef, mailbox: &str) -> Result<Vec<Message>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages
             WHERE account_id = ?1 AND thread_id = ?2
               AND (mailbox = ?3 OR (?3 NOT IN ('spam', 'trash')
                                     AND mailbox NOT IN ('spam', 'trash', 'drafts')))
             ORDER BY received_at, id"
        ))?;
        let rows = statement.query_map(
            params![thread.account_id, thread.thread_id, mailbox],
            message,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn newest_message(&self, account_id: i64) -> Result<Option<i64>> {
        Ok(self.lock().query_row(
            "SELECT max(id) FROM messages WHERE account_id = ?1",
            [account_id],
            |row| row.get(0),
        )?)
    }

    pub fn message(&self, id: i64) -> Result<Message> {
        find_message(&self.lock(), id)
    }

    /// Returns the body as received. It is untrusted: pass it through `sanitize` before display.
    pub fn message_body(&self, id: i64) -> Result<String> {
        self.lock()
            .query_row(
                "SELECT body_html FROM messages WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// Changes whole threads as seen from `mailbox`. Moving takes along only the messages of that
    /// mailbox, so that sent replies stay in Sent. Returns the earlier state of changed messages.
    pub fn change_threads(
        &self,
        threads: &[ThreadRef],
        mailbox: &str,
        change: &MailChange,
    ) -> Result<Vec<MessageState>> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let mut before = Vec::new();
        {
            let mut select = transaction.prepare(
                "SELECT id, mailbox, unread, starred FROM messages
                 WHERE account_id = ?1 AND thread_id = ?2 ORDER BY received_at DESC, id DESC",
            )?;
            for thread in threads {
                let rows =
                    select.query_map(params![thread.account_id, thread.thread_id], |row| {
                        Ok(MessageState {
                            id: row.get(0)?,
                            mailbox: row.get(1)?,
                            unread: row.get(2)?,
                            starred: row.get(3)?,
                        })
                    })?;
                for (index, state) in rows.enumerate() {
                    let old = state?;
                    let mut new = old.clone();
                    let shown = if mailbox == mailbox::STARRED {
                        ![
                            mailbox::SENT,
                            mailbox::DRAFTS,
                            mailbox::SPAM,
                            mailbox::TRASH,
                        ]
                        .contains(&old.mailbox.as_str())
                    } else {
                        old.mailbox == mailbox
                    };
                    if let (Some(target), true) = (&change.mailbox, shown) {
                        new.mailbox.clone_from(target);
                    }
                    new.unread = change.unread.unwrap_or(old.unread);
                    // One star marks the newest message; removing it clears the thread.
                    match change.starred {
                        Some(true) if index == 0 => new.starred = true,
                        Some(false) => new.starred = false,
                        _ => {}
                    }
                    // Mail on its way out stays as it is until it has left.
                    if new != old && old.mailbox != mailbox::OUTBOX {
                        write_state(&transaction, &new)?;
                        outbox::add_changes(&transaction, thread.account_id, &old, &new)?;
                        before.push(old);
                    }
                }
            }
        }
        transaction.commit()?;
        Ok(before)
    }

    /// Changes one message that a notification has told about. It moves only out of the inbox. The
    /// thread must fit too, because demo and real data can have the same ids.
    pub fn change_message(&self, id: i64, thread: &ThreadRef, change: &MailChange) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let message = find_message(&transaction, id)?;
        if message.account_id != thread.account_id || message.thread_id != thread.thread_id {
            return Err(Error::NotFound);
        }
        let old = MessageState {
            id,
            mailbox: message.mailbox,
            unread: message.unread,
            starred: message.starred,
        };
        let mut new = old.clone();
        if let Some(target) = &change.mailbox
            && old.mailbox == mailbox::INBOX
        {
            new.mailbox.clone_from(target);
        }
        new.unread = change.unread.unwrap_or(old.unread);
        new.starred = change.starred.unwrap_or(old.starred);
        if new != old && old.mailbox != mailbox::OUTBOX {
            write_state(&transaction, &new)?;
            outbox::add_changes(&transaction, thread.account_id, &old, &new)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Undoes `change_threads`.
    pub fn restore_messages(&self, states: &[MessageState]) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for state in states {
            let Ok(current) = find_message(&transaction, state.id) else {
                continue;
            };
            write_state(&transaction, state)?;
            let old = MessageState {
                id: current.id,
                mailbox: current.mailbox,
                unread: current.unread,
                starred: current.starred,
            };
            outbox::add_changes(&transaction, current.account_id, &old, state)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Creates or updates a draft and returns its id.
    pub fn save_draft(&self, draft: &Draft, now: Timestamp) -> Result<i64> {
        let mut guard = self.lock();
        let connection = guard.transaction()?;
        let (sender_name, sender_address): (String, String) = connection
            .query_row(
                "SELECT name, address FROM accounts WHERE id = ?1",
                [draft.account_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        let id = match draft.id {
            Some(id) => {
                let account: Option<i64> = connection
                    .query_row(
                        "SELECT account_id FROM messages WHERE id = ?1 AND mailbox = 'drafts'",
                        [id],
                        |row| row.get(0),
                    )
                    .optional()?;
                // The other account must not keep a copy.
                if account.is_some_and(|account| account != draft.account_id) {
                    outbox::add_deletion(&connection, id, now)?;
                    connection.execute("DELETE FROM outbox WHERE message = ?1", [id])?;
                    outbox::forget_place(&connection, id)?;
                }
                id
            }
            None => {
                connection.execute(
                    "INSERT INTO messages (account_id, remote_id, thread_id, mailbox, sender_name,
                                           sender_address, subject, snippet, body_html,
                                           received_at, unread)
                     VALUES (?1, 'local-' || lower(hex(randomblob(16))), '', 'drafts', '', '', '',
                             '', '', ?2, 0)",
                    params![draft.account_id, now],
                )?;
                connection.last_insert_rowid()
            }
        };
        let updated = connection.execute(
            "UPDATE messages SET account_id = ?2, sender_name = ?3, sender_address = ?4,
                    recipients = ?5, cc = ?6, bcc = ?7, subject = ?8, snippet = ?9,
                    body_html = ?10, attachments = ?11, quoted_id = ?12, received_at = ?13,
                    body_text = ?14,
                    thread_id = coalesce(
                        (SELECT q.thread_id FROM messages q
                         WHERE q.id = ?12 AND q.account_id = ?2), nullif(thread_id, ''), remote_id)
             WHERE id = ?1 AND mailbox = 'drafts'",
            params![
                id,
                draft.account_id,
                sender_name,
                sender_address,
                draft.to,
                draft.cc,
                draft.bcc,
                draft.subject,
                plain_text(&draft.html, 200),
                draft.html,
                to_json(&draft.attachments),
                draft.quoted_id,
                now,
                plain_text(&draft.html, SEARCHABLE_CHARACTERS),
            ],
        )?;
        if updated == 0 {
            return Err(Error::NotFound);
        }
        outbox::add(
            &connection,
            draft.account_id,
            id,
            OperationKind::Draft,
            now,
            now + outbox::DRAFT_DELAY,
        )?;
        connection.commit()?;
        Ok(id)
    }

    /// Returns a draft for editing, with safe HTML.
    pub fn draft(&self, id: i64) -> Result<Draft> {
        self.lock()
            .query_row(
                "SELECT id, account_id, recipients, cc, bcc, subject, body_html, attachments,
                        quoted_id
                 FROM messages WHERE id = ?1 AND mailbox = 'drafts'",
                [id],
                |row| {
                    let html: String = row.get(6)?;
                    let mut attachments = attachments(row, 7)?;
                    for (index, attachment) in attachments.iter_mut().enumerate() {
                        // The editor cannot show such images in the text, so they become files.
                        attachment.content_id = None;
                        // The draft comes from the server, which has the content.
                        if attachment.file.is_none() && attachment.source.is_none() {
                            attachment.source = Some(AttachmentSource { message: id, index });
                        }
                    }
                    Ok(Draft {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        to: row.get(2)?,
                        cc: row.get(3)?,
                        bcc: row.get(4)?,
                        subject: row.get(5)?,
                        html: sanitize(&html, RemoteImages::Block, None).html,
                        attachments,
                        quoted_id: row.get(8)?,
                    })
                },
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// Forgets what the server has just deleted from the trash. What was put there in the meantime
    /// still has to be moved on the server, so it stays.
    pub fn empty_trash(&self, account_id: i64) -> Result<()> {
        self.lock().execute(
            "DELETE FROM messages WHERE account_id = ?1 AND mailbox = 'trash'
             AND NOT EXISTS (SELECT 1 FROM outbox o
                             WHERE o.message = messages.id AND o.kind = 'move')",
            [account_id],
        )?;
        Ok(())
    }

    pub fn delete_draft(&self, id: i64, now: Timestamp) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        outbox::add_deletion(&transaction, id, now)?;
        transaction.execute(
            "DELETE FROM messages WHERE id = ?1 AND mailbox = 'drafts'",
            [id],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Puts a draft into the outbox, from which it leaves at `send_at`. `message_id` must be new
    /// and is kept through all attempts.
    pub fn queue_draft(
        &self,
        id: i64,
        message_id: &str,
        now: Timestamp,
        send_at: Timestamp,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let draft = find_message(&transaction, id)?;
        if draft.mailbox != mailbox::DRAFTS {
            return Err(Error::NotFound);
        }
        let bcc: String =
            transaction.query_row("SELECT bcc FROM messages WHERE id = ?1", [id], |row| {
                row.get(0)
            })?;
        if [&draft.recipients, &draft.cc, &bcc]
            .iter()
            .all(|list| list.trim().is_empty())
        {
            return Err(Error::Invalid("add at least one recipient"));
        }
        // The copy among the drafts of the server is no longer needed.
        outbox::add_deletion(&transaction, id, now)?;
        transaction.execute("DELETE FROM outbox WHERE message = ?1", [id])?;
        outbox::forget_place(&transaction, id)?;
        transaction.execute(
            "UPDATE messages SET mailbox = 'outbox', message_id = ?2, received_at = ?3
             WHERE id = ?1",
            params![id, message_id, now],
        )?;
        add_quoted_images(&transaction, &draft)?;
        let quoted: Option<String> = transaction
            .query_row(
                "SELECT q.message_id FROM messages d JOIN messages q ON q.id = d.quoted_id
                 WHERE d.id = ?1 AND q.account_id = d.account_id AND q.message_id <> ''",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        let account = draft.account_id;
        join_thread(
            &transaction,
            account,
            id,
            message_id,
            &Vec::from_iter(quoted),
        )?;
        outbox::add(&transaction, account, id, OperationKind::Send, now, send_at)?;
        transaction.commit()?;
        Ok(())
    }

    /// Takes a message back to the drafts. Returns false when it is too late.
    pub fn cancel_send(&self, id: i64, now: Timestamp) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let removed = transaction.execute(
            "DELETE FROM outbox WHERE message = ?1 AND kind = 'send' AND NOT taken AND NOT uncertain",
            [id],
        )?;
        if removed == 0 {
            return Ok(false);
        }
        outbox::return_to_drafts(&transaction, id, now)?;
        transaction.commit()?;
        Ok(true)
    }

    /// The text of an outgoing message together with the message that it answers.
    pub fn outgoing_html(&self, id: i64) -> Result<String> {
        outgoing_html(&self.lock(), id)
    }

    /// Suggests people for a message: contacts first, then senders of received mail.
    pub fn recipients(&self, text: &str, limit: u32) -> Result<Vec<Recipient>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT max(name), address FROM (
                 SELECT trim(c.card ->> 'givenName' || ' ' || (c.card ->> 'familyName')) AS name,
                        trim(e.value ->> 'value') AS address, 1000000 AS weight
                 FROM contacts c JOIN accounts a ON a.id = c.account_id,
                      json_each(c.card, '$.emails') e
                 WHERE a.contacts AND c.change IS NOT 'delete'
                 UNION ALL
                 SELECT max(sender_name), sender_address, count(*) FROM messages
                 WHERE mailbox NOT IN ('spam', 'trash', 'sent', 'drafts', 'outbox')
                 GROUP BY lower(sender_address)
             )
             WHERE instr(lower(name), lower(?1)) OR instr(lower(address), lower(?1))
             GROUP BY lower(address) ORDER BY sum(weight) DESC, name LIMIT ?2",
        )?;
        let rows = statement.query_map(params![text, limit], |row| {
            Ok(Recipient {
                name: row.get(0)?,
                address: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// The quoted message keeps its images only if they travel along.
fn add_quoted_images(connection: &Connection, draft: &Message) -> Result<()> {
    let quoted: Option<(i64, Vec<Attachment>)> = connection
        .query_row(
            "SELECT q.id, q.attachments FROM messages d JOIN messages q ON q.id = d.quoted_id
             WHERE d.id = ?1",
            [draft.id],
            |row| Ok((row.get(0)?, attachments(row, 1)?)),
        )
        .optional()?;
    let Some((message, images)) = quoted else {
        return Ok(());
    };
    let mut all = draft.attachments.clone();
    for (index, mut image) in images.into_iter().enumerate() {
        let is_new = |id: &String| {
            all.iter()
                .all(|other| other.content_id.as_ref() != Some(id))
        };
        if image.content_id.as_ref().is_some_and(is_new) {
            image.source = Some(AttachmentSource { message, index });
            all.push(image);
        }
    }
    connection.execute(
        "UPDATE messages SET attachments = ?2 WHERE id = ?1",
        params![draft.id, to_json(&all)],
    )?;
    Ok(())
}

pub(super) fn outgoing_html(connection: &Connection, id: i64) -> Result<String> {
    let (html, name, quoted): (String, Option<String>, Option<String>) = connection
        .query_row(
            "SELECT d.body_html, q.sender_name, q.body_html FROM messages d
             LEFT JOIN messages q ON q.id = d.quoted_id
              -- The text of a sent message has the quote already.
              AND d.mailbox IN ('drafts', 'outbox')
             WHERE d.id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    let quote = quoted.map_or(String::new(), |body| {
        format!(
            "<p>{}:</p><blockquote>{}</blockquote>",
            ammonia::clean_text(&name.unwrap_or_default()),
            // The recipient gets the message as it was, with its images.
            sanitize(&body, RemoteImages::Allow, Some("cid:")).html
        )
    });
    Ok(html + &quote)
}

pub(super) fn find_message(connection: &Connection, id: i64) -> Result<Message> {
    connection
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?1"),
            [id],
            message,
        )
        .optional()?
        .ok_or(Error::NotFound)
}

pub(super) fn write_state(
    connection: &Connection,
    state: &MessageState,
) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE messages SET mailbox = ?2, unread = ?3, starred = ?4 WHERE id = ?1",
        params![state.id, state.mailbox, state.unread, state.starred],
    )
}

pub(super) fn to_json(attachments: &[Attachment]) -> String {
    serde_json::to_string(attachments).expect("attachments have only strings and numbers")
}

pub(super) fn attachments(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<Attachment>> {
    let json: String = row.get(column)?;
    serde_json::from_str(&json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get(0)?,
        account_id: row.get(1)?,
        mailbox: row.get(2)?,
        sender_name: row.get(3)?,
        sender_address: row.get(4)?,
        recipients: row.get(5)?,
        cc: row.get(6)?,
        subject: row.get(7)?,
        snippet: row.get(8)?,
        received_at: row.get(9)?,
        unread: row.get(10)?,
        starred: row.get(11)?,
        attachments: attachments(row, 12)?,
        thread_id: row.get(13)?,
        reply_to: row.get(14)?,
    })
}

fn conversation(row: &Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        account_id: row.get(0)?,
        thread_id: row.get(1)?,
        message_id: row.get(2)?,
        sender_name: row.get(3)?,
        sender_address: row.get(4)?,
        recipients: row.get(5)?,
        subject: row.get(6)?,
        snippet: row.get(7)?,
        received_at: row.get(8)?,
        message_count: row.get(9)?,
        unread: row.get(10)?,
        starred: row.get(11)?,
        has_attachments: row.get(12)?,
    })
}

/// Inserts a message, or updates the one with the same remote id. Returns the row id.
pub(super) fn insert_message(
    connection: &Connection,
    account_id: i64,
    message: &NewMessage,
) -> Result<i64> {
    let id = connection.query_row(
        "INSERT INTO messages (account_id, remote_id, thread_id, mailbox, sender_name,
                               sender_address, recipients, cc, subject, snippet, body_html,
                               body_text, message_id, received_at, unread, starred, attachments, bcc,
                               reply_to)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 ?19)
         ON CONFLICT (account_id, remote_id) DO UPDATE SET
             mailbox = excluded.mailbox,
             sender_name = excluded.sender_name,
             sender_address = excluded.sender_address,
             recipients = excluded.recipients,
             cc = excluded.cc,
             subject = excluded.subject,
             snippet = excluded.snippet,
             body_html = excluded.body_html,
             body_text = excluded.body_text,
             message_id = excluded.message_id,
             received_at = excluded.received_at,
             unread = excluded.unread,
             starred = excluded.starred,
             attachments = excluded.attachments,
             bcc = excluded.bcc,
             reply_to = excluded.reply_to
         RETURNING id",
        params![
            account_id,
            message.remote_id,
            message.thread_id,
            message.mailbox,
            message.sender_name,
            message.sender_address,
            message.recipients,
            message.cc,
            message.subject,
            message.snippet,
            message.body_html,
            plain_text(&message.body_html, SEARCHABLE_CHARACTERS),
            message.message_id,
            message.received_at,
            message.unread,
            message.starred,
            to_json(&message.attachments),
            message.bcc,
            message.reply_to,
        ],
        |row| row.get(0),
    )?;
    if message.thread_id.is_empty() {
        join_thread(
            connection,
            account_id,
            id,
            &message.message_id,
            &message.references,
        )?;
    }
    Ok(id)
}

/// Puts a message into the thread of the messages that it mentions or that mention it.
pub(super) fn join_thread(
    connection: &Connection,
    account_id: i64,
    id: i64,
    message_id: &str,
    references: &[String],
) -> Result<()> {
    let own = Some(message_id).filter(|own| !own.is_empty());
    // The newest references are last. A few of them connect a thread as well as all.
    let recent = references.iter().rev().take(KEPT_REFERENCES);
    let mut insert =
        connection.prepare_cached("INSERT OR IGNORE INTO message_refs VALUES (?1, ?2, ?3)")?;
    for reference in own.into_iter().chain(recent.map(String::as_str)) {
        insert.execute(params![id, account_id, reference])?;
    }
    let threads: Vec<String> = connection
        .prepare_cached(
            "SELECT m.thread_id FROM message_refs mine
             JOIN message_refs other
               ON other.account_id = mine.account_id AND other.reference = mine.reference
             JOIN messages m ON m.id = other.message
             WHERE mine.message = ?1 AND m.thread_id <> ''
             GROUP BY m.thread_id ORDER BY min(m.id)",
        )?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let thread = threads.first().cloned().unwrap_or_else(|| format!("t{id}"));
    connection.execute(
        "UPDATE messages SET thread_id = ?2 WHERE id = ?1",
        params![id, thread],
    )?;
    for other in threads.iter().skip(1) {
        connection.execute(
            "UPDATE messages SET thread_id = ?3 WHERE account_id = ?1 AND thread_id = ?2",
            params![account_id, other, thread],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(remote_id: &str, thread: &str, place: &str, received_at: Timestamp) -> NewMessage {
        NewMessage {
            remote_id: remote_id.into(),
            thread_id: thread.into(),
            mailbox: place.into(),
            sender_name: "Zoë Example".into(),
            sender_address: "zoe@example.com".into(),
            subject: format!("Subject {remote_id}"),
            snippet: "Hello".into(),
            body_html: "<p>Hello</p><img src=x onerror=alert(1)>".into(),
            received_at,
            unread: true,
            ..NewMessage::default()
        }
    }

    fn with(messages: &[NewMessage]) -> (Database, i64) {
        let database = Database::open_in_memory().unwrap();
        let account = database
            .ensure_account("demo", "Me", "me@example.com", "#0b57d0")
            .unwrap();
        database.apply_mail_changes(account, messages, "a").unwrap();
        (database, account)
    }

    fn thread(account_id: i64, id: &str) -> ThreadRef {
        ThreadRef {
            account_id,
            thread_id: id.into(),
        }
    }

    #[test]
    fn repeated_changes_update_instead_of_duplicating() {
        let (database, account) = with(&[new("1", "1", "inbox", 10)]);
        let mut changed = new("1", "1", "inbox", 10);
        changed.subject = "Fresh".into();
        let second = [changed, new("2", "2", "inbox", 20)];
        assert_eq!(
            database.apply_mail_changes(account, &second, "b").unwrap(),
            1
        );

        let subjects: Vec<_> = database
            .conversations("inbox", None, 10, 0)
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect();
        assert_eq!(subjects, ["Subject 2", "Fresh"]);
        assert_eq!(database.mail_cursor(account).unwrap().as_deref(), Some("b"));
        // The search index follows updates.
        assert_eq!(database.search("subject", 10).unwrap().len(), 1);
        assert_eq!(database.search("fresh", 10).unwrap().len(), 1);
    }

    #[test]
    fn search_ignores_case_and_accents_and_accepts_any_input() {
        let mut russian = new("1", "1", "inbox", 1);
        russian.subject = "Счёт за март".into();
        let (database, _) = with(&[russian, new("2", "2", "trash", 2)]);
        for query in ["ZOE", "zoë", "счёт", "Счё", "март example.com"] {
            assert_eq!(database.search(query, 10).unwrap().len(), 1, "{query}");
        }
        for query in ["", "  ", "\"", "missing", "a OR", "NEAR(", "*", "subject:"] {
            assert!(database.search(query, 10).unwrap().is_empty(), "{query}");
        }
    }

    #[test]
    fn a_thread_is_one_conversation() {
        let (database, account) = with(&[
            new("1", "t", "inbox", 1),
            new("2", "t", "sent", 2),
            new("3", "t", "inbox", 3),
            new("4", "t", "trash", 4),
            new("5", "u", "inbox", 2),
        ]);
        let list = database.conversations("inbox", None, 10, 0).unwrap();
        let rows: Vec<_> = list
            .iter()
            .map(|c| (c.subject.as_str(), c.message_count))
            .collect();
        assert_eq!(rows, [("Subject 3", 3), ("Subject 5", 1)]);
        assert_eq!(
            database
                .thread(&thread(account, "t"), "inbox")
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            database
                .thread(&thread(account, "t"), "trash")
                .unwrap()
                .len(),
            1
        );
        assert!(
            database
                .conversations("inbox", Some(account + 1), 10, 0)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn moving_keeps_sent_replies_and_can_be_undone() {
        let (database, account) = with(&[new("1", "t", "inbox", 1), new("2", "t", "sent", 2)]);
        let change = MailChange {
            mailbox: Some("archive".into()),
            ..MailChange::default()
        };
        let before = database
            .change_threads(&[thread(account, "t")], "inbox", &change)
            .unwrap();
        assert_eq!(before.len(), 1);
        assert!(
            database
                .conversations("inbox", None, 10, 0)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            database.conversations("sent", None, 10, 0).unwrap().len(),
            1
        );

        database.restore_messages(&before).unwrap();
        assert_eq!(
            database.conversations("inbox", None, 10, 0).unwrap().len(),
            1
        );
    }

    #[test]
    fn a_notification_changes_only_its_own_message() {
        let (database, account) = with(&[new("1", "t", "inbox", 1), new("2", "t", "inbox", 2)]);
        let own = thread(account, "t");
        let messages = database.thread(&own, "inbox").unwrap();
        let (first, second) = (messages[0].id, messages[1].id);
        let delete = MailChange {
            mailbox: Some("trash".into()),
            ..MailChange::default()
        };
        // The same id in other data.
        assert!(
            database
                .change_message(second, &thread(account, "other"), &delete)
                .is_err()
        );
        database.change_message(second, &own, &delete).unwrap();
        assert_eq!(database.message(second).unwrap().mailbox, "trash");
        assert_eq!(database.message(first).unwrap().mailbox, "inbox");

        let archive = MailChange {
            mailbox: Some("archive".into()),
            ..MailChange::default()
        };
        // It is not in the inbox any more.
        database.change_message(second, &own, &archive).unwrap();
        assert_eq!(database.message(second).unwrap().mailbox, "trash");

        let read = MailChange {
            unread: Some(false),
            ..MailChange::default()
        };
        database.change_message(first, &own, &read).unwrap();
        assert!(!database.message(first).unwrap().unread);
        assert_eq!(database.message(first).unwrap().mailbox, "inbox");
    }

    #[test]
    fn stars_and_read_state_apply_to_the_thread() {
        let (database, account) = with(&[new("1", "t", "inbox", 1), new("2", "t", "inbox", 2)]);
        let threads = [thread(account, "t")];
        let on = MailChange {
            starred: Some(true),
            unread: Some(false),
            ..MailChange::default()
        };
        database.change_threads(&threads, "inbox", &on).unwrap();
        assert!(database.unread_counts().unwrap().is_empty());
        let starred = database.conversations("starred", None, 10, 0).unwrap();
        assert_eq!(starred.len(), 1);
        assert_eq!(starred[0].subject, "Subject 2");

        let off = MailChange {
            starred: Some(false),
            ..MailChange::default()
        };
        database.change_threads(&threads, "starred", &off).unwrap();
        assert!(
            database
                .conversations("starred", None, 10, 0)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_reply_is_saved_sent_and_quoted_safely() {
        let (database, account) = with(&[new("1", "t", "inbox", 1)]);
        let original = database.conversations("inbox", None, 1, 0).unwrap()[0].message_id;
        let mut draft = Draft {
            account_id: account,
            html: "<p>Sure &amp; <b>thanks</b></p><script>x</script>".into(),
            quoted_id: Some(original),
            ..Draft::default()
        };
        let id = database.save_draft(&draft, 5).unwrap();
        assert!(matches!(
            database.queue_draft(id, "a@b", 6, 6),
            Err(Error::Invalid(_))
        ));
        assert_eq!(
            database.draft(id).unwrap().html,
            "<p>Sure &amp; <b>thanks</b></p>"
        );
        assert_eq!(
            database.conversations("inbox", None, 1, 0).unwrap()[0].message_count,
            1
        );

        draft.id = Some(id);
        draft.to = "zoe@example.com".into();
        assert_eq!(database.save_draft(&draft, 6).unwrap(), id);
        database.queue_draft(id, "a@b", 7, 7).unwrap();
        let operation = database.take_operation(account, 7).unwrap().unwrap();
        database.mark_delivered(account, &operation, 7).unwrap();
        assert!(database.draft(id).is_err());
        let messages = database.thread(&thread(account, "t"), "inbox").unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].snippet, "Sure & thanks");
        let body = database.message_body(id).unwrap();
        assert!(body.contains("<blockquote><p>Hello</p>") && !body.contains("onerror"));
        // A sent message is no longer a draft, so it can be neither edited nor sent again.
        assert!(database.save_draft(&draft, 8).is_err());
        assert!(database.queue_draft(id, "a@b", 8, 8).is_err());
    }

    #[test]
    fn recipients_come_from_received_mail() {
        let (database, _) = with(&[new("1", "1", "inbox", 1), new("2", "2", "spam", 1)]);
        assert_eq!(database.recipients("EXAM", 5).unwrap().len(), 1);
        assert!(database.recipients("%", 5).unwrap().is_empty());
    }

    #[test]
    fn changes_for_a_missing_account_are_rejected() {
        let database = Database::open_in_memory().unwrap();
        assert!(database.apply_mail_changes(7, &[], "a").is_err());
        assert!(matches!(database.mail_cursor(7), Err(Error::NotFound)));
    }
}
