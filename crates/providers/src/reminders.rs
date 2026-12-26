//! Which events and tasks the user should be reminded of, now and next.

use std::collections::HashMap;

use almanacc_core::{
    Result,
    model::{Event, EventTime, Task, Timestamp},
};
use chrono::{DateTime, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde::Serialize;

use crate::profile::Profile;

/// In minutes, if the setting cannot be read.
const MORNING: i64 = 9 * 60;

/// 0 minutes before a whole day means the morning of the day. A few more would mean late in the
/// evening. They were made for events with a time, so they count as 0. The UI has the same rule.
const SHORT: i64 = 60;

/// Google allows reminders four weeks ahead.
const AHEAD: u64 = 30;

/// A reminder can come that much after the start, because the phone was busy or off.
const GRACE: i64 = 15 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    /// The same for the same thing, also when it comes from the server again.
    pub tag: String,
    /// The same for one reminder of it.
    pub key: String,
    pub is_task: bool,
    pub id: i64,
    pub title: String,
    pub location: String,
    pub color: String,
    /// The ISO date on which it begins.
    pub day: String,
    /// `None` for a whole day.
    pub starts_at: Option<Timestamp>,
    pub ends_at: Option<Timestamp>,
    #[serde(skip)]
    at: Timestamp,
    #[serde(skip)]
    until: Timestamp,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reminders {
    /// Everything that has rung or should ring now and still matters.
    pub due: Vec<Reminder>,
    /// When to look again.
    pub next: Option<Timestamp>,
    /// Quiet hours: show it without a sound.
    pub quiet: bool,
}

/// Looks at everything that the app shows. Hidden calendars and lists stay silent.
pub fn at<Z: TimeZone>(profile: &Profile, now: &DateTime<Z>) -> Result<Reminders> {
    let settings = profile.app_settings()?;
    if !settings.reminders {
        return Ok(Reminders::default());
    }
    let database = &profile.active()?.database;
    let (zone, seconds) = (now.timezone(), now.timestamp());
    let today = now.date_naive();
    let last = today + Days::new(AHEAD);
    let calendars = database.calendars()?;
    let lists = database.task_lists()?;
    let events = database.events(
        (
            seconds - 86_400,
            seconds + Duration::days(AHEAD.cast_signed()).num_seconds(),
        ),
        (&today.to_string(), &last.to_string()),
    )?;
    let morning = minutes_of(&settings.remind_at).unwrap_or(MORNING);
    let events = events.iter().flat_map(|event| {
        let calendar = calendars.iter().find(|one| one.id == event.calendar_id);
        let color = calendar.map_or("", |calendar| &calendar.color);
        let minutes = event.reminders.iter();
        minutes.filter_map(|minutes| of_event(event, *minutes, morning, color, &zone))
    });
    let tasks = database.tasks()?.into_iter().filter_map(|task| {
        let list = lists.iter().find(|one| one.id == task.list_id)?;
        of_task(task, settings.task_minutes, morning, &list.color, &zone)
    });
    let mut result = Reminders {
        quiet: settings.is_quiet(now.time()),
        ..Reminders::default()
    };
    let mut due: HashMap<String, Reminder> = HashMap::new();
    for reminder in events.chain(tasks) {
        if reminder.at > seconds {
            result.next = Some(
                result
                    .next
                    .map_or(reminder.at, |next| next.min(reminder.at)),
            );
        } else if seconds < reminder.until {
            // The last one says all that the earlier ones did.
            match due.get(&reminder.tag) {
                Some(other) if other.at >= reminder.at => {}
                _ => drop(due.insert(reminder.tag.clone(), reminder)),
            }
        }
    }
    result.due.extend(due.into_values());
    result
        .due
        .sort_by(|a, b| (a.at, &a.tag).cmp(&(b.at, &b.tag)));
    Ok(result)
}

fn of_event<Z: TimeZone>(
    event: &Event,
    minutes: i64,
    morning: i64,
    color: &str,
    zone: &Z,
) -> Option<Reminder> {
    let (day, starts_at, ends_at, at, until) = match &event.time {
        &EventTime::Timed { starts_at, ends_at } => {
            let day = zone.timestamp_opt(starts_at, 0).single()?.date_naive();
            let at = starts_at - minutes * 60;
            let until = starts_at.max(at) + GRACE;
            (day, Some(starts_at), Some(ends_at), at, until)
        }
        EventTime::AllDay { start_date, .. } => {
            let day: NaiveDate = start_date.parse().ok()?;
            let minutes = if minutes <= SHORT { morning } else { -minutes };
            let at = on(zone, day, minutes)?;
            (day, None, None, at, on(zone, day, 24 * 60)?)
        }
    };
    let tag = format!("event|{}|{day}|{}", event.title, starts_at.unwrap_or(0));
    Some(Reminder {
        key: format!("{tag}|{at}"),
        tag,
        is_task: false,
        id: event.id?,
        title: event.title.clone(),
        location: event.location.clone(),
        color: color.into(),
        day: day.to_string(),
        starts_at,
        ends_at,
        at,
        until,
    })
}

fn of_task<Z: TimeZone>(
    task: Task,
    before: i64,
    morning: i64,
    color: &str,
    zone: &Z,
) -> Option<Reminder> {
    if task.completed {
        return None;
    }
    let day: NaiveDate = task.due_date?.parse().ok()?;
    let time = task.due_time.as_deref().and_then(minutes_of);
    let starts_at = match time {
        Some(time) => Some(on(zone, day, time)?),
        None => None,
    };
    let at = match starts_at {
        Some(starts_at) => starts_at - before * 60,
        None => on(zone, day, morning)?,
    };
    let tag = format!(
        "task|{}|{}|{day}|{}",
        task.list_id,
        task.title,
        starts_at.unwrap_or(0)
    );
    Some(Reminder {
        key: format!("{tag}|{at}"),
        tag,
        is_task: true,
        id: task.id?,
        title: task.title,
        location: String::new(),
        color: color.into(),
        day: day.to_string(),
        starts_at,
        ends_at: None,
        at,
        until: on(zone, day, 24 * 60)?,
    })
}

/// Minutes after midnight for `HH:MM`.
fn minutes_of(time: &str) -> Option<i64> {
    let time = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    Some((time - NaiveTime::MIN).num_minutes())
}

/// That many minutes after midnight on the clock of the user.
fn on<Z: TimeZone>(zone: &Z, day: NaiveDate, minutes: i64) -> Option<Timestamp> {
    let local: NaiveDateTime = day.and_time(NaiveTime::MIN) + Duration::minutes(minutes);
    let exact = |local: NaiveDateTime| zone.from_local_datetime(&local).earliest();
    // A clock change can leave the time out.
    let time = exact(local).or_else(|| exact(local + Duration::hours(1)))?;
    Some(time.timestamp())
}

#[cfg(test)]
mod tests {
    use almanacc_core::storage::Database;
    use chrono_tz::{Europe::Berlin, Tz};

    use super::*;

    fn time(text: &str) -> DateTime<Tz> {
        let local = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        Berlin.from_local_datetime(&local).unwrap()
    }

    fn event(calendar_id: i64, title: &str, time: EventTime, minutes: &[i64]) -> Event {
        Event {
            id: None,
            calendar_id,
            title: title.into(),
            time,
            location: "Room 1".into(),
            description: String::new(),
            guests: String::new(),
            reminders: minutes.to_vec(),
            series: None,
            repeat: String::new(),
        }
    }

    fn timed(start: &str) -> EventTime {
        let starts_at = time(start).timestamp();
        EventTime::Timed {
            starts_at,
            ends_at: starts_at + 3600,
        }
    }

    /// An empty profile with a calendar and a task list.
    fn prepare(test: impl FnOnce(&Profile, &Database, i64, i64)) {
        let directory = tempfile::tempdir().unwrap();
        let profile = Profile::open(directory.path()).unwrap();
        profile.set_demo_mode(true).unwrap();
        let store = profile.active().unwrap();
        let database = &store.database;
        for calendar in database.calendars().unwrap() {
            database.set_calendar_visible(calendar.id, false).unwrap();
        }
        for list in database.task_lists().unwrap() {
            database.set_task_list_visible(list.id, false).unwrap();
        }
        let account = database.accounts().unwrap()[0].id;
        let calendar = database
            .add_calendar(account, "Test", "#0b57d0", false)
            .unwrap();
        let list = database.task_lists().unwrap()[0].id;
        database.set_task_list_visible(list, true).unwrap();
        for task in database.tasks().unwrap() {
            database.delete_task(task.id.unwrap(), 0).unwrap();
        }
        test(&profile, database, calendar, list);
    }

    fn titles(profile: &Profile, now: &str) -> Vec<String> {
        let found = at(profile, &time(now)).unwrap();
        found.due.into_iter().map(|one| one.title).collect()
    }

    fn next(profile: &Profile, now: &str) -> Option<Timestamp> {
        at(profile, &time(now)).unwrap().next
    }

    #[test]
    fn an_event_rings_before_it_begins() {
        prepare(|profile, database, calendar, _| {
            let lesson = event(calendar, "Lesson", timed("2030-05-01 18:00"), &[15]);
            database.import_event(&lesson).unwrap();
            // The same in another calendar rings once.
            database.import_event(&lesson).unwrap();
            let silent = event(calendar, "Silent", timed("2030-05-01 18:00"), &[]);
            database.import_event(&silent).unwrap();
            let ring = time("2030-05-01 17:45").timestamp();
            assert_eq!(next(profile, "2030-05-01 12:00"), Some(ring));
            assert!(titles(profile, "2030-05-01 17:44").is_empty());
            assert_eq!(titles(profile, "2030-05-01 17:45"), ["Lesson"]);
            assert_eq!(titles(profile, "2030-05-01 18:10"), ["Lesson"]);
            assert!(titles(profile, "2030-05-01 18:15").is_empty());
            assert_eq!(next(profile, "2030-05-01 17:45"), None);

            database.set_calendar_visible(calendar, false).unwrap();
            assert!(titles(profile, "2030-05-01 17:45").is_empty());
        });
    }

    #[test]
    fn an_event_can_ring_several_times() {
        prepare(|profile, database, calendar, _| {
            let trip = event(calendar, "Trip", timed("2030-05-01 18:00"), &[0, 10, 60]);
            database.import_event(&trip).unwrap();
            let last = |now: &str| {
                let mut found = at(profile, &time(now)).unwrap();
                assert_eq!(found.due.len(), 1);
                (found.due.remove(0), found.next)
            };
            let (hour, next) = last("2030-05-01 17:00");
            assert_eq!(next, Some(time("2030-05-01 17:50").timestamp()));
            let (minutes, next) = last("2030-05-01 17:55");
            assert_eq!(next, Some(time("2030-05-01 18:00").timestamp()));
            // It takes the place of the first one, but is a new one.
            assert_eq!(hour.tag, minutes.tag);
            assert_ne!(hour.key, minutes.key);
        });
    }

    #[test]
    fn a_whole_day_rings_in_the_morning_or_when_the_user_said() {
        prepare(|profile, database, calendar, _| {
            let day = || EventTime::AllDay {
                start_date: "2030-05-02".into(),
                end_date: "2030-05-03".into(),
            };
            database
                .import_event(&event(calendar, "Usual", day(), &[10]))
                .unwrap();
            database
                .import_event(&event(calendar, "Early", day(), &[15 * 60]))
                .unwrap();
            let early = time("2030-05-01 09:00").timestamp();
            assert_eq!(next(profile, "2030-05-01 08:00"), Some(early));
            assert_eq!(titles(profile, "2030-05-01 09:00"), ["Early"]);
            assert_eq!(titles(profile, "2030-05-02 09:00"), ["Early", "Usual"]);
            assert!(titles(profile, "2030-05-03 09:00").is_empty());
        });
    }

    #[test]
    fn a_task_rings_at_its_time_until_it_is_done() {
        prepare(|profile, database, _, list| {
            let task = |title: &str, time: Option<&str>| Task {
                id: None,
                list_id: list,
                title: title.into(),
                notes: String::new(),
                due_date: Some("2030-05-01".into()),
                due_time: time.map(Into::into),
                completed: false,
            };
            database.save_task(&task("Day", None), 0).unwrap();
            let id = database.save_task(&task("Hour", Some("14:30")), 0).unwrap();
            assert!(titles(profile, "2030-05-01 08:59").is_empty());
            assert_eq!(titles(profile, "2030-05-01 09:00"), ["Day"]);
            assert_eq!(titles(profile, "2030-05-01 23:00"), ["Day", "Hour"]);
            assert!(titles(profile, "2030-05-02 00:00").is_empty());
            let mut settings = profile.app_settings().unwrap();
            settings.remind_at = "10:00".into();
            settings.task_minutes = 30;
            profile.set_app_settings(&settings).unwrap();
            assert!(titles(profile, "2030-05-01 09:59").is_empty());
            assert_eq!(titles(profile, "2030-05-01 14:00"), ["Day", "Hour"]);
            let done = Task {
                id: Some(id),
                completed: true,
                ..task("Hour", Some("14:30"))
            };
            database.save_task(&done, 0).unwrap();
            assert_eq!(titles(profile, "2030-05-01 23:00"), ["Day"]);
        });
    }

    #[test]
    fn settings_make_reminders_silent_or_stop_them() {
        prepare(|profile, database, calendar, _| {
            let late = event(calendar, "Late", timed("2030-05-01 23:30"), &[10]);
            database.import_event(&late).unwrap();
            let mut settings = profile.app_settings().unwrap();
            // Only for mail.
            settings.notifications = false;
            settings.quiet_hours = true;
            profile.set_app_settings(&settings).unwrap();
            let found = at(profile, &time("2030-05-01 23:20")).unwrap();
            assert!(found.quiet && found.due.len() == 1);
            assert!(!at(profile, &time("2030-05-01 12:00")).unwrap().quiet);
            settings.reminders = false;
            profile.set_app_settings(&settings).unwrap();
            let found = at(profile, &time("2030-05-01 23:20")).unwrap();
            assert_eq!(found, Reminders::default());
        });
    }

    #[test]
    fn a_time_that_a_clock_change_leaves_out_rings_later() {
        let day = NaiveDate::from_ymd_opt(2030, 3, 31).unwrap();
        let expected = time("2030-03-31 03:30").timestamp();
        assert_eq!(on(&Berlin, day, 150), Some(expected));
    }
}
