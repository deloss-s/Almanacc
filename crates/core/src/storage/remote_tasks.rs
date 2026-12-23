//! Task lists of a server: what is synced, and local changes that wait for the server.
//!
//! The rules are those of `remote_calendar`. The difference is that the server chooses the
//! identifier of a new task, so a creation whose answer was lost has to be recognized.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{
    Database,
    tasks::{TASK_COLUMNS, task, write_task},
};
use crate::{
    Result,
    model::{Task, Timestamp},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTaskList {
    pub remote_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTaskList {
    pub id: i64,
    pub remote_id: String,
    /// The time of the newest change that is stored here, as the server writes it.
    pub synced_to: Option<String>,
    pub compared_at: Option<Timestamp>,
}

/// A task as the server has it. The id of `task` is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTask {
    pub remote_id: String,
    pub etag: String,
    pub task: Task,
    /// Whether the server keeps the time of a task. If not, the one of this device stays.
    pub knows_time: bool,
}

/// What the server must learn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskChange {
    pub task: Task,
    pub deleted: bool,
    /// Empty if the server does not know the task.
    pub remote_id: String,
    pub etag: String,
    /// The task may have been created on the server, but the answer was lost.
    pub maybe_created: bool,
    /// The task as the server knows it, if it does.
    pub base: Option<Task>,
    /// The server's names of the lists of `task` and `base`.
    pub list: String,
    pub base_list: String,
    pub attempts: u32,
    id: i64,
    version: i64,
}

