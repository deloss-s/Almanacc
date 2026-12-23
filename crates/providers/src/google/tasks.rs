//! Google Tasks through its own API.
//!
//! The API knows no conditions for a change, so the server's version is read before each one. It
//! also knows only the day of a task, so the time is a line in its notes: `⏰ 18:30`. Repeating tasks
//! look like ordinary ones.

use std::{sync::Arc, time::Duration};

use almanacc_core::{
    Error, Result,
    model::Task,
    provider::{Pushed, TaskProvider},
    storage::{Database, NewTaskList, RemoteTask, RemoteTaskList, TaskChange},
    sync::now,
};
use async_trait::async_trait;
use chrono::{DateTime, NaiveTime};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::api::{Api, Failure, Request, escaped, list, text};

/// Begins the line with the time.
const CLOCK: char = '⏰';

const POLL: Duration = Duration::from_secs(60);
/// Tasks that were completed earlier are not kept on this device.
const DAYS_BACK: i64 = 90;
/// After this time everything is compared again.
const COMPARE_AFTER: i64 = 24 * 3600;

pub struct GoogleTasks {
    api: Arc<Api>,
}

impl GoogleTasks {
    pub fn new(api: Arc<Api>) -> Self {
        Self { api }
    }

    /// The address of a list, or of all lists if `list` is empty.
    fn list_url(&self, list: &str) -> String {
        let lists = format!("{}/users/@me/lists", self.api.endpoints.tasks);
        match list {
            "" => lists,
            // This name must stay as it is.
            "@default" => format!("{lists}/@default"),
            list => format!("{lists}/{}", escaped(list)),
        }
    }

    fn tasks_url(&self, list: &str) -> String {
        format!("{}/lists/{}/tasks", self.api.endpoints.tasks, escaped(list))
    }

    fn task_url(&self, list: &str, task: &str) -> String {
        format!("{}/{}", self.tasks_url(list), escaped(task))
    }

