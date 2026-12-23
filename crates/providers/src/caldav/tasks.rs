//! Tasks.

use std::{collections::HashSet, time::Duration};

use almanacc_core::{
    Error, Result,
    model::Task,
    provider::{Pushed, TaskProvider},
    storage::{Database, NewTaskList, RemoteTask, RemoteTaskList, TaskChange},
    sync::now,
};
use async_trait::async_trait;
use chrono::{NaiveDate, NaiveTime};

use super::{
    ATTEMPTS, CalDav, Collection, clash, dav::Changes, ics, ics::Component, ics::Moment, is_due,
    new_file, path_of, stamp, too_busy,
};

const POLL: Duration = Duration::from_secs(60);
/// Tasks that were completed earlier are not kept on this device.
const DAYS_BACK: i64 = 90;
/// After this time everything is compared again.
const COMPARE_AFTER: i64 = 24 * 3600;
const KIND: &str = "VTODO";

const FIELDS: &[fn(&Task, &Task) -> bool] = &[
    |a, b| a.title == b.title,
    |a, b| a.notes == b.notes,
    is_same_due,
    |a, b| a.completed == b.completed,
];

fn is_same_due(a: &Task, b: &Task) -> bool {
    a.due_date == b.due_date && a.due_time == b.due_time
}

impl CalDav {
    async fn sync_tasks(
        &self,
        database: &Database,
        mut list: RemoteTaskList,
        collection: &Collection,
    ) -> Result<bool> {
        let now = now();
        let known = list.synced_to.as_deref();
        if !is_due(collection, known, list.compared_at, now, COMPARE_AFTER) {
            return Ok(false);
        }
        let is_recent = list.compared_at.is_some_and(|at| now - at < COMPARE_AFTER);
        let known = known.filter(|_| is_recent);
        let Changes {
            found,
            gone,
            complete,
            version,
        } = self.dav.changes(collection, known, KIND).await?;
        let mut tasks = Vec::new();
        let mut removed = gone;
        for file in found {
            let task = read(&file.content, list.id).filter(|_| !is_old(&file.content, now));
            match task {
                Some(task) => tasks.push(RemoteTask {
                    remote_id: file.id,
                    etag: file.etag,
                    task,
                    knows_time: true,
                }),
                None => removed.push(file.id),
            }
        }
        if !complete {
            let present: HashSet<_> = tasks.iter().map(|task| task.remote_id.as_str()).collect();
            removed.retain(|id| !present.contains(id.as_str()));
        }
        list.synced_to = version;
        if complete {
            list.compared_at = Some(now);
        }
        database.apply_remote_tasks(&list, &tasks, &removed, complete)
    }

    async fn saved_task(
        &self,
        path: &str,
        id: &str,
        change: &TaskChange,
    ) -> Result<Pushed<RemoteTask>> {
        let Some((etag, content)) = self.dav.get(path).await? else {
            return Ok(Pushed::Conflict(None));
        };
        let task = read(&content, change.task.list_id);
        Ok(task.map_or(Pushed::Conflict(None), |task| {
            Pushed::Saved(RemoteTask {
                remote_id: id.to_owned(),
                etag,
                task,
                knows_time: true,
            })
        }))
    }

    async fn create_task(&self, change: &TaskChange, id: &str) -> Result<Pushed<RemoteTask>> {
        let path = path_of(&change.list, id);
        let mut content = new_file(id, KIND);
        edit(&mut content, None, &change.task)?;
        if self.dav.put(&path, None, &content).await? {
            return self.saved_task(&path, id, change).await;
        }
        // An earlier attempt did it, but its answer was lost.
        for _ in 0..ATTEMPTS {
            let Some((etag, mut content)) = self.dav.get(&path).await? else {
                return Ok(Pushed::Conflict(None));
            };
            edit(&mut content, None, &change.task)?;
            if self.dav.put(&path, Some(&etag), &content).await? {
                return self.saved_task(&path, id, change).await;
            }
        }
        Err(too_busy())
    }

