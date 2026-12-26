//! Changes of whole series.
//!
//! The new dates are shown at once and the old ones hidden, until the server has the change. Then the
//! calendar is read again, and the server's own dates replace them. A refusal brings the old ones back.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{
    Database,
    calendar::{EVENT_COLUMNS, event, find_event, writable, write_event},
};
use crate::{
    Error, Result,
    model::{Event, Timestamp},
};

const WAITING: Error =
    Error::Invalid("this event is still on its way to the server. Try again in a moment");

/// A date of a series and when it was planned.
pub type Planned = (Event, String);

/// An event together with the others of its series, or alone.
#[derive(Debug, Clone)]
pub struct SeriesDates {
    pub event: Event,
    /// Empty for an event that does not repeat.
    pub planned: String,
    pub dates: Vec<Planned>,
}

/// What the user wants, and how it looks.
#[derive(Debug, Clone)]
pub struct NewSeriesChange<'a> {
    /// The event that was opened, or `None` for a new series.
    pub before: Option<&'a SeriesDates>,
    /// What it becomes. `None` deletes.
    pub event: Option<&'a Event>,
    pub following: bool,
    pub new_rule: bool,
    /// The dates that take the place of those that change.
    pub dates: Vec<Planned>,
    pub next_at: Timestamp,
}

/// What the server must learn of a series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesChange {
    pub id: i64,
    /// The server's names.
    pub series: String,
    pub calendar: String,
    pub base_calendar: String,
    pub planned: String,
    pub new_id: String,
    /// Dates before `planned` stay as they are.
    pub following: bool,
    /// The user has chosen another rule. Otherwise single changed dates stay.
    pub new_rule: bool,
    pub before: Option<Event>,
    pub event: Option<Event>,
    pub attempts: u32,
}

impl Database {
    /// All dates of the series of an event that are shown.
    pub fn series_dates(&self, id: i64) -> Result<SeriesDates> {
        let connection = self.lock();
        let opened = find_event(&connection, id)?.ok_or(Error::NotFound)?;
        let planned: Option<String> =
            connection.query_row("SELECT planned FROM events WHERE id = ?1", [id], |row| {
                row.get(0)
            })?;
        let mut statement = connection.prepare(&format!(
            "SELECT {EVENT_COLUMNS}, coalesce(e.planned, '') FROM events e
             WHERE e.calendar_id = ?1 AND e.series = ?2 AND e.hidden_by IS NULL
               AND e.change IS NOT 'delete' ORDER BY e.planned"
        ))?;
        let dates = statement.query_map(params![opened.calendar_id, opened.series], |row| {
            Ok((event(row)?, row.get(13)?))
        })?;
        Ok(SeriesDates {
            dates: dates.collect::<rusqlite::Result<_>>()?,
            planned: planned.unwrap_or_default(),
            event: opened,
        })
    }

