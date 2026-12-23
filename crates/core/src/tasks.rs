//! Carries out the changes of tasks that `storage::remote_tasks` keeps, by the rules of `calendar`.

use crate::{
    Error, Result,
    model::{Task, Timestamp},
    outbox::{MOST_ATTEMPTS, pause},
    provider::{Pushed, TaskProvider},
    storage::{Database, TaskChange},
};

/// Sends all changes of tasks that are due. Returns whether there were any, or an error when the
/// connection or the sign-in failed.
pub async fn push(
    database: &Database,
    provider: &dyn TaskProvider,
    account_id: i64,
    now: Timestamp,
) -> Result<bool> {
    let mut any = false;
    while let Some(change) = database.next_task_change(account_id, now)? {
        any = true;
        if !change.deleted {
            database.note_creation(&change)?;
        }
        let refused = |reason: &str| {
            let action = if change.deleted {
                "Not deleted"
            } else {
                "Not saved"
            };
            let title = &change.task.title;
            let notice = format!("{action}: “{title}”. Reason: {reason}");
            database.reject_task_change(account_id, &change, change.before().as_ref(), &notice)
        };
        match provider.push(database, &change).await {
            Ok(Pushed::Saved(task)) => database.finish_task_change(&change, Some(&task))?,
            Ok(Pushed::Deleted) => database.finish_task_change(&change, None)?,
            Ok(Pushed::Conflict(server)) => {
                let notice = conflict(&change, server.is_some());
                database.reject_task_change(account_id, &change, server.as_ref(), &notice)?;
            }
            Err(Error::Refused(reason)) => refused(&reason)?,
            Err(error @ (Error::Invalid(_) | Error::NotFound)) => refused(&error.to_string())?,
            Err(Error::Provider(reason)) if change.attempts + 1 >= MOST_ATTEMPTS => {
                refused(&reason)?;
            }
            Err(error) => {
                database.postpone_task_change(&change, now + pause(change.attempts))?;
                if !matches!(error, Error::Provider(_)) {
                    return Err(error);
                }
            }
        }
    }
    Ok(any)
}

fn conflict(change: &TaskChange, still_there: bool) -> String {
    let title = &change.base.as_ref().unwrap_or(&change.task).title;
    if change.deleted {
        return format!("“{title}” was changed somewhere else in the meantime. It was not deleted");
    }
    let what = if still_there {
        "The other version stays"
    } else {
        "It was deleted there"
    };
    format!(
        "“{title}” was changed somewhere else in the meantime. {what}. Your version was: {}",
        summary(&change.task)
    )
}

fn summary(task: &Task) -> String {
    let due = task.due_date.clone().unwrap_or_default();
    let time = task.due_time.clone().unwrap_or_default();
    let done = if task.completed { "completed" } else { "" };
    [task.title.as_str(), &due, &time, done, &task.notes]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