    async fn update_task(&self, change: &TaskChange, base: &Task) -> Result<Pushed<RemoteTask>> {
        let id = &change.remote_id;
        let is_moving = change.base_list != change.list;
        let (old, new) = (path_of(&change.base_list, id), path_of(&change.list, id));
        for _ in 0..ATTEMPTS {
            let mut source = &old;
            let mut current = self.dav.get(source).await?;
            if current.is_none() && is_moving {
                // An earlier attempt may have moved it, but its answer was lost.
                source = &new;
                current = self.dav.get(source).await?;
            }
            let Some((etag, mut content)) = current else {
                return Ok(Pushed::Conflict(None));
            };
            let Some(theirs) = read(&content, base.list_id) else {
                return Ok(Pushed::Conflict(None));
            };
            if clash(base, &change.task, &theirs, FIELDS) {
                return Ok(Pushed::Conflict(Some(RemoteTask {
                    remote_id: id.clone(),
                    etag,
                    task: theirs,
                    knows_time: true,
                })));
            }
            edit(&mut content, Some(base), &change.task)?;
            let done = if is_moving && source == &old {
                // It may be there already.
                let there = self.dav.get(&new).await?;
                let there = there.as_ref().map(|(etag, _)| etag.as_str());
                self.dav.put(&new, there, &content).await? && self.dav.delete(&old, &etag).await?
            } else {
                self.dav.put(source, Some(&etag), &content).await?
            };
            if done {
                return self.saved_task(&new, id, change).await;
            }
        }
        Err(too_busy())
    }

    async fn delete_task(&self, change: &TaskChange) -> Result<Pushed<RemoteTask>> {
        let id = &change.remote_id;
        let Some(base) = &change.base else {
            if !id.is_empty() {
                // It was never confirmed, but it may be there.
                self.dav.delete(&path_of(&change.list, id), "").await?;
            }
            return Ok(Pushed::Deleted);
        };
        let path = path_of(&change.base_list, id);
        for _ in 0..ATTEMPTS {
            let Some((etag, content)) = self.dav.get(&path).await? else {
                return Ok(Pushed::Deleted);
            };
            if let Some(theirs) = read(&content, base.list_id)
                && FIELDS.iter().any(|same| !same(base, &theirs))
            {
                return Ok(Pushed::Conflict(Some(RemoteTask {
                    remote_id: id.clone(),
                    etag,
                    task: theirs,
                    knows_time: true,
                })));
            }
            if self.dav.delete(&path, &etag).await? {
                return Ok(Pushed::Deleted);
            }
        }
        Err(too_busy())
    }
}

