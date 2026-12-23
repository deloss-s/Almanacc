use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Database, calendar::DELETE_DELAY, remote_tasks};
use crate::{
    Error, Result,
    model::{Task, TaskList, Timestamp},
};

/// Columns of a `Task` in the table alias `t`.
pub(super) const TASK_COLUMNS: &str =
    "t.id, t.list_id, t.title, t.notes, t.due_date, t.completed, t.due_time";

struct Owner {
    account_id: i64,
    is_remote: bool,
}

impl Database {
    pub fn add_task_list(&self, account_id: i64, name: &str) -> Result<i64> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO task_lists (account_id, name) VALUES (?1, ?2)",
            params![account_id, name],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// The account of a list and the server's name of it, if it is on a server.
    pub fn task_list_place(&self, id: i64) -> Result<(i64, Option<String>)> {
        self.lock()
            .query_row(
                "SELECT account_id, remote_id FROM task_lists WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn rename_task_list(&self, id: i64, name: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE task_lists SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// Deletes a list from this device, with its tasks.
    pub fn remove_task_list(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM task_lists WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn task_lists(&self) -> Result<Vec<TaskList>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT l.id, l.account_id, l.name, l.visible, coalesce(l.own_color, a.color),
                    l.own_color IS NOT NULL
             FROM task_lists l JOIN accounts a ON a.id = l.account_id
             WHERE a.tasks ORDER BY l.account_id, l.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(TaskList {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                visible: row.get(3)?,
                color: row.get(4)?,
                own_color: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Gives a list a color of its own on this device, or `None` for the one of the account.
    pub fn set_task_list_color(&self, id: i64, color: Option<&str>) -> Result<()> {
        self.set_own_color("task_lists", id, color)
    }

    pub fn set_task_list_visible(&self, id: i64, visible: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE task_lists SET visible = ?2 WHERE id = ?1",
            params![id, visible],
        )?;
        Ok(())
    }

    /// All tasks of visible lists: open ones by due date, then those without a date.
    pub fn tasks(&self) -> Result<Vec<Task>> {
        self.tasks_in("l.visible")
    }

    /// The same with hidden lists. A widget has a choice of its own.
    pub fn all_tasks(&self) -> Result<Vec<Task>> {
        self.tasks_in("true")
    }

    fn tasks_in(&self, shown: &str) -> Result<Vec<Task>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM tasks t JOIN task_lists l ON l.id = t.list_id
             JOIN accounts a ON a.id = l.account_id
             WHERE a.tasks AND {shown} AND t.change IS NOT 'delete'
             ORDER BY t.list_id, t.completed, t.due_date IS NULL, t.due_date,
                      t.due_time, t.id"
        ))?;
        let rows = statement.query_map([], task)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates or updates a task for the user and returns its id. A task that was deleted meanwhile
    /// is created again.
    pub fn save_task(&self, task: &Task, now: Timestamp) -> Result<i64> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let target = owner(&transaction, task.list_id)?;
        let mut before = match task.id {
            Some(id) => find_task(&transaction, id)?,
            None => None,
        };
        if let Some(old) = &before {
            let source = owner(&transaction, old.list_id)?;
            if source.account_id != target.account_id {
                // The other account knows nothing of this task, so it gets a new one.
                remove(&transaction, old, &source, now)?;
                before = None;
            }
        }
        let wanted = Task {
            id: before.as_ref().and_then(|old| old.id),
            ..task.clone()
        };
        let id = write_task(&transaction, &wanted)?;
        if target.is_remote {
            remote_tasks::add_change(&transaction, id, "save", before.as_ref(), now)?;
        }
        transaction.commit()?;
        Ok(id)
    }

    pub fn delete_task(&self, id: i64, now: Timestamp) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let task = find_task(&transaction, id)?.ok_or(Error::NotFound)?;
        let source = owner(&transaction, task.list_id)?;
        remove(&transaction, &task, &source, now + DELETE_DELAY)?;
        transaction.commit()?;
        Ok(())
    }
}

fn owner(connection: &Connection, list_id: i64) -> Result<Owner> {
    connection
        .query_row(
            "SELECT account_id, remote_id IS NOT NULL FROM task_lists WHERE id = ?1",
            [list_id],
            |row| {
                Ok(Owner {
                    account_id: row.get(0)?,
                    is_remote: row.get(1)?,
                })
            },
        )
        .optional()?
        .ok_or(Error::NotFound)
}

fn remove(connection: &Connection, task: &Task, owner: &Owner, next_at: Timestamp) -> Result<()> {
    let id = task.id.ok_or(Error::NotFound)?;
    if owner.is_remote {
        return remote_tasks::add_change(connection, id, "delete", Some(task), next_at);
    }
    connection.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
    Ok(())
}

