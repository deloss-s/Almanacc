//! Carries out the changes of contacts that `storage::remote_contacts` keeps, by the rules of
//! `calendar`.

use std::time::{Duration, Instant};

use crate::{
    Error, Result,
    model::{Card, Contact, Timestamp},
    outbox::{MOST_ATTEMPTS, pause},
    provider::{ContactProvider, Pushed},
    storage::{ContactChange, Database},
};

/// An import can leave thousands of changes. Other services of the account get a turn in between.
const LONGEST_TURN: Duration = Duration::from_secs(20);

/// Sends changes of contacts that are due, for a while. Returns whether there were any, or an error
/// when the connection or the sign-in failed.
pub async fn push(
    database: &Database,
    provider: &dyn ContactProvider,
    account_id: i64,
    now: Timestamp,
) -> Result<bool> {
    let started = Instant::now();
    let mut any = false;
    while started.elapsed() < LONGEST_TURN
        && let Some(change) = database.next_contact_change(account_id, now)?
    {
        any = true;
        if !change.deleted {
            database.note_contact_creation(&change)?;
        }
        let refused = |reason: &str| {
            let action = if change.deleted {
                "Not deleted"
            } else {
                "Not saved"
            };
            let title = change.contact.card.title();
            let notice = format!("{action}: “{title}”. Reason: {reason}");
            database.reject_contact_change(&change, change.before().as_ref(), &notice)
        };
        match provider.push(database, &change).await {
            Ok(Pushed::Saved(contact)) => {
                database.finish_contact_change(&change, Some(&contact))?;
            }
            Ok(Pushed::Deleted) => database.finish_contact_change(&change, None)?,
            Ok(Pushed::Conflict(server)) => {
                let notice = conflict(&change, server.is_some());
                database.reject_contact_change(&change, server.as_ref(), &notice)?;
            }
            Err(Error::Refused(reason)) => refused(&reason)?,
            Err(error @ (Error::Invalid(_) | Error::NotFound)) => refused(&error.to_string())?,
            Err(Error::Provider(reason)) if change.attempts + 1 >= MOST_ATTEMPTS => {
                refused(&reason)?;
            }
            Err(error) => {
                database.postpone_contact_change(&change, now + pause(change.attempts))?;
                if !matches!(error, Error::Provider(_)) {
                    return Err(error);
                }
            }
        }
    }
    Ok(any)
}

/// Whether two people have changed the same field of a contact differently.
pub fn clash(base: &Card, mine: &Card, theirs: &Card) -> bool {
    let fields: [fn(&Card, &Card) -> bool; 8] = [
        |a, b| {
            (&a.given_name, &a.middle_name, &a.family_name)
                == (&b.given_name, &b.middle_name, &b.family_name)
        },
        |a, b| a.company == b.company,
        |a, b| a.job_title == b.job_title,
        |a, b| a.emails == b.emails,
        |a, b| a.phones == b.phones,
        |a, b| a.addresses == b.addresses,
        |a, b| a.birthday == b.birthday,
        |a, b| a.notes == b.notes,
    ];
    fields
        .iter()
        .any(|same| !same(base, mine) && !same(base, theirs) && !same(mine, theirs))
}

fn conflict(change: &ContactChange, still_there: bool) -> String {
    let title = change.base.as_ref().unwrap_or(&change.contact).card.title();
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
        summary(&change.contact)
    )
}

fn summary(contact: &Contact) -> String {
    let card = &contact.card;
    let details = card.phones.iter().chain(&card.emails);
    [card.title(), card.company.clone(), card.job_title.clone()]
        .into_iter()
        .chain(details.map(|detail| detail.value.clone()))
        .chain([
            card.birthday.clone().unwrap_or_default(),
            card.notes.clone(),
        ])
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