#[async_trait]
impl TaskProvider for CalDav {
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool> {
        let found = self.collections(|collection| collection.tasks).await?;
        let lists: Vec<_> = found
            .iter()
            .map(|collection| NewTaskList {
                remote_id: collection.path.clone(),
                name: collection.name.clone(),
            })
            .collect();
        let mut changed = database.set_remote_task_lists(account_id, &lists)?;
        let mut first_error = None;
        for list in database.remote_task_lists(account_id)? {
            let collection = found.iter().find(|found| found.path == list.remote_id);
            let Some(collection) = collection else {
                continue;
            };
            match self.sync_tasks(database, list, collection).await {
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
            _ if change.deleted => self.delete_task(change).await,
            Some(base) => self.update_task(change, base).await,
            None => {
                let id = database.name_new_task(change)?;
                self.create_task(change, &id).await
            }
        }
    }

    async fn create_list(&self, name: &str) -> Result<NewTaskList> {
        Ok(NewTaskList {
            remote_id: self.dav.create(name, None, KIND).await?,
            name: name.into(),
        })
    }

    async fn rename_list(&self, remote_id: &str, name: &str) -> Result<()> {
        self.dav.rename(remote_id, name).await
    }

    async fn delete_list(&self, remote_id: &str) -> Result<()> {
        self.dav.delete(remote_id, "").await.map(|_| ())
    }

    fn poll_interval(&self) -> Duration {
        POLL
    }
}

/// The task itself. Changed parts of a series are left alone.
fn position(root: &Component) -> Option<usize> {
    let is_task = |child: &Component| child.name == KIND;
    let mut children = root.children.iter();
    children
        .position(|child| is_task(child) && child.get("RECURRENCE-ID").is_none())
        .or_else(|| root.children.iter().position(is_task))
}

fn is_completed(task: &Component) -> bool {
    match task.text("STATUS").to_uppercase().as_str() {
        "COMPLETED" | "CANCELLED" => true,
        "" => task.get("COMPLETED").is_some(),
        _ => false,
    }
}

fn is_old(root: &Component, now: i64) -> bool {
    let task = position(root).map(|index| &root.children[index]);
    let completed = task
        .filter(|task| is_completed(task))
        .and_then(|task| Moment::read(root, task.get("COMPLETED")?));
    completed.is_some_and(|at| at.when().seconds() < now - DAYS_BACK * 86_400)
}

fn read(root: &Component, list_id: i64) -> Option<Task> {
    let task = &root.children[position(root)?];
    let due = task.get("DUE").and_then(|due| Moment::read(root, due));
    Some(Task {
        id: None,
        list_id,
        title: match task.text("SUMMARY") {
            title if title.is_empty() => "(no title)".into(),
            title => title,
        },
        notes: task.text("DESCRIPTION"),
        due_date: due.as_ref().map(|due| due.day().to_string()),
        due_time: due.and_then(|due| Some(due.clock()?.format("%H:%M").to_string())),
        completed: is_completed(task),
    })
}

/// Puts the fields of `task` that differ from `base` into the file.
fn edit(root: &mut Component, base: Option<&Task>, task: &Task) -> Result<()> {
    let index = position(root).ok_or(Error::NotFound)?;
    let mut component = root.children[index].clone();
    let differs = |same: fn(&Task, &Task) -> bool| base.is_none_or(|base| !same(base, task));
    if differs(|a, b| a.title == b.title) {
        component.set_text("SUMMARY", &task.title);
    }
    if differs(|a, b| a.notes == b.notes) {
        component.set_text("DESCRIPTION", &task.notes);
    }
    if differs(is_same_due) {
        set_due(root, &mut component, task)?;
    }
    let now = now();
    let is_new_state = base.map_or(task.completed, |base| base.completed != task.completed);
    if is_new_state && task.completed {
        let repeats = component.get("RRULE").is_some();
        // A repeating task is done only after its last date.
        if !repeats || !ics::advance(root, &mut component) {
            component.set("STATUS", "", "COMPLETED");
            component.set("COMPLETED", "", &ics::utc_text(now));
            component.set("PERCENT-COMPLETE", "", "100");
        }
    } else if is_new_state {
        component.set("STATUS", "", "NEEDS-ACTION");
        component.remove("COMPLETED");
        component.remove("PERCENT-COMPLETE");
    }
    stamp(&mut component, now);
    root.children[index] = component;
    Ok(())
}

fn set_due(root: &Component, component: &mut Component, task: &Task) -> Result<()> {
    let due = task
        .due_date
        .as_ref()
        .map(|date| {
            let day = NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .map_err(|_| Error::Invalid("the date is not valid"))?;
            let Some(time) = &task.due_time else {
                return Ok::<_, Error>(ics::When::Day(day));
            };
            let time = NaiveTime::parse_from_str(time, "%H:%M")
                .map_err(|_| Error::Invalid("the time is not valid"))?;
            Ok(ics::on_clock(day.and_time(time)))
        })
        .transpose()?;
    let line = due.map(|due| ics::written_like(root, component.get("DUE"), due));
    component.remove("DUE");
    component.remove("DURATION");
    let (Some(due), Some((params, value))) = (due, line) else {
        return Ok(());
    };
    component.add("DUE", &params, &value);
    // Both must be days or both be times, and a task cannot be due before it begins.
    let start = component
        .get("DTSTART")
        .and_then(|start| Moment::read(root, start));
    match (start.map(|start| start.when()), due) {
        (None, _) => {}
        (Some(ics::When::Day(start)), ics::When::Day(day)) if start < day => {}
        (Some(ics::When::At(start)), ics::When::At(at)) if start < at => {}
        _ if component.get("RRULE").is_some() => component.set("DTSTART", &params, &value),
        _ => component.remove("DTSTART"),
    }
    Ok(())
}