    async fn lists(&self) -> Result<Vec<NewTaskList>> {
        let mut found = Vec::new();
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.list_url("")).query("maxResults", 100);
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            found.extend(list(&answer["items"]).map(|item| NewTaskList {
                remote_id: text(&item["id"]),
                name: text(&item["title"]),
            }));
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok(found);
            }
        }
    }

    /// All tasks of a list, or those that have changed since `since`.
    async fn items(&self, of: &str, since: Option<&str>) -> Result<Vec<Value>> {
        let mut found = Vec::new();
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.tasks_url(of))
                .query("maxResults", 100)
                .query("showCompleted", true)
                // Google hides tasks that were completed on its own pages.
                .query("showHidden", true)
                .query("showAssigned", true);
            if let Some(since) = since {
                request = request
                    .query("updatedMin", since)
                    .query("showDeleted", true);
            }
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            found.extend(list(&answer["items"]).cloned());
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok(found);
            }
        }
    }

    /// Returns whether anything visible is different.
    async fn sync_tasks(&self, database: &Database, mut list: RemoteTaskList) -> Result<bool> {
        let now = now();
        let is_recent = list.compared_at.is_some_and(|at| now - at < COMPARE_AFTER);
        let since = list.synced_to.clone().filter(|_| is_recent);
        let items = self.items(&list.remote_id, since.as_deref()).await?;
        let mut tasks = Vec::new();
        let mut removed = Vec::new();
        for item in &items {
            let updated = text(&item["updated"]);
            // All times have the same form, so they can be compared as texts.
            if list.synced_to.as_ref().is_none_or(|last| *last < updated) && !updated.is_empty() {
                list.synced_to = Some(updated);
            }
            match read_task(item, list.id).filter(|_| !is_old(item, now)) {
                Some(task) => tasks.push(task),
                None => removed.push(text(&item["id"])),
            }
        }
        let complete = since.is_none();
        if complete {
            list.compared_at = Some(now);
        }
        database.apply_remote_tasks(&list, &tasks, &removed, complete)
    }

    /// The list in which the server has the task, and the task.
    async fn fetch(&self, change: &TaskChange) -> Result<Option<(bool, Value)>> {
        // An earlier attempt may have moved it, but its answer was lost.
        for (is_moved, list) in [(false, &change.base_list), (true, &change.list)] {
            if list.is_empty() || (is_moved && *list == change.base_list) {
                continue;
            }
            let request = Request::get(self.task_url(list, &change.remote_id));
            match self.api.call(request).await {
                Ok(item) if item["deleted"] == true => {}
                Ok(item) => return Ok(Some((is_moved, item))),
                Err(Failure {
                    error: Error::NotFound,
                    ..
                }) => {}
                Err(failure) => return Err(failure.error),
            }
        }
        Ok(None)
    }

    /// Looks for the task that an earlier attempt has created without learning of it.
    async fn find_created(
        &self,
        database: &Database,
        change: &TaskChange,
    ) -> Result<Option<RemoteTask>> {
        if !change.maybe_created {
            return Ok(None);
        }
        let list_id = change.task.list_id;
        for item in self.items(&change.list, None).await? {
            if let Some(found) = read_task(&item, list_id)
                && differences(&found.task, &change.task).is_empty()
                && !database.knows_task(list_id, &found.remote_id)?
            {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn create(&self, database: &Database, change: &TaskChange) -> Result<Pushed<RemoteTask>> {
        if let Some(created) = self.find_created(database, change).await? {
            return Ok(Pushed::Saved(created));
        }
        let nothing = Task {
            id: None,
            list_id: change.task.list_id,
            title: String::new(),
            notes: String::new(),
            due_date: None,
            due_time: None,
            completed: false,
        };
        let request = Request::new(Method::POST, self.tasks_url(&change.list))
            .json(&Value::Object(request_body(&nothing, &change.task)))
            .once();
        match self.api.call(request).await {
            Ok(item) => saved(&item, change),
            // The next attempt looks for it.
            Err(Failure {
                error: Error::Unconfirmed,
                ..
            }) => Err(Error::Provider("Google did not confirm the task".into())),
            Err(failure) => Err(failure.error),
        }
    }

    async fn update(&self, change: &TaskChange, base: &Task) -> Result<Pushed<RemoteTask>> {
        let Some((is_moved, mut item)) = self.fetch(change).await? else {
            return Ok(Pushed::Conflict(None));
        };
        let place = if is_moved { &change.task } else { base };
        let Some(server) = read_task(&item, place.list_id) else {
            return Ok(Pushed::Conflict(None));
        };
        let body = differences(base, &change.task);
        let theirs = differences(base, &server.task);
        // Changes of different fields go together.
        if body
            .iter()
            .any(|(field, value)| theirs.get(field).is_some_and(|other| other != value))
        {
            return Ok(Pushed::Conflict(Some(server)));
        }
        if !is_moved && change.base_list != change.list {
            let url = format!(
                "{}/move",
                self.task_url(&change.base_list, &change.remote_id)
            );
            let request =
                Request::new(Method::POST, url).query("destinationTasklist", &change.list);
            item = self.api.call(request).await?;
        }
        if !body.is_empty() {
            // The notes and the time share a field, and one of them may be new there.
            let mut wanted = change.task.clone();
            if !body.contains_key("notes") {
                wanted.notes.clone_from(&server.task.notes);
            }
            if !body.contains_key(TIME) {
                wanted.due_time.clone_from(&server.task.due_time);
            }
            let body = with_time_in_notes(body, &wanted);
            let url = self.task_url(&change.list, &text(&item["id"]));
            let request = Request::new(Method::PATCH, url).json(&Value::Object(body));
            item = self.api.call(request).await?;
        }
        saved(&item, change)
    }

    async fn delete(&self, database: &Database, change: &TaskChange) -> Result<Pushed<RemoteTask>> {
        let (list, id) = match &change.base {
            Some(base) => {
                let Some((is_moved, item)) = self.fetch(change).await? else {
                    return Ok(Pushed::Deleted);
                };
                let place = if is_moved { &change.task } else { base };
                if let Some(server) = read_task(&item, place.list_id)
                    && !differences(base, &server.task).is_empty()
                    // The task may have been edited and moved here before it was deleted.
                    && !differences(&change.task, &server.task).is_empty()
                {
                    return Ok(Pushed::Conflict(Some(server)));
                }
                let list = if is_moved {
                    &change.list
                } else {
                    &change.base_list
                };
                (list, change.remote_id.clone())
            }
            None => match self.find_created(database, change).await? {
                Some(created) => (&change.list, created.remote_id),
                None => return Ok(Pushed::Deleted),
            },
        };
        let request = Request::new(Method::DELETE, self.task_url(list, &id));
        match self.api.call(request).await {
            Ok(_)
            | Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(Pushed::Deleted),
            Err(failure) => Err(failure.error),
        }
    }
}

#[async_trait]
impl TaskProvider for GoogleTasks {
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool> {
        let mut changed = database.set_remote_task_lists(account_id, &self.lists().await?)?;
        let mut first_error = None;
        for list in database.remote_task_lists(account_id)? {
            match self.sync_tasks(database, list).await {
                Ok(any) => changed |= any,
                // It was deleted a moment ago.
                Err(Error::NotFound) => {}
                // One list that cannot be read must not hide the others.
                Err(error @ Error::Refused(_)) => {
                    first_error.get_or_insert(error);
                }
                Err(error) => return Err(error),
            }
        }
        first_error.map_or(Ok(changed), Err)
    }

    async fn push(&self, database: &Database, change: &TaskChange) -> Result<Pushed<RemoteTask>> {
        match &change.base {
            _ if change.deleted => self.delete(database, change).await,
            Some(base) => self.update(change, base).await,
            None => self.create(database, change).await,
        }
    }

    async fn create_list(&self, name: &str) -> Result<NewTaskList> {
        let request = Request::new(Method::POST, self.list_url(""))
            .json(&json!({ "title": name }))
            .once();
        match self.api.call(request).await {
            Err(Failure {
                error: Error::Unconfirmed,
                ..
            }) => Err(Error::Provider("Google did not confirm the list".into())),
            item => Ok(NewTaskList {
                remote_id: text(&item?["id"]),
                name: name.into(),
            }),
        }
    }

    async fn rename_list(&self, remote_id: &str, name: &str) -> Result<()> {
        let request =
            Request::new(Method::PATCH, self.list_url(remote_id)).json(&json!({ "title": name }));
        self.api.call(request).await?;
        Ok(())
    }

    async fn delete_list(&self, remote_id: &str) -> Result<()> {
        let main = self
            .api
            .call(Request::get(self.list_url("@default")))
            .await?;
        if main["id"] == remote_id {
            return Err(Error::Invalid(
                "Google does not allow the main list to be deleted",
            ));
        }
        let request = Request::new(Method::DELETE, self.list_url(remote_id));
        match self.api.call(request).await {
            Ok(_)
            | Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(()),
            Err(failure) => Err(failure.error),
        }
    }

    fn poll_interval(&self) -> Duration {
        POLL
    }
}

fn saved(item: &Value, change: &TaskChange) -> Result<Pushed<RemoteTask>> {
    let read = read_task(item, change.task.list_id);
    Ok(read.map_or(Pushed::Conflict(None), Pushed::Saved))
}

fn is_old(item: &Value, now: i64) -> bool {
    item["completed"]
        .as_str()
        .and_then(|time| DateTime::parse_from_rfc3339(time).ok())
        .is_some_and(|time| time.timestamp() < now - DAYS_BACK * 86_400)
}

/// Returns `None` for a deleted task.
fn read_task(item: &Value, list_id: i64) -> Option<RemoteTask> {
    if item["deleted"] == true {
        return None;
    }
    let (notes, time) = split_notes(&text(&item["notes"]));
    // Google writes a time here, but only the day counts.
    let due_date = item["due"].as_str().and_then(|due| due.get(..10));
    Some(RemoteTask {
        remote_id: text(&item["id"]),
        etag: text(&item["etag"]),
        task: Task {
            id: None,
            list_id,
            title: text(&item["title"]),
            notes,
            due_date: due_date.map(str::to_owned),
            due_time: time.filter(|_| due_date.is_some()),
            completed: item["status"] == "completed",
        },
    })
}

/// Takes the line with the time out of the notes. People can also write it on Google's own pages.
fn split_notes(notes: &str) -> (String, Option<String>) {
    let time = |line: &str| {
        let line = line.trim().strip_prefix(CLOCK)?;
        // Some keyboards add a mark that asks for the colorful form.
        let line = line.trim_start_matches('\u{fe0f}').trim();
        let time = NaiveTime::parse_from_str(line, "%H:%M").ok()?;
        Some(time.format("%H:%M").to_string())
    };
    let Some(found) = notes.lines().filter_map(time).next_back() else {
        return (notes.to_owned(), None);
    };
    let rest: Vec<_> = notes.lines().filter(|line| time(line).is_none()).collect();
    (rest.join("\n"), Some(found))
}

fn join_notes(task: &Task) -> String {
    match &task.due_time {
        None => task.notes.clone(),
        Some(time) if task.notes.is_empty() => format!("{CLOCK} {time}"),
        Some(time) => format!("{}\n{CLOCK} {time}", task.notes),
    }
}

/// Google has no such field. See `with_time_in_notes`.
const TIME: &str = "time";

fn with_time_in_notes(mut body: Map<String, Value>, task: &Task) -> Map<String, Value> {
    let has_time = body.remove(TIME).is_some();
    if has_time || body.contains_key("notes") {
        body.insert("notes".into(), json!(join_notes(task)));
    }
    body
}

fn request_body(from: &Task, to: &Task) -> Map<String, Value> {
    with_time_in_notes(differences(from, to), to)
}

/// The fields that turn `from` into `to`, in the words of Google, but with the time apart.
fn differences(from: &Task, to: &Task) -> Map<String, Value> {
    let mut body = Map::new();
    let mut set = |name: &str, value: Value| {
        body.insert(name.into(), value);
    };
    if from.title != to.title {
        set("title", json!(to.title));
    }
    if from.notes != to.notes {
        set("notes", json!(to.notes));
    }
    if from.due_time != to.due_time {
        set(TIME, json!(to.due_time));
    }
    if from.due_date != to.due_date {
        let due = to.due_date.as_ref();
        set("due", json!(due.map(|day| format!("{day}T00:00:00.000Z"))));
    }
    if from.completed != to.completed {
        let status = if to.completed {
            "completed"
        } else {
            "needsAction"
        };
        set("status", json!(status));
        if !to.completed {
            set("completed", Value::Null);
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_a_line_of_the_notes() {
        for (notes, rest, time) in [
            ("", "", None),
            ("Room 5\n", "Room 5\n", None),
            ("⏰ 18:30", "", Some("18:30")),
            (
                "Room 5\n\nBring a pen\n⏰ 18:30",
                "Room 5\n\nBring a pen",
                Some("18:30"),
            ),
            ("⏰\u{fe0f}9:05\nRoom 5", "Room 5", Some("09:05")),
            ("⏰ later", "⏰ later", None),
            ("Come at ⏰ 18:30", "Come at ⏰ 18:30", None),
        ] {
            let found = split_notes(notes);
            assert_eq!(
                (found.0.as_str(), found.1.as_deref()),
                (rest, time),
                "{notes}"
            );
        }
    }
}