    /// Shows a change of a series and notes it for the server. Returns its id for `undo_series`.
    pub fn change_series(&self, change: &NewSeriesChange<'_>) -> Result<i64> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let new_id = crate::random_id();
        let opened = change.before.map(|before| &before.event);
        let place = change.event.or(opened).ok_or(Error::NotFound)?.calendar_id;
        let target = writable(&transaction, place)?;
        let mut series = String::new();
        if let Some(opened) = opened {
            let id = opened.id.ok_or(Error::NotFound)?;
            let source = writable(&transaction, opened.calendar_id)?;
            if source.account_id != target.account_id {
                return Err(Error::Invalid(
                    "a repeating event cannot move to another account",
                ));
            }
            if source.is_remote {
                series = name_on_server(&transaction, id, opened)?;
            } else {
                // Nobody has to confirm the earlier changes.
                settle(&transaction, opened.calendar_id)?;
                series = opened.series.clone().unwrap_or_else(|| new_id.clone());
            }
        }
        transaction.execute(
            "INSERT INTO series_changes (calendar_id, base_calendar_id, series, planned, new_id,
                                         following, new_rule, before, event, next_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                place,
                opened.map_or(place, |opened| opened.calendar_id),
                series,
                change.before.map_or("", |before| &before.planned),
                new_id,
                change.following,
                change.new_rule,
                opened.map(to_json),
                change.event.map(to_json),
                change.next_at,
            ],
        )?;
        let id = transaction.last_insert_rowid();
        if let (Some(before), Some(opened)) = (change.before, opened) {
            transaction.execute(
                "UPDATE events SET hidden_by = ?1 WHERE id = ?2",
                params![id, opened.id],
            )?;
            // A change of a single date that is on its way must arrive before this one.
            transaction.execute(
                "UPDATE events SET hidden_by = ?1, next_at = 0
                 WHERE calendar_id = ?2 AND series = ?3 AND hidden_by IS NULL
                   AND (NOT ?4 OR planned >= ?5)",
                params![
                    id,
                    opened.calendar_id,
                    opened.series,
                    change.following,
                    before.planned
                ],
            )?;
        }
        if let Some(event) = change.event {
            let name = if change.following || series.is_empty() {
                &new_id
            } else {
                &series
            };
            let repeats = !event.repeat.is_empty()
                || (!change.new_rule && opened.is_some_and(|opened| opened.series.is_some()));
            if repeats {
                write_rule(&transaction, place, name, &event.repeat)?;
            }
            for (date, planned) in &change.dates {
                let row = write_event(
                    &transaction,
                    &Event {
                        id: None,
                        series: repeats.then(|| name.clone()),
                        ..date.clone()
                    },
                )?;
                transaction.execute(
                    "UPDATE events SET made_by = ?2, planned = ?3 WHERE id = ?1",
                    params![row, id, repeats.then_some(planned)],
                )?;
            }
        }
        transaction.commit()?;
        Ok(id)
    }

    /// Takes a change back. Returns false if it may have reached the server already.
    pub fn undo_series(&self, id: i64, now: Timestamp) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let is_waiting = transaction
            .prepare(
                "SELECT 1 FROM series_changes s JOIN calendars c ON c.id = s.calendar_id
                 WHERE s.id = ?1 AND (c.remote_id IS NULL OR (s.attempts = 0 AND s.next_at > ?2))",
            )?
            .exists(params![id, now])?;
        if is_waiting {
            take_back(&transaction, id)?;
        }
        transaction.commit()?;
        Ok(is_waiting)
    }

    pub fn next_series_change(
        &self,
        account_id: i64,
        now: Timestamp,
    ) -> Result<Option<SeriesChange>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT s.id, s.series, c.remote_id, b.remote_id, s.planned, s.new_id, s.following,
                        s.new_rule, s.before, s.event, s.attempts
                 FROM series_changes s JOIN calendars c ON c.id = s.calendar_id
                 JOIN calendars b ON b.id = s.base_calendar_id
                 WHERE c.account_id = ?1 AND c.remote_id IS NOT NULL AND s.next_at <= ?2
                 ORDER BY s.next_at, s.id LIMIT 1",
                params![account_id, now],
                change,
            )
            .optional()?)
    }

    /// The server has the change. Its own dates come with the next sync, which reads everything.
    pub fn finish_series_change(&self, id: i64) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        read_again(&transaction, id)?;
        confirm(&transaction, id)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn postpone_series_change(&self, id: i64, next_at: Timestamp) -> Result<()> {
        self.lock().execute(
            "UPDATE series_changes SET attempts = attempts + 1, next_at = ?2 WHERE id = ?1",
            params![id, next_at],
        )?;
        Ok(())
    }

    /// The change is not possible. The old dates come back, and the user learns why.
    pub fn reject_series_change(&self, account_id: i64, id: i64, notice: &str) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        take_back(&transaction, id)?;
        transaction.execute(
            "INSERT INTO notices (account_id, text) VALUES (?1, ?2)",
            params![account_id, notice],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Stores how the series of a calendar repeat. Returns whether anything is different.
    pub fn set_series(
        &self,
        calendar_id: i64,
        found: &[(String, String)],
        complete: bool,
    ) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut changed = false;
        for (id, repeat) in found {
            if !is_changing(&transaction, calendar_id, id, None)? {
                changed |= write_rule(&transaction, calendar_id, id, repeat)?;
            }
        }
        if complete {
            transaction.execute(
                "DELETE FROM series WHERE calendar_id = ?1
                 AND id NOT IN (SELECT series FROM events WHERE calendar_id = ?1 AND series IS NOT NULL)",
                [calendar_id],
            )?;
        }
        transaction.commit()?;
        Ok(changed)
    }
}

