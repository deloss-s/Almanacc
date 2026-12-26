//! Calendars of a server: what is synced, and local changes that wait for the server.
//!
//! An event with a waiting change keeps the state that the server knows. A sync leaves such an event
//! alone, and a refusal returns to that state.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{
    Database,
    calendar::{EVENT_COLUMNS, event, write_event},
    series,
};
use crate::{
    Result,
    model::{Event, Timestamp},
};

/// A calendar as the server lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCalendar {
    pub remote_id: String,
    pub name: String,
    pub color: String,
    /// Only for a calendar that is new here. Afterwards the user decides.
    pub visible: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalendar {
    pub id: i64,
    pub remote_id: String,
    pub sync_token: Option<String>,
    pub compared_at: Option<Timestamp>,
}

/// An event as the server has it. The id of `event` is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEvent {
    pub remote_id: String,
    pub etag: String,
    pub event: Event,
    /// For a date of a series: when it was planned originally.
    pub planned: Option<String>,
}

/// What the server must learn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventChange {
    pub event: Event,
    pub deleted: bool,
    pub remote_id: String,
    pub etag: String,
    /// The event as the server knows it, if it does.
    pub base: Option<Event>,
    planned: Option<String>,
    /// The server's names of the calendars of `event` and `base`.
    pub calendar: String,
    pub base_calendar: String,
    pub attempts: u32,
    id: i64,
    version: i64,
}

