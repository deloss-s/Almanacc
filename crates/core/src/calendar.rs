//! Carries out the changes of events that `storage::remote_calendar` keeps.
//!
//! The rules are those of the outbox: a temporary failure is tried again with growing pauses, and a
//! refusal is undone here and reported. If somebody else has changed the event meanwhile, the
//! server's version stays and the user sees what the own one was.

use chrono::{Local, TimeZone};

use crate::{
    Error, Result,
    model::{Event, EventTime, Timestamp},
    outbox::pause,
    provider::{CalendarProvider, Pushed},
    storage::{Database, EventChange},
};

const MOST_ATTEMPTS: u32 = 8;

/// Sends all changes of events that are due. Returns whether there were any, or an error when the
/// connection or the sign-in failed.
pub async fn push(
    database: &Database,
    provider: &dyn CalendarProvider,
    account_id: i64,
    now: Timestamp,
) -> Result<bool> {
    let mut any = false;
    while let Some(mut change) = database.next_event_change(account_id, now)? {
        any = true;
        if !change.deleted {
            database.name_new_event(&mut change)?;
        }
        let refused = |reason: &str| {
            let action = if change.deleted {
                "Not deleted"
            } else {
                "Not saved"
            };
            let title = &change.event.title;
            let notice = format!("{action}: “{title}”. Reason: {reason}");
            database.reject_event_change(account_id, &change, change.before().as_ref(), &notice)
        };
        match provider.push(&change).await {
            Ok(Pushed::Saved(event)) => database.finish_event_change(&change, Some(&event))?,
            Ok(Pushed::Deleted) => database.finish_event_change(&change, None)?,
            Ok(Pushed::Conflict(server)) => {
                let notice = conflict(&change, server.is_some());
                database.reject_event_change(account_id, &change, server.as_ref(), &notice)?;
            }
            Err(Error::Refused(reason)) => refused(&reason)?,
            Err(error @ (Error::Invalid(_) | Error::NotFound)) => refused(&error.to_string())?,
            Err(Error::Provider(reason)) if change.attempts + 1 >= MOST_ATTEMPTS => {
                refused(&reason)?;
            }
            Err(error) => {
                database.postpone_event_change(&change, now + pause(change.attempts))?;
                if !matches!(error, Error::Provider(_)) {
                    return Err(error);
                }
            }
        }
    }
    Ok(any)
}

fn conflict(change: &EventChange, still_there: bool) -> String {
    let title = &change.event.title;
    let what = match (change.deleted, still_there) {
        (true, _) => "It was not deleted".to_owned(),
        (false, there) => format!(
            "{}. Your version was: {}",
            if there {
                "The other version stays"
            } else {
                "It was deleted there"
            },
            summary(&change.event)
        ),
    };
    format!("“{title}” was changed somewhere else in the meantime. {what}")
}

fn summary(event: &Event) -> String {
    let time = match &event.time {
        EventTime::Timed { starts_at, ends_at } => {
            let text = |at: &i64, format: &str| {
                Local
                    .timestamp_opt(*at, 0)
                    .single()
                    .map_or(String::new(), |at| at.format(format).to_string())
            };
            format!(
                "{} – {}",
                text(starts_at, "%Y-%m-%d %H:%M"),
                text(ends_at, "%H:%M")
            )
        }
        EventTime::AllDay {
            start_date,
            end_date,
        } if start_date == end_date => start_date.clone(),
        EventTime::AllDay {
            start_date,
            end_date,
        } => format!("{start_date} – {end_date}"),
    };
    [
        &event.title,
        &time,
        &event.location,
        &event.guests,
        &event.description,
    ]
    .into_iter()
    .filter(|text| !text.is_empty())
    .cloned()
    .collect::<Vec<_>>()
    .join(", ")
}