/// The server's name of the series that an event belongs to, or of the event itself.
fn name_on_server(connection: &Connection, id: i64, event: &Event) -> Result<String> {
    let (name, is_waiting): (Option<String>, bool) = connection.query_row(
        "SELECT coalesce(series, remote_id),
                remote_id IS NULL OR hidden_by IS NOT NULL OR (change IS NOT NULL AND base IS NULL)
         FROM events WHERE id = ?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    match name {
        Some(name) if !is_waiting && !is_changing(connection, event.calendar_id, &name, None)? => {
            Ok(name)
        }
        _ => Err(WAITING),
    }
}

/// Refuses to change a date that only stands in for the one of the server.
pub(super) fn check_date(connection: &Connection, id: i64) -> Result<()> {
    let is_stand_in = connection
        .prepare("SELECT 1 FROM events WHERE id = ?1 AND remote_id IS NULL AND change IS NULL")?
        .exists([id])?;
    if is_stand_in { Err(WAITING) } else { Ok(()) }
}

/// Whether a change of this series waits. What the server says about it is old then.
pub(super) fn is_changing(
    connection: &Connection,
    calendar_id: i64,
    name: &str,
    series: Option<&str>,
) -> Result<bool> {
    Ok(connection
        .prepare_cached(
            "SELECT 1 FROM series_changes WHERE ?1 IN (calendar_id, base_calendar_id)
             AND (series IN (?2, ?3) OR new_id IN (?2, ?3))",
        )?
        .exists(params![calendar_id, name, series])?)
}

fn write_rule(connection: &Connection, calendar_id: i64, id: &str, repeat: &str) -> Result<bool> {
    let changed = connection.execute(
        "INSERT INTO series (calendar_id, id, repeat) VALUES (?1, ?2, ?3)
         ON CONFLICT DO UPDATE SET repeat = excluded.repeat WHERE repeat <> excluded.repeat",
        params![calendar_id, id, repeat],
    )?;
    Ok(changed > 0)
}

fn confirm(connection: &Connection, id: i64) -> Result<()> {
    connection.execute("DELETE FROM events WHERE hidden_by = ?1", [id])?;
    connection.execute("UPDATE events SET made_by = NULL WHERE made_by = ?1", [id])?;
    connection.execute("DELETE FROM series_changes WHERE id = ?1", [id])?;
    Ok(())
}

/// Confirms all changes of a calendar that is only on this device.
fn settle(connection: &Connection, calendar_id: i64) -> Result<()> {
    let waiting: Vec<i64> = connection
        .prepare("SELECT id FROM series_changes WHERE ?1 IN (calendar_id, base_calendar_id)")?
        .query_map([calendar_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    waiting
        .into_iter()
        .try_for_each(|id| confirm(connection, id))
}

fn take_back(connection: &Connection, id: i64) -> Result<()> {
    read_again(connection, id)?;
    connection.execute("DELETE FROM events WHERE made_by = ?1", [id])?;
    connection.execute(
        "UPDATE events SET hidden_by = NULL WHERE hidden_by = ?1",
        [id],
    )?;
    connection.execute(
        "UPDATE series SET repeat = coalesce(c.before ->> 'repeat', repeat)
         FROM series_changes c
         WHERE c.id = ?1 AND NOT c.following AND series.id = c.series
           AND series.calendar_id = c.base_calendar_id",
        [id],
    )?;
    connection.execute("DELETE FROM series_changes WHERE id = ?1", [id])?;
    Ok(())
}

/// A sync has left out the series while it was changing, so the next one must read everything.
fn read_again(connection: &Connection, id: i64) -> Result<()> {
    connection.execute(
        "UPDATE calendars SET sync_token = NULL, compared_at = NULL
         WHERE id IN (SELECT calendar_id FROM series_changes WHERE id = ?1
                      UNION SELECT base_calendar_id FROM series_changes WHERE id = ?1)",
        [id],
    )?;
    Ok(())
}

fn change(row: &Row<'_>) -> rusqlite::Result<SeriesChange> {
    let event = |json: Option<String>| json.and_then(|json| serde_json::from_str(&json).ok());
    Ok(SeriesChange {
        id: row.get(0)?,
        series: row.get(1)?,
        calendar: row.get(2)?,
        base_calendar: row.get(3)?,
        planned: row.get(4)?,
        new_id: row.get(5)?,
        following: row.get(6)?,
        new_rule: row.get(7)?,
        before: event(row.get(8)?),
        event: event(row.get(9)?),
        attempts: row.get(10)?,
    })
}

fn to_json(event: &Event) -> String {
    serde_json::to_string(event).expect("events are plain values")
}
