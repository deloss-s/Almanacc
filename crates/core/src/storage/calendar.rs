use rusqlite::{Connection, OptionalExtension, Row, params};

use super::Database;
use crate::{
    Error, Result,
    model::{Calendar, Event, EventTime, Timestamp},
};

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

    pub fn calendars(&self) -> Result<Vec<Calendar>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, account_id, name, color, visible, read_only FROM calendars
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
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
    pub fn events(
        &self,
        (from, to): (Timestamp, Timestamp),
        (from_date, to_date): (&str, &str),
    ) -> Result<Vec<Event>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT e.id, e.calendar_id, e.title, e.starts_at, e.ends_at, e.start_date, e.end_date,
                    e.location, e.description, e.guests, e.reminder_minutes
             FROM events e JOIN calendars c ON c.id = e.calendar_id
             WHERE c.visible
               AND ((e.starts_at < ?2 AND (e.ends_at > ?1 OR e.starts_at >= ?1))
                 OR (e.start_date < ?4 AND e.end_date >= ?3))
             ORDER BY e.start_date IS NULL, e.start_date, e.starts_at, e.ends_at DESC, e.id",
        )?;
        let rows = statement.query_map(params![from, to, from_date, to_date], event)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates or updates an event for the user and returns its id.
    pub fn save_event(&self, event: &Event) -> Result<i64> {
        let connection = self.lock();
        let editable = |calendar_id: i64| -> Result<()> {
            let read_only = connection
                .query_row(
                    "SELECT read_only FROM calendars WHERE id = ?1",
                    [calendar_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound)?;
            if read_only {
                Err(Error::ReadOnly)
            } else {
                Ok(())
            }
        };
        editable(event.calendar_id)?;
        if let Some(id) = event.id {
            let current = connection
                .query_row(
                    "SELECT calendar_id FROM events WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound)?;
            editable(current)?;
        }
        write_event(&connection, event)
    }

    /// Stores an event that comes from a provider, also in a read-only calendar.
    pub fn import_event(&self, event: &Event) -> Result<i64> {
        write_event(&self.lock(), event)
    }

    pub fn delete_event(&self, id: i64) -> Result<()> {
        let deleted = self.lock().execute(
            "DELETE FROM events WHERE id = ?1
             AND calendar_id IN (SELECT id FROM calendars WHERE NOT read_only)",
            [id],
        )?;
        if deleted == 0 {
            Err(Error::ReadOnly)
        } else {
            Ok(())
        }
    }
}

fn write_event(connection: &Connection, event: &Event) -> Result<i64> {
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
    Ok(connection.query_row(
        "INSERT INTO events (id, calendar_id, title, starts_at, ends_at, start_date, end_date,
                             location, description, guests, reminder_minutes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO UPDATE SET
             calendar_id = excluded.calendar_id, title = excluded.title,
             starts_at = excluded.starts_at, ends_at = excluded.ends_at,
             start_date = excluded.start_date, end_date = excluded.end_date,
             location = excluded.location, description = excluded.description,
             guests = excluded.guests, reminder_minutes = excluded.reminder_minutes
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
            event.reminder_minutes,
        ],
        |row| row.get(0),
    )?)
}

fn event(row: &Row<'_>) -> rusqlite::Result<Event> {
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
    Ok(Event {
        id: row.get(0)?,
        calendar_id: row.get(1)?,
        title: row.get(2)?,
        time,
        location: row.get(7)?,
        description: row.get(8)?,
        guests: row.get(9)?,
        reminder_minutes: row.get(10)?,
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
            reminder_minutes: Some(10),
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
                .save_event(&event(calendar, EventTime::Timed { starts_at, ends_at }))
                .unwrap();
        }
        for (start, end) in [("2026-03-01", "2026-03-02"), ("2026-03-03", "2026-03-03")] {
            database
                .save_event(&event(calendar, all_day(start, end)))
                .unwrap();
        }
        assert_eq!(database.events((100, 200), DATES).unwrap().len(), 3);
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
        lunch.id = Some(database.save_event(&lunch).unwrap());
        lunch.time = all_day("2026-03-02", "2026-03-02");
        database.save_event(&lunch).unwrap();
        assert_eq!(database.events((0, 0), DATES).unwrap(), [lunch]);
    }

    #[test]
    fn read_only_calendars_and_reversed_times_are_refused() {
        let (database, own, holidays) = with_calendars();
        let day = all_day("2026-03-02", "2026-03-02");
        assert!(matches!(
            database.save_event(&event(holidays, day.clone())),
            Err(Error::ReadOnly)
        ));
        let reversed = EventTime::Timed {
            starts_at: 5,
            ends_at: 4,
        };
        assert!(matches!(
            database.save_event(&event(own, reversed)),
            Err(Error::Invalid(_))
        ));

        let id = database.save_event(&event(own, day)).unwrap();
        database
            .lock()
            .execute(
                "UPDATE events SET calendar_id = ?1 WHERE id = ?2",
                [holidays, id],
            )
            .unwrap();
        assert!(matches!(database.delete_event(id), Err(Error::ReadOnly)));
    }
}