impl Database {
    /// Replaces the task lists. Returns whether anything is different now.
    pub fn set_remote_task_lists(&self, account_id: i64, found: &[NewTaskList]) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let known: Vec<(i64, String)> = transaction
            .prepare(
                "SELECT id, remote_id FROM task_lists
                 WHERE account_id = ?1 AND remote_id IS NOT NULL",
            )?
            .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut changed = 0;
        for (id, remote_id) in known {
            if found.iter().all(|list| list.remote_id != remote_id) {
                changed += transaction.execute("DELETE FROM task_lists WHERE id = ?1", [id])?;
            }
        }
        for list in found {
            changed += transaction.execute(
                "INSERT INTO task_lists (account_id, remote_id, name) VALUES (?1, ?2, ?3)
                 ON CONFLICT (account_id, remote_id) DO UPDATE SET name = excluded.name
                 WHERE name <> excluded.name",
                params![account_id, list.remote_id, list.name],
            )?;
        }
        transaction.commit()?;
        Ok(changed > 0)
    }

    /// Adds a list that was created on the server just now.
    pub fn add_remote_task_list(&self, account_id: i64, list: &NewTaskList) -> Result<i64> {
        Ok(self.lock().query_row(
            "INSERT INTO task_lists (account_id, remote_id, name) VALUES (?1, ?2, ?3)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET name = excluded.name
             RETURNING id",
            params![account_id, list.remote_id, list.name],
            |row| row.get(0),
        )?)
    }

    pub fn remote_task_lists(&self, account_id: i64) -> Result<Vec<RemoteTaskList>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, remote_id, synced_to, compared_at FROM task_lists
             WHERE account_id = ?1 AND remote_id IS NOT NULL ORDER BY id",
        )?;
        let rows = statement.query_map([account_id], |row| {
            Ok(RemoteTaskList {
                id: row.get(0)?,
                remote_id: row.get(1)?,
                synced_to: row.get(2)?,
                compared_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores what the server has reported for `list` and how far it is synced now. If the report
    /// is `complete`, tasks that are not in it are gone. Returns whether anything is different.
    pub fn apply_remote_tasks(
        &self,
        list: &RemoteTaskList,
        tasks: &[RemoteTask],
        removed: &[String],
        complete: bool,
    ) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut changed = false;
        if complete {
            let present: Vec<_> = tasks.iter().map(|task| &task.remote_id).collect();
            let present = serde_json::to_string(&present).expect("a list of texts");
            changed |= transaction.execute(
                "DELETE FROM tasks WHERE list_id = ?1 AND change IS NULL
                 AND remote_id NOT IN (SELECT value FROM json_each(?2))",
                params![list.id, present],
            )? > 0;
        }
        for remote_id in removed {
            changed |= transaction.execute(
                "DELETE FROM tasks WHERE list_id = ?1 AND remote_id = ?2 AND change IS NULL",
                params![list.id, remote_id],
            )? > 0;
        }
        for remote in tasks {
            changed |= apply(&transaction, list.id, remote)?;
        }
        transaction.execute(
            "UPDATE task_lists SET synced_to = ?2, compared_at = ?3 WHERE id = ?1",
            params![list.id, list.synced_to, list.compared_at],
        )?;
        transaction.commit()?;
        Ok(changed)
    }

    /// Whether a task of the server is already stored here.
    pub fn knows_task(&self, list_id: i64, remote_id: &str) -> Result<bool> {
        Ok(self
            .lock()
            .prepare("SELECT 1 FROM tasks WHERE list_id = ?1 AND remote_id = ?2")?
            .exists(params![list_id, remote_id])?)
    }

    /// The next change that is due.
    pub fn next_task_change(&self, account_id: i64, now: Timestamp) -> Result<Option<TaskChange>> {
        Ok(self
            .lock()
            .query_row(
                &format!(
                    "SELECT {TASK_COLUMNS}, t.change = 'delete', t.remote_id, t.etag, t.base,
                            l.remote_id, coalesce(b.remote_id, ''), t.attempts, t.change_version
                     FROM tasks t JOIN task_lists l ON l.id = t.list_id
                     LEFT JOIN task_lists b ON b.id = t.base ->> 'listId'
                     WHERE l.account_id = ?1 AND t.change IS NOT NULL AND t.next_at <= ?2
                     ORDER BY t.next_at, t.id LIMIT 1"
                ),
                params![account_id, now],
                change,
            )
            .optional()?)
    }

    pub fn next_task_change_at(&self, account_id: i64) -> Result<Option<Timestamp>> {
        Ok(self.lock().query_row(
            "SELECT min(t.next_at) FROM tasks t JOIN task_lists l ON l.id = t.list_id
             WHERE l.account_id = ?1 AND t.change IS NOT NULL",
            [account_id],
            |row| row.get(0),
        )?)
    }

    /// The server can be reached again, so what waited for that is due now.
    pub fn hurry_task_changes(&self, account_id: i64) -> Result<()> {
        self.lock().execute(
            "UPDATE tasks SET next_at = 0 WHERE change IS NOT NULL AND attempts > 0
             AND list_id IN (SELECT id FROM task_lists WHERE account_id = ?1)",
            [account_id],
        )?;
        Ok(())
    }

    /// Remembers that the task is about to be created on the server.
    pub fn note_creation(&self, change: &TaskChange) -> Result<()> {
        self.lock().execute(
            "UPDATE tasks SET remote_id = '' WHERE id = ?1 AND remote_id IS NULL",
            [change.id],
        )?;
        Ok(())
    }

    /// Remembers the identifier under which a task is about to be created, for servers that let the
    /// app choose it. Another attempt gets the same one.
    pub fn name_new_task(&self, change: &TaskChange) -> Result<String> {
        if !change.remote_id.is_empty() {
            return Ok(change.remote_id.clone());
        }
        let name = crate::random_id();
        self.lock().execute(
            "UPDATE tasks SET remote_id = ?2 WHERE id = ?1",
            params![change.id, name],
        )?;
        Ok(name)
    }

    /// The server has the change, and now has the task as in `result`, or no longer has it. A task
    /// that was changed again meanwhile keeps its new state and waits once more.
    pub fn finish_task_change(
        &self,
        change: &TaskChange,
        result: Option<&RemoteTask>,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let is_last = transaction
            .prepare("SELECT 1 FROM tasks WHERE id = ?1 AND change_version = ?2")?
            .exists(params![change.id, change.version])?;
        match (result, is_last) {
            (None, true) => {
                transaction.execute("DELETE FROM tasks WHERE id = ?1", [change.id])?;
            }
            // Deleted there and changed here since then, so it is created again.
            (None, false) => {
                transaction.execute(
                    "UPDATE tasks SET base = NULL, remote_id = NULL, etag = '', attempts = 0
                     WHERE id = ?1",
                    [change.id],
                )?;
            }
            (Some(remote), true) => write_remote(&transaction, change.id, remote)?,
            (Some(remote), false) => {
                transaction.execute(
                    "UPDATE tasks SET base = ?2, remote_id = ?3, etag = ?4, attempts = 0
                     WHERE id = ?1",
                    params![
                        change.id,
                        to_json(&remote.task),
                        remote.remote_id,
                        remote.etag
                    ],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Tries again at `next_at`.
    pub fn postpone_task_change(&self, change: &TaskChange, next_at: Timestamp) -> Result<()> {
        self.lock().execute(
            "UPDATE tasks SET attempts = attempts + 1, next_at = ?2 WHERE id = ?1",
            params![change.id, next_at],
        )?;
        Ok(())
    }

    /// The change is not possible. The task returns to `server`, and the user learns why.
    pub fn reject_task_change(
        &self,
        account_id: i64,
        change: &TaskChange,
        server: Option<&RemoteTask>,
        notice: &str,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        match server {
            Some(remote) => write_remote(&transaction, change.id, remote)?,
            None => {
                transaction.execute("DELETE FROM tasks WHERE id = ?1", [change.id])?;
            }
        }
        transaction.execute(
            "INSERT INTO notices (account_id, text) VALUES (?1, ?2)",
            params![account_id, notice],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

impl TaskChange {
    /// The task before the change, as the server knows it.
    pub fn before(&self) -> Option<RemoteTask> {
        self.base.as_ref().map(|task| RemoteTask {
            remote_id: self.remote_id.clone(),
            etag: self.etag.clone(),
            task: task.clone(),
            knows_time: true,
        })
    }
}

/// Notes that the user has saved or deleted a task of a server's list. `before` is the state until
/// now, `None` for a new task.
pub(super) fn add_change(
    connection: &Connection,
    id: i64,
    kind: &str,
    before: Option<&Task>,
    next_at: Timestamp,
) -> Result<()> {
    connection.execute(
        "UPDATE tasks SET base = CASE WHEN change IS NULL THEN ?3 ELSE base END,
                change = ?2, change_version = change_version + 1, attempts = 0, next_at = ?4
         WHERE id = ?1",
        params![id, kind, before.map(to_json), next_at],
    )?;
    Ok(())
}

fn apply(connection: &Connection, list_id: i64, remote: &RemoteTask) -> Result<bool> {
    // A task that the user is moving to another list still belongs to this one there.
    let known: Option<(i64, String, bool)> = connection
        .prepare_cached(
            "SELECT id, etag, change IS NOT NULL FROM tasks
             WHERE remote_id = ?2 AND (list_id = ?1 OR base ->> 'listId' = ?1)",
        )?
        .query_row(params![list_id, remote.remote_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    let id = match known {
        Some((_, _, true)) => return Ok(false),
        Some((_, etag, _)) if !etag.is_empty() && etag == remote.etag => return Ok(false),
        Some((id, ..)) => id,
        None => {
            // Probably the task that is waiting to learn whether it was created.
            let is_own = connection
                .prepare_cached(
                    "SELECT 1 FROM tasks WHERE list_id = ?1 AND remote_id = '' AND title = ?2",
                )?
                .exists(params![list_id, remote.task.title])?;
            if is_own {
                return Ok(false);
            }
            write_task(
                connection,
                &Task {
                    id: None,
                    ..remote.task.clone()
                },
            )?
        }
    };
    write_remote(connection, id, remote)?;
    Ok(true)
}

fn write_remote(connection: &Connection, id: i64, remote: &RemoteTask) -> Result<()> {
    let mut task = Task {
        id: Some(id),
        ..remote.task.clone()
    };
    if !remote.knows_time {
        task.due_time =
            connection.query_row("SELECT due_time FROM tasks WHERE id = ?1", [id], |row| {
                row.get(0)
            })?;
    }
    write_task(connection, &task)?;
    connection.execute(
        "UPDATE tasks SET remote_id = ?2, etag = ?3, change = NULL, base = NULL, attempts = 0,
                next_at = 0 WHERE id = ?1",
        params![id, remote.remote_id, remote.etag],
    )?;
    Ok(())
}

fn change(row: &Row<'_>) -> rusqlite::Result<TaskChange> {
    let remote_id: Option<String> = row.get(8)?;
    let base: Option<String> = row.get(10)?;
    Ok(TaskChange {
        task: task(row)?,
        id: row.get(0)?,
        deleted: row.get(7)?,
        maybe_created: remote_id.as_deref() == Some(""),
        remote_id: remote_id.unwrap_or_default(),
        etag: row.get(9)?,
        base: base.and_then(|json| serde_json::from_str(&json).ok()),
        list: row.get(11)?,
        base_list: row.get(12)?,
        attempts: row.get(13)?,
        version: row.get(14)?,
    })
}

fn to_json(task: &Task) -> String {
    serde_json::to_string(task).expect("tasks are plain values")
}
