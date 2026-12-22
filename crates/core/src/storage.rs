//! SQLite storage: one connection behind a mutex, WAL mode, versioned migrations.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{
    Error, Result,
    model::{Account, MessageSummary, NewMessage, SyncRun, SyncTrigger, Timestamp},
};

/// Applied in order. Never edit a released migration: add a new one.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_initial.sql")];

/// How many finished sync runs to keep for diagnostics.
const KEPT_SYNC_RUNS: i64 = 200;

const SUMMARY_COLUMNS: &str = "m.id, m.account_id, m.sender_name, m.sender_address, m.subject, \
                               m.snippet, m.received_at, m.unread";

pub struct Database {
    connection: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)?;
        // The UI and a background worker may have the file open at the same time.
        connection.busy_timeout(Duration::from_secs(10))?;
        connection.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(connection)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> Result<Self> {
        connection.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut connection, MIGRATIONS)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic elsewhere rolls its transaction back, so the connection stays usable.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Adds an account, or returns the existing one with the same kind and address.
    pub fn ensure_account(
        &self,
        kind: &str,
        name: &str,
        address: &str,
        color: &str,
    ) -> Result<i64> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO accounts (kind, name, address, color) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (kind, address) DO NOTHING",
            [kind, name, address, color],
        )?;
        Ok(connection.query_row(
            "SELECT id FROM accounts WHERE kind = ?1 AND address = ?2",
            [kind, address],
            |row| row.get(0),
        )?)
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let connection = self.lock();
        let mut statement = connection
            .prepare("SELECT id, kind, name, address, color FROM accounts ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            Ok(Account {
                id: row.get(0)?,
                kind: row.get(1)?,
                name: row.get(2)?,
                address: row.get(3)?,
                color: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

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
                "INSERT INTO messages (account_id, remote_id, sender_name, sender_address, subject,
                                       snippet, body_html, received_at, unread)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (account_id, remote_id) DO UPDATE SET
                     sender_name = excluded.sender_name,
                     sender_address = excluded.sender_address,
                     subject = excluded.subject,
                     snippet = excluded.snippet,
                     body_html = excluded.body_html,
                     received_at = excluded.received_at,
                     unread = excluded.unread",
            )?;
            for message in messages {
                if !exists.exists(params![account_id, message.remote_id])? {
                    added += 1;
                }
                upsert.execute(params![
                    account_id,
                    message.remote_id,
                    message.sender_name,
                    message.sender_address,
                    message.subject,
                    message.snippet,
                    message.body_html,
                    message.received_at,
                    message.unread,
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

    pub fn messages(&self, limit: u32, offset: u32) -> Result<Vec<MessageSummary>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM messages m
             ORDER BY m.received_at DESC, m.id DESC LIMIT ?1 OFFSET ?2"
        ))?;
        let rows = statement.query_map([limit, offset], summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Finds messages that contain every word of `query`; the last word may be incomplete.
    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<MessageSummary>> {
        let Some(expression) = fts_expression(query) else {
            return Ok(Vec::new());
        };
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM messages_fts f JOIN messages m ON m.id = f.rowid
             WHERE messages_fts MATCH ?1
             ORDER BY m.received_at DESC, m.id DESC LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![expression, limit], summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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

    pub fn start_sync_run(
        &self,
        trigger: SyncTrigger,
        ui_started: bool,
        now: Timestamp,
    ) -> Result<i64> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO sync_runs (trigger, ui_started, started_at) VALUES (?1, ?2, ?3)",
            params![trigger.as_str(), ui_started, now],
        )?;
        let id = connection.last_insert_rowid();
        connection.execute(
            "DELETE FROM sync_runs WHERE id <= ?1",
            [id - KEPT_SYNC_RUNS],
        )?;
        Ok(id)
    }

    pub fn finish_sync_run(
        &self,
        id: i64,
        now: Timestamp,
        new_messages: i64,
        error: Option<&str>,
    ) -> Result<()> {
        self.lock().execute(
            "UPDATE sync_runs SET finished_at = ?2, new_messages = ?3, error = ?4 WHERE id = ?1",
            params![id, now, new_messages, error],
        )?;
        Ok(())
    }

    pub fn sync_runs(&self, limit: u32) -> Result<Vec<SyncRun>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, trigger, ui_started, started_at, finished_at, new_messages, error
             FROM sync_runs ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            Ok(SyncRun {
                id: row.get(0)?,
                trigger: row.get(1)?,
                ui_started: row.get(2)?,
                started_at: row.get(3)?,
                finished_at: row.get(4)?,
                new_messages: row.get(5)?,
                error: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn summary(row: &Row<'_>) -> rusqlite::Result<MessageSummary> {
    Ok(MessageSummary {
        id: row.get(0)?,
        account_id: row.get(1)?,
        sender_name: row.get(2)?,
        sender_address: row.get(3)?,
        subject: row.get(4)?,
        snippet: row.get(5)?,
        received_at: row.get(6)?,
        unread: row.get(7)?,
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

fn migrate(connection: &mut Connection, migrations: &[&str]) -> Result<()> {
    let supported = migrations.len() as i64;
    // Taking the write lock first keeps two processes from applying the same migration.
    let transaction =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let found: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > supported {
        return Err(Error::SchemaTooNew { found, supported });
    }
    for migration in &migrations[found as usize..] {
        transaction.execute_batch(migration)?;
    }
    transaction.pragma_update(None, "user_version", supported)?;
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(remote_id: &str, subject: &str, received_at: Timestamp) -> NewMessage {
        NewMessage {
            remote_id: remote_id.into(),
            sender_name: "Zoë Example".into(),
            sender_address: "zoe@example.com".into(),
            subject: subject.into(),
            snippet: "Hello".into(),
            body_html: "<p>Hello</p>".into(),
            received_at,
            unread: true,
        }
    }

    fn with_account() -> (Database, i64) {
        let database = Database::open_in_memory().unwrap();
        let account = database
            .ensure_account("demo", "Demo", "me@example.com", "#0b57d0")
            .unwrap();
        (database, account)
    }

    #[test]
    fn data_survives_reopening_and_uses_wal() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.sqlite");
        Database::open(&path)
            .unwrap()
            .set_setting("theme", "dark")
            .unwrap();
        let database = Database::open(&path).unwrap();
        assert_eq!(database.setting("theme").unwrap().as_deref(), Some("dark"));
        let mode: String = database
            .lock()
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }

    #[test]
    fn migrations_apply_only_once_and_in_order() {
        let mut connection = Connection::open_in_memory().unwrap();
        let first = "CREATE TABLE a (x); INSERT INTO a VALUES (1);";
        let second = "INSERT INTO a VALUES (2);";
        migrate(&mut connection, &[first]).unwrap();
        migrate(&mut connection, &[first, second]).unwrap();
        migrate(&mut connection, &[first, second]).unwrap();
        let rows: i64 = connection
            .query_row("SELECT count(*) FROM a", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 2);
    }

    #[test]
    fn failed_migration_changes_nothing() {
        let mut connection = Connection::open_in_memory().unwrap();
        assert!(migrate(&mut connection, &["CREATE TABLE a (x);", "not sql"]).is_err());
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 0);
        assert!(connection.prepare("SELECT * FROM a").is_err());
    }

    #[test]
    fn newer_database_is_refused() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&mut connection, MIGRATIONS),
            Err(Error::SchemaTooNew { found: 99, .. })
        ));
    }

    #[test]
    fn repeated_changes_update_instead_of_duplicating() {
        let (database, account) = with_account();
        let first = [message("1", "Old subject", 10)];
        assert_eq!(
            database.apply_mail_changes(account, &first, "a").unwrap(),
            1
        );
        let second = [message("1", "New subject", 10), message("2", "Second", 20)];
        assert_eq!(
            database.apply_mail_changes(account, &second, "b").unwrap(),
            1
        );

        let subjects: Vec<_> = database
            .messages(10, 0)
            .unwrap()
            .into_iter()
            .map(|m| m.subject)
            .collect();
        assert_eq!(subjects, ["Second", "New subject"]);
        assert_eq!(database.mail_cursor(account).unwrap().as_deref(), Some("b"));
        // The search index follows updates.
        assert!(database.search("old", 10).unwrap().is_empty());
        assert_eq!(database.search("new", 10).unwrap().len(), 1);
    }

    #[test]
    fn search_ignores_case_and_accents_and_accepts_any_input() {
        let (database, account) = with_account();
        database
            .apply_mail_changes(account, &[message("1", "Счёт за март", 1)], "a")
            .unwrap();
        for query in ["ZOE", "zoë", "счёт", "Счё", "март example.com"] {
            assert_eq!(database.search(query, 10).unwrap().len(), 1, "{query}");
        }
        for query in ["", "  ", "\"", "missing", "a OR", "NEAR(", "*", "subject:"] {
            assert!(database.search(query, 10).unwrap().is_empty(), "{query}");
        }
    }

    #[test]
    fn changes_for_a_missing_account_are_rejected() {
        let database = Database::open_in_memory().unwrap();
        assert!(database.apply_mail_changes(7, &[], "a").is_err());
        assert!(matches!(database.mail_cursor(7), Err(Error::NotFound)));
    }
}