fn find_task(connection: &Connection, id: i64) -> Result<Option<Task>> {
    Ok(connection
        .query_row(
            &format!("SELECT {TASK_COLUMNS} FROM tasks t WHERE t.id = ?1"),
            [id],
            task,
        )
        .optional()?)
}

pub(super) fn write_task(connection: &Connection, task: &Task) -> Result<i64> {
    Ok(connection.query_row(
        "INSERT INTO tasks (id, list_id, title, notes, due_date, completed, due_time)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (id) DO UPDATE SET
             list_id = excluded.list_id, title = excluded.title, notes = excluded.notes,
             due_date = excluded.due_date, completed = excluded.completed,
             due_time = excluded.due_time
         RETURNING id",
        params![
            task.id,
            task.list_id,
            task.title,
            task.notes,
            task.due_date,
            task.completed,
            task.due_date.as_ref().and(task.due_time.as_ref()),
        ],
        |row| row.get(0),
    )?)
}

pub(super) fn task(row: &Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        list_id: row.get(1)?,
        title: row.get(2)?,
        notes: row.get(3)?,
        due_date: row.get(4)?,
        completed: row.get(5)?,
        due_time: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_are_saved_sorted_and_deleted() {
        let database = Database::open_in_memory().unwrap();
        let account = database
            .ensure_account("demo", "Me", "me@example.com", "#000000")
            .unwrap();
        database
            .set_services(account, None, None, Some(true), None)
            .unwrap();
        let list_id = database.add_task_list(account, "Home").unwrap();
        let task = |title: &str, due: Option<&str>| Task {
            id: None,
            list_id,
            title: title.into(),
            notes: String::new(),
            due_date: due.map(Into::into),
            due_time: None,
            completed: false,
        };
        let titles = || -> Vec<String> {
            database
                .tasks()
                .unwrap()
                .into_iter()
                .map(|task| task.title)
                .collect()
        };
        database.save_task(&task("Someday", None), 0).unwrap();
        database
            .save_task(&task("Later", Some("2026-03-05")), 0)
            .unwrap();
        let mut soon = task("Soon", Some("2026-03-01"));
        soon.id = Some(database.save_task(&soon, 0).unwrap());
        assert_eq!(titles(), ["Soon", "Later", "Someday"]);

        // On one day, the time decides.
        let mut evening = task("Evening", Some("2026-03-01"));
        evening.due_time = Some("18:30".into());
        evening.id = Some(database.save_task(&evening, 0).unwrap());
        assert_eq!(titles(), ["Soon", "Evening", "Later", "Someday"]);
        assert_eq!(
            database.tasks().unwrap()[1].due_time.as_deref(),
            Some("18:30")
        );
        // Without a day there is no time.
        evening.due_date = None;
        database.save_task(&evening, 0).unwrap();
        let tasks = database.tasks().unwrap();
        assert!(tasks.iter().all(|task| task.due_time.is_none()));
        database.delete_task(evening.id.unwrap(), 0).unwrap();

        soon.completed = true;
        database.save_task(&soon, 0).unwrap();
        assert_eq!(titles(), ["Later", "Someday", "Soon"]);
        database.delete_task(soon.id.unwrap(), 0).unwrap();
        assert_eq!(titles().len(), 2);
    }

    #[test]
    fn a_list_can_be_hidden_and_have_a_color() {
        let database = Database::open_in_memory().unwrap();
        let account = database
            .ensure_account("demo", "Me", "me@example.com", "#000000")
            .unwrap();
        database
            .set_services(account, None, None, Some(true), None)
            .unwrap();
        let list_id = database.add_task_list(account, "Home").unwrap();
        let task = Task {
            id: None,
            list_id,
            title: "Milk".into(),
            notes: String::new(),
            due_date: None,
            due_time: None,
            completed: false,
        };
        database.save_task(&task, 0).unwrap();
        for visible in [false, true] {
            database.set_task_list_visible(list_id, visible).unwrap();
            assert_eq!(database.task_lists().unwrap()[0].visible, visible);
            assert_eq!(database.tasks().unwrap().len(), usize::from(visible));
        }
        let color = || {
            let list = database.task_lists().unwrap().remove(0);
            (list.color, list.own_color)
        };
        assert_eq!(color(), ("#000000".into(), false));
        database
            .set_task_list_color(list_id, Some("#12ab34"))
            .unwrap();
        assert_eq!(color(), ("#12ab34".into(), true));
        assert!(database.set_task_list_color(list_id, Some("red")).is_err());
        database.set_task_list_color(list_id, None).unwrap();
        assert_eq!(color(), ("#000000".into(), false));
    }
}