impl Database {
    /// Replaces the list of calendars. Returns whether anything is different now.
    pub fn set_remote_calendars(&self, account_id: i64, found: &[NewCalendar]) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let known: Vec<(i64, String)> = transaction
            .prepare("SELECT id, remote_id FROM calendars WHERE account_id = ?1 AND remote_id IS NOT NULL")?
            .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut changed = 0;
        for (id, remote_id) in known {
            if found.iter().all(|calendar| calendar.remote_id != remote_id) {
                changed += transaction.execute("DELETE FROM calendars WHERE id = ?1", [id])?;
            }
        }
        for calendar in found {
            changed += transaction.execute(
                "INSERT INTO calendars (account_id, remote_id, name, color, visible, read_only)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (account_id, remote_id) DO UPDATE SET
                     name = excluded.name, color = excluded.color, read_only = excluded.read_only
                 WHERE (name, color, read_only)
                    <> (excluded.name, excluded.color, excluded.read_only)",
                params![
                    account_id,
                    calendar.remote_id,
                    calendar.name,
                    calendar.color,
                    calendar.visible,
                    calendar.read_only,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(changed > 0)
    }

    /// Adds a calendar that was created on the server just now. Returns its id.
    pub fn add_remote_calendar(&self, account_id: i64, calendar: &NewCalendar) -> Result<i64> {
        Ok(self.lock().query_row(
            "INSERT INTO calendars (account_id, remote_id, name, color, visible, read_only)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET name = excluded.name
             RETURNING id",
            params![
                account_id,
                calendar.remote_id,
                calendar.name,
                calendar.color,
                calendar.visible,
                calendar.read_only,
            ],
            |row| row.get(0),
        )?)
    }

    /// The server's names of all events of a calendar that are stored here.
    pub fn remote_event_ids(&self, calendar_id: i64) -> Result<Vec<String>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT remote_id FROM events WHERE calendar_id = ?1 AND remote_id IS NOT NULL",
        )?;
        let rows = statement.query_map([calendar_id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn remote_calendars(&self, account_id: i64) -> Result<Vec<RemoteCalendar>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, remote_id, sync_token, compared_at FROM calendars
             WHERE account_id = ?1 AND remote_id IS NOT NULL ORDER BY id",
        )?;
        let rows = statement.query_map([account_id], |row| {
            Ok(RemoteCalendar {
                id: row.get(0)?,
                remote_id: row.get(1)?,
                sync_token: row.get(2)?,
                compared_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores what the server has reported for `calendar` and how far it is synced now. If the
    /// report is `complete`, events that are not in it are gone. Returns whether anything visible is
    /// different.
    pub fn apply_remote_events(
        &self,
        calendar: &RemoteCalendar,
        events: &[RemoteEvent],
        removed: &[String],
        complete: bool,
    ) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut changed = false;
        if complete {
            transaction.execute_batch("CREATE TEMP TABLE present (remote_id TEXT PRIMARY KEY)")?;
            let mut insert = transaction.prepare("INSERT OR IGNORE INTO present VALUES (?1)")?;
            for event in events {
                insert.execute([&event.remote_id])?;
            }
            drop(insert);
            changed |= transaction.execute(
                "DELETE FROM events WHERE calendar_id = ?1 AND change IS NULL
                 AND made_by IS NULL AND hidden_by IS NULL
                 AND remote_id NOT IN (SELECT remote_id FROM present)",
                [calendar.id],
            )? > 0;
            transaction.execute_batch("DROP TABLE present")?;
        }
        for remote_id in removed {
            changed |= transaction.execute(
                "DELETE FROM events WHERE calendar_id = ?1 AND remote_id = ?2 AND change IS NULL
                 AND hidden_by IS NULL",
                params![calendar.id, remote_id],
            )? > 0;
        }
        for remote in events {
            changed |= apply(&transaction, calendar.id, remote)?;
        }
        if complete {
            // Dates of a series that the app has shown, but the server does not have.
            changed |= transaction.execute(
                "DELETE FROM events WHERE calendar_id = ?1 AND change IS NULL
                 AND remote_id IS NULL AND made_by IS NULL",
                [calendar.id],
            )? > 0;
        }
        transaction.execute(
            "UPDATE calendars SET sync_token = ?2, compared_at = ?3 WHERE id = ?1",
            params![calendar.id, calendar.sync_token, calendar.compared_at],
        )?;
        transaction.commit()?;
        Ok(changed)
    }

    /// The next change that is due.
    pub fn next_event_change(
        &self,
        account_id: i64,
        now: Timestamp,
    ) -> Result<Option<EventChange>> {
        Ok(self
            .lock()
            .query_row(
                &format!(
                    "SELECT {EVENT_COLUMNS}, e.change = 'delete', coalesce(e.remote_id, ''), e.etag,
                            e.base, c.remote_id, coalesce(b.remote_id, ''), e.attempts,
                            e.change_version, e.planned
                     FROM events e JOIN calendars c ON c.id = e.calendar_id
                     LEFT JOIN calendars b ON b.id = e.base ->> 'calendarId'
                     WHERE c.account_id = ?1 AND e.change IS NOT NULL AND e.next_at <= ?2
                     ORDER BY e.next_at, e.id LIMIT 1"
                ),
                params![account_id, now],
                change,
            )
            .optional()?)
    }

    pub fn next_event_change_at(&self, account_id: i64) -> Result<Option<Timestamp>> {
        Ok(self.lock().query_row(
            "SELECT min(w.next_at) FROM
                 (SELECT calendar_id, next_at FROM events WHERE change IS NOT NULL
                  UNION ALL SELECT calendar_id, next_at FROM series_changes) w
             JOIN calendars c ON c.id = w.calendar_id
             WHERE c.account_id = ?1 AND c.remote_id IS NOT NULL",
            [account_id],
            |row| row.get(0),
        )?)
    }

    /// The server can be reached again, so what waited for that is due now.
    pub fn hurry_event_changes(&self, account_id: i64) -> Result<()> {
        self.lock().execute(
            "UPDATE events SET next_at = 0 WHERE change IS NOT NULL AND attempts > 0
             AND calendar_id IN (SELECT id FROM calendars WHERE account_id = ?1)",
            [account_id],
        )?;
        self.lock().execute(
            "UPDATE series_changes SET next_at = 0 WHERE attempts > 0
             AND calendar_id IN (SELECT id FROM calendars WHERE account_id = ?1)",
            [account_id],
        )?;
        Ok(())
    }

    /// The server has the change, and now has the event as in `result`, or no longer has it. An
    /// event that was changed again meanwhile keeps its new state and waits once more.
    pub fn finish_event_change(
        &self,
        change: &EventChange,
        result: Option<&RemoteEvent>,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let is_last = transaction
            .prepare("SELECT 1 FROM events WHERE id = ?1 AND change_version = ?2")?
            .exists(params![change.id, change.version])?;
        match (result, is_last) {
            (None, true) => {
                transaction.execute("DELETE FROM events WHERE id = ?1", [change.id])?;
            }
            // Deleted there and changed here since then, so it is created again.
            (None, false) => {
                transaction.execute(
                    "UPDATE events SET base = NULL, remote_id = NULL, etag = '', attempts = 0
                     WHERE id = ?1",
                    [change.id],
                )?;
            }
            (Some(remote), true) => write_remote(&transaction, change.id, remote)?,
            (Some(remote), false) => {
                transaction.execute(
                    "UPDATE events SET base = ?2, remote_id = ?3, etag = ?4, attempts = 0
                     WHERE id = ?1",
                    params![
                        change.id,
                        to_json(&remote.event),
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
    pub fn postpone_event_change(&self, change: &EventChange, next_at: Timestamp) -> Result<()> {
        self.lock().execute(
            "UPDATE events SET attempts = attempts + 1, next_at = ?2 WHERE id = ?1",
            params![change.id, next_at],
        )?;
        Ok(())
    }

    /// Remembers the identifier under which an event is about to be created, so that another
    /// attempt cannot create it twice.
    pub fn name_new_event(&self, change: &mut EventChange) -> Result<()> {
        if change.remote_id.is_empty() {
            change.remote_id = crate::random_id();
            self.lock().execute(
                "UPDATE events SET remote_id = ?2 WHERE id = ?1",
                params![change.id, change.remote_id],
            )?;
        }
        Ok(())
    }

    /// The change is not possible. The event returns to `server`, and the user learns why.
    pub fn reject_event_change(
        &self,
        account_id: i64,
        change: &EventChange,
        server: Option<&RemoteEvent>,
        notice: &str,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        match server {
            Some(remote) => write_remote(&transaction, change.id, remote)?,
            None => {
                transaction.execute("DELETE FROM events WHERE id = ?1", [change.id])?;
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

impl EventChange {
    /// The event before the change, as the server knows it.
    pub fn before(&self) -> Option<RemoteEvent> {
        self.base.as_ref().map(|event| RemoteEvent {
            remote_id: self.remote_id.clone(),
            etag: self.etag.clone(),
            event: event.clone(),
            planned: self.planned.clone(),
        })
    }
}

/// Notes that the user has saved or deleted an event of a server's calendar. `before` is the state
/// until now, `None` for a new event.
pub(super) fn add_change(
    connection: &Connection,
    id: i64,
    kind: &str,
    before: Option<&Event>,
    next_at: Timestamp,
) -> Result<()> {
    connection.execute(
        "UPDATE events SET base = CASE WHEN change IS NULL THEN ?3 ELSE base END,
                change = ?2, change_version = change_version + 1, attempts = 0, next_at = ?4
         WHERE id = ?1",
        params![id, kind, before.map(to_json), next_at],
    )?;
    Ok(())
}

fn apply(connection: &Connection, calendar_id: i64, remote: &RemoteEvent) -> Result<bool> {
    let series = remote.event.series.as_deref();
    if series::is_changing(connection, calendar_id, &remote.remote_id, series)? {
        return Ok(false);
    }
    // An event that the user is moving to another calendar still belongs to this one there.
    let known: Option<(i64, String, bool)> = connection
        .prepare_cached(
            "SELECT id, etag, change IS NOT NULL FROM events
             WHERE remote_id = ?2 AND (calendar_id = ?1 OR base ->> 'calendarId' = ?1)",
        )?
        .query_row(params![calendar_id, remote.remote_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    let id = match known {
        Some((_, _, true)) => return Ok(false),
        Some((_, etag, _)) if !etag.is_empty() && etag == remote.etag => return Ok(false),
        Some((id, ..)) => id,
        None => {
            // A date that was shown before the server had it keeps its id, because it may be open.
            let stand_in = connection
                .prepare_cached(
                    "SELECT id FROM events WHERE calendar_id = ?1 AND series = ?2 AND planned = ?3
                     AND remote_id IS NULL AND change IS NULL AND made_by IS NULL",
                )?
                .query_row(params![calendar_id, series, remote.planned], |row| {
                    row.get(0)
                })
                .optional()?;
            let event = Event {
                id: stand_in,
                ..remote.event.clone()
            };
            write_event(connection, &event)?
        }
    };
    write_remote(connection, id, remote)?;
    Ok(true)
}

fn write_remote(connection: &Connection, id: i64, remote: &RemoteEvent) -> Result<()> {
    let event = Event {
        id: Some(id),
        ..remote.event.clone()
    };
    write_event(connection, &event)?;
    connection.execute(
        "UPDATE events SET remote_id = ?2, etag = ?3, change = NULL, base = NULL, attempts = 0,
                next_at = 0, series = ?4, planned = ?5 WHERE id = ?1",
        params![
            id,
            remote.remote_id,
            remote.etag,
            remote.event.series,
            remote.planned
        ],
    )?;
    Ok(())
}

fn change(row: &Row<'_>) -> rusqlite::Result<EventChange> {
    let base: Option<String> = row.get(16)?;
    Ok(EventChange {
        event: event(row)?,
        id: row.get(0)?,
        deleted: row.get(13)?,
        remote_id: row.get(14)?,
        etag: row.get(15)?,
        base: base.and_then(|json| serde_json::from_str(&json).ok()),
        calendar: row.get(17)?,
        base_calendar: row.get(18)?,
        attempts: row.get(19)?,
        version: row.get(20)?,
        planned: row.get(21)?,
    })
}

fn to_json(event: &Event) -> String {
    serde_json::to_string(event).expect("events are plain values")
}
