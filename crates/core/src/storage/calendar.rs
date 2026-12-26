use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Database, remote_calendar, series};
use crate::{
    Error, Result,
    model::{Calendar, Event, EventTime, Timestamp, reminders},
};

/// Columns of an `Event` in the table alias `e`.
pub(super) const EVENT_COLUMNS: &str = "e.id, e.calendar_id, e.title, e.starts_at, e.ends_at, e.start_date, e.end_date, e.location, \
     e.description, e.guests, e.reminders, e.series, \
     (SELECT s.repeat FROM series s WHERE s.calendar_id = e.calendar_id AND s.id = e.series)";

/// Undo is possible for a few seconds. The server learns of a deletion only after that.
pub(super) const DELETE_DELAY: i64 = 8;

/// What a calendar allows.
pub(super) struct Rights {
    pub account_id: i64,
    read_only: bool,
    pub is_remote: bool,
}

impl Database {
    pub fn add_calendar(
        &self,
        account_id: i64,
        name: &str,
        color: &str,
        read_only: bool,
    ) -> Result<i64> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO calendars (account_id, name, color, read_only) VALUES (?1, ?2, ?3, ?4)",
            params![account_id, name, color, read_only],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// The account of a calendar and the server's name of it, if it is on a server.
    pub fn calendar_place(&self, id: i64) -> Result<(i64, Option<String>)> {
        self.lock()
            .query_row(
                "SELECT account_id, remote_id FROM calendars WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn rename_calendar(&self, id: i64, name: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE calendars SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// Deletes a calendar from this device, with its events.
    pub fn remove_calendar(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM calendars WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn calendars(&self) -> Result<Vec<Calendar>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, account_id, name, coalesce(own_color, color), visible, read_only,
                    own_color IS NOT NULL,
                    coalesce(remote_id = (SELECT address FROM accounts WHERE id = account_id), 0)
             FROM calendars
             WHERE account_id IN (SELECT id FROM accounts WHERE calendar)
             ORDER BY account_id, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Calendar {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                color: row.get(3)?,
                visible: row.get(4)?,
                read_only: row.get(5)?,
                own_color: row.get(6)?,
                is_main: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Gives a calendar a color of its own on this device, or `None` for the original one.
    pub fn set_calendar_color(&self, id: i64, color: Option<&str>) -> Result<()> {
        self.set_own_color("calendars", id, color)
    }

    pub fn set_calendar_visible(&self, id: i64, visible: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE calendars SET visible = ?2 WHERE id = ?1",
            params![id, visible],
        )?;
        Ok(())
    }

    /// Events of visible calendars that touch the period. The end of both ranges is exclusive.
    /// All-day events are compared by date, so the caller passes its local dates as well.
    pub fn events(&self, times: (Timestamp, Timestamp), dates: (&str, &str)) -> Result<Vec<Event>> {
        self.events_in(times, dates, "c.visible AND a.calendars_visible")
    }

    /// The same with hidden calendars. A widget has a choice of its own.
    pub fn all_events(
        &self,
        times: (Timestamp, Timestamp),
        dates: (&str, &str),
    ) -> Result<Vec<Event>> {
        self.events_in(times, dates, "true")
    }

    fn events_in(
        &self,
        (from, to): (Timestamp, Timestamp),
        (from_date, to_date): (&str, &str),
        shown: &str,
    ) -> Result<Vec<Event>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {EVENT_COLUMNS}
             FROM events e JOIN calendars c ON c.id = e.calendar_id
             JOIN accounts a ON a.id = c.account_id
             WHERE {shown} AND a.calendar AND e.change IS NOT 'delete' AND e.hidden_by IS NULL
               AND ((e.starts_at < ?2 AND (e.ends_at > ?1 OR e.starts_at >= ?1))
                 OR (e.start_date < ?4 AND e.end_date >= ?3))
             ORDER BY e.start_date IS NULL, e.start_date, e.starts_at, e.ends_at DESC, e.id"
        ))?;
        let rows = statement.query_map(params![from, to, from_date, to_date], event)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything in a calendar that is on this device, also if the calendar is hidden.
    pub fn events_of(&self, calendar_id: i64) -> Result<Vec<Event>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {EVENT_COLUMNS} FROM events e
             WHERE e.calendar_id = ?1 AND e.change IS NOT 'delete' AND e.hidden_by IS NULL
             ORDER BY coalesce(e.start_date, date(e.starts_at, 'unixepoch')), e.id"
        ))?;
        let rows = statement.query_map([calendar_id], event)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates or updates an event for the user and returns its id. An event that was deleted
    /// meanwhile is created again.
    pub fn save_event(&self, event: &Event, now: Timestamp) -> Result<i64> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let target = writable(&transaction, event.calendar_id)?;
        let mut before = match event.id {
            Some(id) => find_event(&transaction, id)?,
            None => None,
        };
        if let Some(old) = &before {
            let source = writable(&transaction, old.calendar_id)?;
            if let (true, Some(id)) = (source.is_remote, old.id) {
                series::check_date(&transaction, id)?;
            }
            if source.account_id != target.account_id {
                // The other account knows nothing of this event, so it gets a new one.
                remove(&transaction, old, &source, now)?;
                before = None;
            }
        }
        let wanted = Event {
            id: before.as_ref().and_then(|old| old.id),
            ..event.clone()
        };
        let id = write_event(&transaction, &wanted)?;
        if target.is_remote {
            remote_calendar::add_change(&transaction, id, "save", before.as_ref(), now)?;
        }
        transaction.commit()?;
        Ok(id)
    }

    /// Stores an event that comes from a provider, also in a read-only calendar.
    pub fn import_event(&self, event: &Event) -> Result<i64> {
        write_event(&self.lock(), event)
    }

    pub fn delete_event(&self, id: i64, now: Timestamp) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let event = find_event(&transaction, id)?.ok_or(Error::NotFound)?;
        let rights = writable(&transaction, event.calendar_id)?;
        if rights.is_remote {
            series::check_date(&transaction, id)?;
        }
        remove(&transaction, &event, &rights, now + DELETE_DELAY)?;
        transaction.commit()?;
        Ok(())
    }
}

