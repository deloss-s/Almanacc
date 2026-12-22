//! What the widgets on the home screen of Android show and change. They are drawn in Kotlin, without
//! the window, and choose by themselves which calendars and lists they show.

use almanacc_core::{
    Error, Result,
    model::{Event, Task, Timestamp},
    storage::Database,
    sync::now,
};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    calendars: Vec<Collection>,
    lists: Vec<Collection>,
    events: Vec<Event>,
    tasks: Vec<Task>,
}

/// A calendar or a task list.
#[derive(Serialize)]
struct Collection {
    id: i64,
    account: String,
    name: String,
    color: String,
    /// Whether the app shows it. Widgets do the same until the user chooses.
    visible: bool,
}

/// Everything that a widget can show, as JSON. The end of both periods is exclusive.
pub fn snapshot(
    database: &Database,
    times: (Timestamp, Timestamp),
    dates: (&str, &str),
) -> Result<String> {
    let accounts = database.accounts()?;
    let account = |id| accounts.iter().find(|account| account.id == id);
    let title = |id| {
        account(id).map_or(String::new(), |account| {
            let names = [&account.label, &account.address];
            let name = names.into_iter().find(|name| !name.is_empty());
            name.cloned().unwrap_or_default()
        })
    };
    let calendars = database
        .calendars()?
        .into_iter()
        .map(|calendar| Collection {
            account: title(calendar.account_id),
            visible: calendar.visible
                && account(calendar.account_id).is_some_and(|account| account.calendars_visible),
            id: calendar.id,
            name: calendar.name,
            color: calendar.color,
        });
    let lists = database.task_lists()?.into_iter().map(|list| Collection {
        account: title(list.account_id),
        color: list.color,
        id: list.id,
        name: list.name,
        visible: list.visible,
    });
    let snapshot = Snapshot {
        calendars: calendars.collect(),
        lists: lists.collect(),
        events: database.all_events(times, dates)?,
        tasks: database.all_tasks()?,
    };
    Ok(serde_json::to_string(&snapshot).expect("plain values"))
}

/// Completes a task or opens it again. The change waits for the next sync like any other.
pub fn complete_task(database: &Database, id: i64, completed: bool) -> Result<()> {
    let tasks = database.all_tasks()?;
    let task = tasks.into_iter().find(|task| task.id == Some(id));
    let task = Task {
        completed,
        ..task.ok_or(Error::NotFound)?
    };
    database.save_task(&task, now())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::demo;

    #[test]
    fn a_widget_sees_hidden_calendars_and_can_complete_a_task() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("demo.sqlite")).unwrap();
        demo::prepare(&database).unwrap();
        let read = || -> Value {
            let times = (now() - 40 * 86_400, now() + 40 * 86_400);
            let json = snapshot(&database, times, ("0000-01-01", "9999-01-01")).unwrap();
            serde_json::from_str(&json).unwrap()
        };
        let before = read();
        let count = |data: &Value, name: &str| data[name].as_array().unwrap().len();
        assert!(count(&before, "events") > 0 && count(&before, "tasks") > 0);

        for calendar in database.calendars().unwrap() {
            database.set_calendar_visible(calendar.id, false).unwrap();
        }
        for list in database.task_lists().unwrap() {
            database.set_task_list_visible(list.id, false).unwrap();
        }
        let hidden = read();
        assert_eq!(hidden["calendars"][0]["visible"], false);
        for name in ["calendars", "lists", "events", "tasks"] {
            assert_eq!(count(&hidden, name), count(&before, name), "{name}");
        }

        let open = |data: &Value| {
            let tasks = data["tasks"].as_array().unwrap().clone();
            tasks
                .iter()
                .filter(|task| task["completed"] == false)
                .count()
        };
        let task = before["tasks"].as_array().unwrap();
        let task = task.iter().find(|task| task["completed"] == false).unwrap();
        let id = task["id"].as_i64().unwrap();
        complete_task(&database, id, true).unwrap();
        assert_eq!(open(&read()), open(&before) - 1);
        complete_task(&database, id, false).unwrap();
        assert_eq!(open(&read()), open(&before));
        assert!(matches!(
            complete_task(&database, 0, true),
            Err(Error::NotFound)
        ));
    }
}
