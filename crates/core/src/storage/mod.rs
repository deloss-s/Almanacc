//! SQLite storage: one connection behind a mutex, WAL mode, versioned migrations.

mod calendar;
mod contacts;
mod mail;
mod outbox;
mod query;
mod remote;
mod remote_calendar;
mod remote_contacts;
mod remote_tasks;
mod series;
mod tasks;

pub use contacts::Imported;
pub use outbox::{Operation, OperationKind};
pub use remote::{KnownMessage, RemoteFolder, RemoteState};
pub use remote_calendar::{EventChange, NewCalendar, RemoteCalendar, RemoteEvent};
pub use remote_contacts::{
    ContactChange, NewContactList, RemoteContact, RemoteContactList, ReportScope,
};
pub use remote_tasks::{NewTaskList, RemoteTask, RemoteTaskList, TaskChange};
pub use series::{NewSeriesChange, Planned, SeriesChange, SeriesDates};

use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{
    Error, Result,
    model::{Account, MailSettings, Notice, SyncRun, SyncTrigger, Timestamp},
};

/// Applied in order. Never edit a released migration: add a new one.
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_initial.sql"),
    include_str!("../../migrations/0002_shell.sql"),
    include_str!("../../migrations/0003_real_mail.sql"),
    include_str!("../../migrations/0004_calendars_and_services.sql"),
    include_str!("../../migrations/0005_google_tasks.sql"),
    include_str!("../../migrations/0006_own_calendar_colors.sql"),
    include_str!("../../migrations/0007_visible_task_lists.sql"),
    include_str!("../../migrations/0008_contacts.sql"),
    include_str!("../../migrations/0009_own_list_colors.sql"),
    include_str!("../../migrations/0010_task_times.sql"),
    include_str!("../../migrations/0011_event_links.sql"),
    include_str!("../../migrations/0012_event_reminders.sql"),
    include_str!("../../migrations/0013_google_task_times.sql"),
    include_str!("../../migrations/0014_event_series.sql"),
];

/// How many finished sync runs to keep for diagnostics.
const KEPT_SYNC_RUNS: i64 = 200;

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
        // A transaction that starts with a read cannot wait for another writer later. It would fail
        // at once, whatever the timeout.
        connection.set_transaction_behavior(TransactionBehavior::Immediate);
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

    /// Gives a calendar or a task list a color of its own, or `None` for the original one.
    fn set_own_color(&self, table: &str, id: i64, color: Option<&str>) -> Result<()> {
        let is_color = |color: &str| {
            color.len() == 7
                && color.starts_with('#')
                && color[1..].bytes().all(|digit| digit.is_ascii_hexdigit())
        };
        if color.is_some_and(|color| !is_color(color)) {
            return Err(Error::Invalid("this is not a color"));
        }
        self.lock().execute(
            &format!("UPDATE {table} SET own_color = ?2 WHERE id = ?1"),
            params![id, color],
        )?;
        Ok(())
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
        let mut statement = connection.prepare(
            "SELECT id, kind, name, address, color, notify, problem, mail, calendar, tasks,
                    label, calendars_visible, contacts
             FROM accounts ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Account {
                id: row.get(0)?,
                kind: row.get(1)?,
                name: row.get(2)?,
                address: row.get(3)?,
                color: row.get(4)?,
                notify: row.get(5)?,
                problem: row.get(6)?,
                mail: row.get(7)?,
                calendar: row.get(8)?,
                tasks: row.get(9)?,
                label: row.get(10)?,
                calendars_visible: row.get(11)?,
                contacts: row.get(12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mail_settings(&self, account_id: i64) -> Result<MailSettings> {
        let json: String = self
            .lock()
            .query_row(
                "SELECT settings FROM accounts WHERE id = ?1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        Ok(serde_json::from_str(&json).unwrap_or_default())
    }

    pub fn set_mail_settings(&self, account_id: i64, settings: &MailSettings) -> Result<()> {
        let json = serde_json::to_string(settings).expect("settings are plain values");
        self.lock().execute(
            "UPDATE accounts SET settings = ?2 WHERE id = ?1",
            params![account_id, json],
        )?;
        Ok(())
    }

    /// Changes what the user can choose for an account.
    pub fn update_account(
        &self,
        id: i64,
        label: &str,
        name: &str,
        color: &str,
        notify: bool,
    ) -> Result<()> {
        self.lock().execute(
            "UPDATE accounts SET label = ?2, name = ?3, color = ?4, notify = ?5 WHERE id = ?1",
            params![id, label, name, color, notify],
        )?;
        Ok(())
    }

    /// Changes the address of an account whose server has moved.
    pub fn set_address(&self, id: i64, address: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE accounts SET address = ?2 WHERE id = ?1",
            params![id, address],
        )?;
        Ok(())
    }

    /// Shows or hides all calendars of an account at once.
    pub fn set_calendars_visible(&self, id: i64, visible: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE accounts SET calendars_visible = ?2 WHERE id = ?1",
            params![id, visible],
        )?;
        Ok(())
    }

    /// Sets which services an account has and which of them are switched on. See `Account`.
    pub fn set_services(
        &self,
        id: i64,
        mail: Option<bool>,
        calendar: Option<bool>,
        tasks: Option<bool>,
        contacts: Option<bool>,
    ) -> Result<()> {
        self.lock().execute(
            "UPDATE accounts SET mail = ?2, calendar = ?3, tasks = ?4, contacts = ?5 WHERE id = ?1",
            params![id, mail, calendar, tasks, contacts],
        )?;
        Ok(())
    }

    /// Returns whether anything changed.
    pub fn set_account_problem(&self, id: i64, problem: Option<&str>) -> Result<bool> {
        Ok(self.lock().execute(
            "UPDATE accounts SET problem = ?2 WHERE id = ?1 AND problem IS NOT ?2",
            params![id, problem],
        )? > 0)
    }

    /// Deletes an account with everything that belongs to it.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn add_notice(&self, account_id: i64, text: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO notices (account_id, text) VALUES (?1, ?2)",
            params![account_id, text],
        )?;
        Ok(())
    }

    /// Returns the waiting notices and forgets them.
    pub fn take_notices(&self) -> Result<Vec<Notice>> {
        let connection = self.lock();
        let mut statement =
            connection.prepare("DELETE FROM notices RETURNING id, account_id, text")?;
        let rows = statement.query_map([], |row| {
            Ok(Notice {
                id: row.get(0)?,
                account_id: row.get(1)?,
                text: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Deletes every account with everything that belongs to it.
    pub fn clear_accounts(&self) -> Result<()> {
        self.lock().execute("DELETE FROM accounts", [])?;
        Ok(())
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

fn migrate(connection: &mut Connection, migrations: &[&str]) -> Result<()> {
    let supported = migrations.len() as i64;
    // Taking the write lock first keeps two processes from applying the same migration.
    let transaction = connection.transaction()?;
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
    fn an_account_has_a_name_of_its_own_and_the_ui_can_read_it() {
        let database = Database::open_in_memory().unwrap();
        let id = database.ensure_account("imap", "Mia", "mia@example.com", "#000000");
        let id = id.unwrap();
        let update = database.update_account(id, "Home", "Mia", "#000000", true);
        update.unwrap();
        database.set_calendars_visible(id, false).unwrap();
        let account = serde_json::to_value(&database.accounts().unwrap()[0]).unwrap();
        assert_eq!(
            (&account["label"], &account["name"]),
            (&"Home".into(), &"Mia".into())
        );
        assert_eq!(account["calendarsVisible"], false);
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
}