pub(super) fn writable(connection: &Connection, calendar_id: i64) -> Result<Rights> {
    let rights = connection
        .query_row(
            "SELECT account_id, read_only, remote_id IS NOT NULL FROM calendars WHERE id = ?1",
            [calendar_id],
            |row| {
                Ok(Rights {
                    account_id: row.get(0)?,
                    read_only: row.get(1)?,
                    is_remote: row.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    if rights.read_only {
        Err(Error::ReadOnly)
    } else {
        Ok(rights)
    }
}

fn remove(
    connection: &Connection,
    event: &Event,
    rights: &Rights,
    next_at: Timestamp,
) -> Result<()> {
    let id = event.id.ok_or(Error::NotFound)?;
    if rights.is_remote {
        remote_calendar::add_change(connection, id, "delete", Some(event), next_at)
    } else {
        connection.execute("DELETE FROM events WHERE id = ?1", [id])?;
        Ok(())
    }
}

pub(super) fn find_event(connection: &Connection, id: i64) -> Result<Option<Event>> {
    Ok(connection
        .query_row(
            &format!("SELECT {EVENT_COLUMNS} FROM events e WHERE e.id = ?1"),
            [id],
            event,
        )
        .optional()?)
}

pub(super) fn write_event(connection: &Connection, event: &Event) -> Result<i64> {
    let (starts_at, ends_at, start_date, end_date) = match &event.time {
        EventTime::Timed { starts_at, ends_at } if ends_at >= starts_at => {
            (Some(starts_at), Some(ends_at), None, None)
        }
        EventTime::AllDay {
            start_date,
            end_date,
        } if end_date >= start_date => (None, None, Some(start_date), Some(end_date)),
        _ => return Err(Error::Invalid("the event ends before it starts")),
    };
    let written: Vec<_> = reminders(event.reminders.iter().copied())
        .iter()
        .map(ToString::to_string)
        .collect();
    let written = written.join(",");
    Ok(connection.query_row(
        "INSERT INTO events (id, calendar_id, title, starts_at, ends_at, start_date, end_date,
                             location, description, guests, reminders, series)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT (id) DO UPDATE SET
             calendar_id = excluded.calendar_id, title = excluded.title,
             starts_at = excluded.starts_at, ends_at = excluded.ends_at,
             start_date = excluded.start_date, end_date = excluded.end_date,
             location = excluded.location, description = excluded.description,
             guests = excluded.guests, reminders = excluded.reminders
         RETURNING id",
        params![
            event.id,
            event.calendar_id,
            event.title,
            starts_at,
            ends_at,
            start_date,
            end_date,
            event.location,
            event.description,
            event.guests,
            written,
            event.series,
        ],
        |row| row.get(0),
    )?)
}

pub(super) fn event(row: &Row<'_>) -> rusqlite::Result<Event> {
    let time = match row.get(3)? {
        Some(starts_at) => EventTime::Timed {
            starts_at,
            ends_at: row.get(4)?,
        },
        None => EventTime::AllDay {
            start_date: row.get(5)?,
            end_date: row.get(6)?,
        },
    };
    let written: String = row.get(10)?;
    Ok(Event {
        id: row.get(0)?,
        calendar_id: row.get(1)?,
        title: row.get(2)?,
        time,
        location: row.get(7)?,
        description: row.get(8)?,
        guests: row.get(9)?,
        reminders: written.split(',').flat_map(str::parse).collect(),
        series: row.get(11)?,
        repeat: row.get::<_, Option<String>>(12)?.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATES: (&str, &str) = ("2026-03-02", "2026-03-03");

    fn event(calendar_id: i64, time: EventTime) -> Event {
        Event {
            id: None,
            calendar_id,
            title: "Lunch".into(),
            time,
            location: String::new(),
            description: String::new(),
            guests: String::new(),
            reminders: vec![10],
            series: None,
            repeat: String::new(),
        }
    }

    fn all_day(start: &str, end: &str) -> EventTime {
        EventTime::AllDay {
            start_date: start.into(),
            end_date: end.into(),
        }
    }

    fn with_calendars() -> (Database, i64, i64) {
        let database = Database::open_in_memory().unwrap();
        let account = database
            .ensure_account("demo", "Me", "me@example.com", "#000000")
            .unwrap();
        database
            .set_services(account, Some(true), Some(true), None, None)
            .unwrap();
        let own = database
            .add_calendar(account, "Own", "#0b57d0", false)
            .unwrap();
        let holidays = database
            .add_calendar(account, "Holidays", "#1e8e3e", true)
            .unwrap();
        (database, own, holidays)
    }

    #[test]
    fn finds_only_events_that_touch_the_period() {
        let (database, calendar, _) = with_calendars();
        for (starts_at, ends_at) in [(50, 100), (90, 110), (150, 150), (200, 210)] {
            database
                .save_event(&event(calendar, EventTime::Timed { starts_at, ends_at }), 0)
                .unwrap();
        }
        for (start, end) in [("2026-03-01", "2026-03-02"), ("2026-03-03", "2026-03-03")] {
            database
                .save_event(&event(calendar, all_day(start, end)), 0)
                .unwrap();
        }
        assert_eq!(database.events((100, 200), DATES).unwrap().len(), 3);
        let color = |database: &Database| {
            let found = database.calendars().unwrap();
            let found = found
                .into_iter()
                .find(|found| found.id == calendar)
                .unwrap();
            (found.color, found.own_color)
        };
        let original = color(&database);
        assert!(!original.1);
        database
            .set_calendar_color(calendar, Some("#12ab34"))
            .unwrap();
        assert_eq!(color(&database), ("#12ab34".into(), true));
        assert!(database.set_calendar_color(calendar, Some("red")).is_err());
        database.set_calendar_color(calendar, None).unwrap();
        assert_eq!(color(&database), original);

        database.set_calendar_visible(calendar, false).unwrap();
        assert!(database.events((100, 200), DATES).unwrap().is_empty());
    }

    #[test]
    fn an_event_can_change_from_timed_to_all_day() {
        let (database, calendar, _) = with_calendars();
        let mut lunch = event(
            calendar,
            EventTime::Timed {
                starts_at: 100,
                ends_at: 200,
            },
        );
        lunch.id = Some(database.save_event(&lunch, 0).unwrap());
        lunch.time = all_day("2026-03-02", "2026-03-02");
        lunch.reminders = vec![1440, 0, 10, 10];
        database.save_event(&lunch, 0).unwrap();
        lunch.reminders = vec![0, 10, 1440];
        assert_eq!(database.events((0, 0), DATES).unwrap(), [lunch]);
    }

    #[test]
    fn a_deleted_event_can_be_brought_back() {
        let (database, calendar, _) = with_calendars();
        let mut lunch = event(calendar, all_day("2026-03-02", "2026-03-02"));
        lunch.id = Some(database.save_event(&lunch, 0).unwrap());
        database.delete_event(lunch.id.unwrap(), 0).unwrap();
        assert!(database.events((0, 0), DATES).unwrap().is_empty());
        database.save_event(&lunch, 0).unwrap();
        assert_eq!(database.events((0, 0), DATES).unwrap().len(), 1);
    }

    #[test]
    fn a_calendar_that_is_switched_off_is_hidden_but_kept() {
        let (database, calendar, _) = with_calendars();
        let day = event(calendar, all_day("2026-03-02", "2026-03-02"));
        database.save_event(&day, 0).unwrap();
        let account = database.accounts().unwrap()[0].id;
        for on in [false, true] {
            let mail = Some(true);
            database
                .set_services(account, mail, Some(on), None, None)
                .unwrap();
            assert_eq!(database.calendars().unwrap().is_empty(), !on);
            assert_eq!(database.events((0, 0), DATES).unwrap().is_empty(), !on);
        }
    }

    #[test]
    fn read_only_calendars_and_reversed_times_are_refused() {
        let (database, own, holidays) = with_calendars();
        let day = all_day("2026-03-02", "2026-03-02");
        assert!(matches!(
            database.save_event(&event(holidays, day.clone()), 0),
            Err(Error::ReadOnly)
        ));
        let reversed = EventTime::Timed {
            starts_at: 5,
            ends_at: 4,
        };
        assert!(matches!(
            database.save_event(&event(own, reversed), 0),
            Err(Error::Invalid(_))
        ));

        let id = database.save_event(&event(own, day), 0).unwrap();
        database
            .lock()
            .execute(
                "UPDATE events SET calendar_id = ?1 WHERE id = ?2",
                [holidays, id],
            )
            .unwrap();
        assert!(matches!(database.delete_event(id, 0), Err(Error::ReadOnly)));
    }
}
