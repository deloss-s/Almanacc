use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use super::Database;
use crate::{
    Error, Result,
    model::{
        Attachment, Contact, Conversation, Draft, Folder, MailChange, Message, MessageState,
        NewMessage, ThreadRef, Timestamp, UnreadCount, mailbox,
    },
    sanitize::{RemoteImages, plain_text, sanitize},
};

const MESSAGE_COLUMNS: &str = "id, account_id, mailbox, sender_name, sender_address, recipients, \
                               subject, snippet, received_at, unread, starred, attachments";

/// Columns of a `Conversation`. The aggregates describe the whole thread, without deleted mail.
const CONVERSATION: &str = "
    SELECT m.account_id, m.thread_id, m.id, m.sender_name, m.sender_address, m.recipients,
           m.subject, m.snippet, m.received_at,
           count(t.id), max(t.unread), max(t.starred), max(t.attachments <> '[]')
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
            let mut upsert = transaction.prepare(
                "INSERT INTO messages (account_id, remote_id, thread_id, mailbox, sender_name,
                                       sender_address, recipients, subject, snippet, body_html,
                                       received_at, unread, starred, attachments)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT (account_id, remote_id) DO UPDATE SET
                     thread_id = excluded.thread_id,
                     mailbox = excluded.mailbox,
                     sender_name = excluded.sender_name,
                     sender_address = excluded.sender_address,
                     recipients = excluded.recipients,
                     subject = excluded.subject,
                     snippet = excluded.snippet,
                     body_html = excluded.body_html,
                     received_at = excluded.received_at,
                     unread = excluded.unread,
                     starred = excluded.starred,
                     attachments = excluded.attachments",
            )?;
            for message in messages {
                if !exists.exists(params![account_id, message.remote_id])? {
                    added += 1;
                }
                upsert.execute(params![
                    account_id,
                    message.remote_id,
                    message.thread_id,
                    message.mailbox,
                    message.sender_name,
                    message.sender_address,
                    message.recipients,
                    message.subject,
                    message.snippet,
                    message.body_html,
                    message.received_at,
                    message.unread,
                    message.starred,
                    to_json(&message.attachments),
                ])?;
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

    pub fn folders(&self) -> Result<Vec<Folder>> {
        let connection = self.lock();
        let mut statement =
            connection.prepare("SELECT account_id, name FROM folders ORDER BY account_id, name")?;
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
             WHERE unread GROUP BY account_id, mailbox",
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
             GROUP BY m.id ORDER BY m.received_at DESC, m.id DESC LIMIT ?3 OFFSET ?4"
        ))?;
        let rows =
            statement.query_map(params![mailbox, account_id, limit, offset], conversation)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Finds threads with a message that contains every word of `query`; the last word may be
    /// incomplete. Spam and trash are left out.
    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<Conversation>> {
        let Some(expression) = fts_expression(query) else {
            return Ok(Vec::new());
        };
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "WITH found AS (
                 SELECT max(x.id) AS id FROM messages_fts f JOIN messages x ON x.id = f.rowid
                 WHERE messages_fts MATCH ?1 AND x.mailbox NOT IN ('spam', 'trash')
                 GROUP BY x.account_id, x.thread_id)
             {CONVERSATION}
             WHERE m.id IN (SELECT id FROM found)
             GROUP BY m.id ORDER BY m.received_at DESC, m.id DESC LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![expression, limit], conversation)?;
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
                    if new != old {
                        write_state(&transaction, &new)?;
                        before.push(old);
                    }
                }
            }
        }
        transaction.commit()?;
        Ok(before)
    }

    /// Undoes `change_threads`.
    pub fn restore_messages(&self, states: &[MessageState]) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for state in states {
            write_state(&transaction, state)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Creates or updates a draft and returns its id.
    pub fn save_draft(&self, draft: &Draft, now: Timestamp) -> Result<i64> {
        let connection = self.lock();
        let (sender_name, sender_address): (String, String) = connection
            .query_row(
                "SELECT name, address FROM accounts WHERE id = ?1",
                [draft.account_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        let id = match draft.id {
            Some(id) => id,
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
                    thread_id = coalesce(
                        (SELECT q.thread_id FROM messages q
                         WHERE q.id = ?12 AND q.account_id = ?2), remote_id)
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
            ],
        )?;
        if updated == 0 {
            Err(Error::NotFound)
        } else {
            Ok(id)
        }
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
                    Ok(Draft {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        to: row.get(2)?,
                        cc: row.get(3)?,
                        bcc: row.get(4)?,
                        subject: row.get(5)?,
                        html: sanitize(&html, RemoteImages::Block).html,
                        attachments: attachments(row, 7)?,
                        quoted_id: row.get(8)?,
                    })
                },
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn delete_draft(&self, id: i64) -> Result<()> {
        self.lock().execute(
            "DELETE FROM messages WHERE id = ?1 AND mailbox = 'drafts'",
            [id],
        )?;
        Ok(())
    }

    /// Turns a draft into a sent message, with the quoted message below the text. This only
    /// changes local data: a provider delivers the mail.
    pub fn mark_draft_sent(&self, id: i64, now: Timestamp) -> Result<()> {
        let connection = self.lock();
        let draft = find_message(&connection, id)?;
        if draft.mailbox != mailbox::DRAFTS {
            return Err(Error::NotFound);
        }
        if draft.recipients.trim().is_empty() {
            return Err(Error::Invalid("add at least one recipient"));
        }
        let quote: Option<(String, String)> = connection
            .query_row(
                "SELECT q.sender_name, q.body_html FROM messages d
                 JOIN messages q ON q.id = d.quoted_id WHERE d.id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let quote = quote.map_or(String::new(), |(name, body)| {
            format!(
                "<p>{}:</p><blockquote>{}</blockquote>",
                ammonia::clean_text(&name),
                sanitize(&body, RemoteImages::Block).html
            )
        });
        connection.execute(
            "UPDATE messages SET mailbox = 'sent', received_at = ?2, body_html = body_html || ?3
             WHERE id = ?1",
            params![id, now, quote],
        )?;
        Ok(())
    }

    /// People from past mail whose name or address contains `text`, most frequent first.
    pub fn contacts(&self, text: &str, limit: u32) -> Result<Vec<Contact>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT max(sender_name), sender_address FROM messages
             WHERE mailbox NOT IN ('spam', 'trash', 'sent', 'drafts')
               AND (instr(lower(sender_name), lower(?1)) OR instr(lower(sender_address), lower(?1)))
             GROUP BY lower(sender_address) ORDER BY count(*) DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![text, limit], |row| {
            Ok(Contact {
                name: row.get(0)?,
                address: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn find_message(connection: &Connection, id: i64) -> Result<Message> {
    connection
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?1"),
            [id],
            message,
        )
        .optional()?
        .ok_or(Error::NotFound)
}

fn write_state(connection: &Connection, state: &MessageState) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE messages SET mailbox = ?2, unread = ?3, starred = ?4 WHERE id = ?1",
        params![state.id, state.mailbox, state.unread, state.starred],
    )
}

fn to_json(attachments: &[Attachment]) -> String {
    serde_json::to_string(attachments).expect("attachments have only strings and numbers")
}

fn attachments(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<Attachment>> {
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
        subject: row.get(6)?,
        snippet: row.get(7)?,
        received_at: row.get(8)?,
        unread: row.get(9)?,
        starred: row.get(10)?,
        attachments: attachments(row, 11)?,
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

/// Quotes every word, so that user input is never read as FTS5 syntax.
fn fts_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| format!("{}*", words.join(" ")))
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
            database.mark_draft_sent(id, 6),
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
        database.mark_draft_sent(id, 7).unwrap();
        assert!(database.draft(id).is_err());
        let messages = database.thread(&thread(account, "t"), "inbox").unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].snippet, "Sure & thanks");
        let body = database.message_body(id).unwrap();
        assert!(body.contains("<blockquote><p>Hello</p>") && !body.contains("onerror"));
        // A sent message is no longer a draft, so it can be neither edited nor sent again.
        assert!(database.save_draft(&draft, 8).is_err());
        assert!(database.mark_draft_sent(id, 8).is_err());
    }

    #[test]
    fn contacts_come_from_received_mail() {
        let (database, _) = with(&[new("1", "1", "inbox", 1), new("2", "2", "spam", 1)]);
        assert_eq!(database.contacts("EXAM", 5).unwrap().len(), 1);
        assert!(database.contacts("%", 5).unwrap().is_empty());
    }

    #[test]
    fn changes_for_a_missing_account_are_rejected() {
        let database = Database::open_in_memory().unwrap();
        assert!(database.apply_mail_changes(7, &[], "a").is_err());
        assert!(matches!(database.mail_cursor(7), Err(Error::NotFound)));
    }
}
