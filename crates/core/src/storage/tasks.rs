use rusqlite::params;

use super::Database;
use crate::{
    Result,
    model::{Task, TaskList},
};

impl Database {
    pub fn add_task_list(&self, account_id: i64, name: &str) -> Result<i64> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO task_lists (account_id, name) VALUES (?1, ?2)",
            params![account_id, name],
        )?;
        Ok(connection.last_insert_rowid())
    }

    pub fn task_lists(&self) -> Result<Vec<TaskList>> {
        let connection = self.lock();
        let mut statement = connection
            .prepare("SELECT id, account_id, name FROM task_lists ORDER BY account_id, id")?;
        let rows = statement.query_map([], |row| {
            Ok(TaskList {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All tasks: open ones by due date, then those without a date.
    pub fn tasks(&self) -> Result<Vec<Task>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, list_id, title, notes, due_date, completed FROM tasks
             ORDER BY list_id, completed, due_date IS NULL, due_date, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Task {
                id: row.get(0)?,
                list_id: row.get(1)?,
                title: row.get(2)?,
                notes: row.get(3)?,
                due_date: row.get(4)?,
                completed: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates or updates a task and returns its id.
    pub fn save_task(&self, task: &Task) -> Result<i64> {
        Ok(self.lock().query_row(
            "INSERT INTO tasks (id, list_id, title, notes, due_date, completed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET
                 list_id = excluded.list_id, title = excluded.title, notes = excluded.notes,
                 due_date = excluded.due_date, completed = excluded.completed
             RETURNING id",
            params![
                task.id,
                task.list_id,
                task.title,
                task.notes,
                task.due_date,
                task.completed
            ],
            |row| row.get(0),
        )?)
    }

    pub fn delete_task(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM tasks WHERE id = ?1", [id])?;
        Ok(())
    }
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
        let list_id = database.add_task_list(account, "Home").unwrap();
        let task = |title: &str, due: Option<&str>| Task {
            id: None,
            list_id,
            title: title.into(),
            notes: String::new(),
            due_date: due.map(Into::into),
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
        database.save_task(&task("Someday", None)).unwrap();
        database
            .save_task(&task("Later", Some("2026-03-05")))
            .unwrap();
        let mut soon = task("Soon", Some("2026-03-01"));
        soon.id = Some(database.save_task(&soon).unwrap());
        assert_eq!(titles(), ["Soon", "Later", "Someday"]);

        soon.completed = true;
        database.save_task(&soon).unwrap();
        assert_eq!(titles(), ["Later", "Someday", "Soon"]);
        database.delete_task(soon.id.unwrap()).unwrap();
        assert_eq!(titles().len(), 2);
    }
}
