//! Repeating events: what a change of a whole series or of its rest means.
//!
//! The rules are applied to iCalendar components. CalDAV stores them as they are, and Google takes the
//! same rules and times. The dates that the app shows until the server has answered come from here too.

use almanacc_core::{
    Error, Result,
    model::{Event, EventTime, Timestamp},
    storage::{Database, NewSeriesChange, Planned, SeriesDates},
};
use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use chrono_tz::Tz;

use crate::caldav::{
    events::{KIND, edit, read},
    export, ics,
    ics::{Component, When},
    new_file,
};

/// Which part of a new series is shown until the server has answered. It keeps the same part.
const DAYS_BACK: i64 = 365;
const DAYS_AHEAD: i64 = 730;
/// Undo is possible for a few seconds. The server learns of a deletion only after that.
const DELETE_DELAY: i64 = 8;

/// Saves a repeating event. `following` leaves the dates before it alone. With `new_rule` the dates
/// follow the rule of `event`, otherwise they only move with it. Returns an id for `undo_series`.
pub fn save(
    database: &Database,
    event: &Event,
    following: bool,
    new_rule: bool,
    now: Timestamp,
) -> Result<i64> {
    let zone = device_zone();
    let mut event = event.clone();
    let shown = |event: &Event| {
        let from = now - DAYS_BACK * 86_400;
        dates_of(event, zone, from, now + DAYS_AHEAD * 86_400)
    };
    let Some(id) = event.id else {
        event.time = first_time(&event, zone)?;
        return database.change_series(&NewSeriesChange {
            before: None,
            event: Some(&event),
            following: false,
            new_rule: true,
            dates: shown(&event)?,
            next_at: now,
        });
    };
    let known = database.series_dates(id)?;
    let before = &known.event;
    let new_rule = new_rule || before.series.is_none();
    let changing = changing(&known, following);
    let dates = if event.repeat.is_empty() && new_rule {
        vec![(event.clone(), String::new())]
    } else if new_rule {
        let mut first = event.clone();
        if !following && let Some(planned) = changing.first().and_then(|(_, key)| from_key(key)) {
            let first_date = Event {
                time: time_at(planned, &before.time),
                ..before.clone()
            };
            first.time = moved(&first_date.time, &before.time, &event.time, zone);
        }
        first.time = first_time(&first, zone)?;
        if following {
            event.time = first.time.clone();
        }
        shown(&first)?
    } else {
        changing
            .iter()
            .map(|(date, key)| {
                let planned = from_key(key);
                let mut new = merged(date, before, before, &event);
                new.time = match planned {
                    Some(planned) if start_of(&date.time) != Some(planned) => date.time.clone(),
                    _ => moved(&date.time, &before.time, &event.time, zone),
                };
                // The opened date is what the user has seen in the form.
                if date.id == before.id {
                    new = event.clone();
                }
                let key = planned
                    .map(|planned| moved_start(planned, &before.time, &event.time, zone).key())
                    .unwrap_or_default();
                (new, key)
            })
            .collect()
    };
    database.change_series(&NewSeriesChange {
        before: Some(&known),
        event: Some(&event),
        following,
        new_rule,
        dates,
        next_at: now,
    })
}

/// Deletes a series, or the rest of it. Returns an id for `undo_series`.
pub fn delete(database: &Database, id: i64, following: bool, now: Timestamp) -> Result<i64> {
    database.change_series(&NewSeriesChange {
        before: Some(&database.series_dates(id)?),
        event: None,
        following,
        new_rule: false,
        dates: Vec::new(),
        next_at: now + DELETE_DELAY,
    })
}

fn changing(known: &SeriesDates, following: bool) -> Vec<&Planned> {
    known
        .dates
        .iter()
        .filter(|(_, key)| !following || *key >= known.planned)
        .collect()
}

fn from_key(key: &str) -> Option<When> {
    When::from_key(key)
}

/// The time zone in which new series keep their time of day.
pub(crate) fn device_zone() -> Tz {
    iana_time_zone::get_timezone()
        .ok()
        .and_then(|name| name.parse().ok())
        .unwrap_or(Tz::UTC)
}

fn day(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

fn start_of(time: &EventTime) -> Option<When> {
    match time {
        EventTime::Timed { starts_at, .. } => Some(When::At(*starts_at)),
        EventTime::AllDay { start_date, .. } => day(start_date).map(When::Day),
    }
}

/// How long an event takes, in seconds or in days after the first.
fn length(time: &EventTime) -> i64 {
    match time {
        EventTime::Timed { starts_at, ends_at } => ends_at - starts_at,
        EventTime::AllDay {
            start_date,
            end_date,
        } => match (day(start_date), day(end_date)) {
            (Some(first), Some(last)) => (last - first).num_days(),
            _ => 0,
        },
    }
}

fn is_day(time: &EventTime) -> bool {
    matches!(time, EventTime::AllDay { .. })
}

/// A time that begins at `start` and lasts as long as `like`, if that is of the same kind.
fn time_at(start: When, like: &EventTime) -> EventTime {
    let length = if is_day(like) == matches!(start, When::Day(_)) {
        length(like)
    } else {
        0
    };
    match start {
        When::Day(first) => EventTime::AllDay {
            start_date: first.to_string(),
            end_date: (first + TimeDelta::days(length)).to_string(),
        },
        When::At(starts_at) => EventTime::Timed {
            starts_at,
            ends_at: starts_at + length,
        },
    }
}

fn on_clock(when: When, zone: Tz) -> NaiveDateTime {
    match when {
        When::Day(day) => day.and_time(NaiveTime::MIN),
        When::At(at) => ics::local_time(at, zone),
    }
}

/// Where a date of a series goes when one that was at `before` goes to `after`. On the clock of
/// `zone` all move by the same.
pub(crate) fn moved_start(when: When, before: &EventTime, after: &EventTime, zone: Tz) -> When {
    let (Some(from), Some(to)) = (start_of(before), start_of(after)) else {
        return when;
    };
    let same_kind = |a: When, b: When| matches!(a, When::Day(_)) == matches!(b, When::Day(_));
    let (old, from_local, to_local) = (
        on_clock(when, zone),
        on_clock(from, zone),
        on_clock(to, zone),
    );
    let local = if same_kind(when, from) && same_kind(from, to) {
        old + (to_local - from_local)
    } else {
        (old.date() + (to_local.date() - from_local.date())).and_time(to_local.time())
    };
    match to {
        When::Day(_) => When::Day(local.date()),
        When::At(_) => When::At(ics::utc_time(local, zone)),
    }
}

fn moved(time: &EventTime, before: &EventTime, after: &EventTime, zone: Tz) -> EventTime {
    let Some(start) = start_of(time) else {
        return time.clone();
    };
    let start = moved_start(start, before, after, zone);
    let same = is_day(before) == is_day(after) && length(before) == length(after);
    let keeps_length = same && is_day(time) == is_day(after);
    time_at(start, if keeps_length { time } else { after })
}

/// `mine` with the fields that differ between `before` and `after`, except those in which `mine` is
/// not like the others of its series. The time stays.
fn merged(mine: &Event, usual: &Event, before: &Event, after: &Event) -> Event {
    fn pick<T: Clone + PartialEq>(mine: &T, usual: &T, before: &T, after: &T) -> T {
        if before != after && mine == usual {
            after.clone()
        } else {
            mine.clone()
        }
    }
    macro_rules! picked {
        ($($field:ident),*) => {
            Event {
                $($field: pick(&mine.$field, &usual.$field, &before.$field, &after.$field),)*
                id: mine.id,
                calendar_id: after.calendar_id,
                time: mine.time.clone(),
                series: mine.series.clone(),
                repeat: after.repeat.clone(),
            }
        };
    }
    picked!(title, location, description, guests, reminders)
}

/// A rule whose end is written as RFC 5545 wants it: like the beginning of the event, but in UTC. The
/// UI writes only a day.
fn rule_value(repeat: &str, is_day: bool, zone: Tz) -> String {
    let parts = repeat.split(';').map(|part| {
        let Some(until) = part.strip_prefix("UNTIL=") else {
            return part.to_owned();
        };
        let last = match When::from_key(until) {
            Some(When::Day(day)) => day,
            Some(when @ When::At(_)) => {
                if !is_day {
                    return part.to_owned();
                }
                on_clock(when, zone).date()
            }
            None => return part.to_owned(),
        };
        let end = last.and_time(NaiveTime::MIN) + TimeDelta::seconds(86_399);
        let until = if is_day {
            When::Day(last)
        } else {
            When::At(ics::utc_time(end, zone))
        };
        format!("UNTIL={}", until.key())
    });
    parts.collect::<Vec<_>>().join(";")
}

/// A rule without its first `gone` dates.
fn without_first(repeat: &str, gone: usize) -> String {
    let parts = repeat.split(';').map(|part| {
        let count = part.strip_prefix("COUNT=");
        match count.and_then(|count| count.parse::<usize>().ok()) {
            Some(count) => format!("COUNT={}", count.saturating_sub(gone).max(1)),
            None => part.to_owned(),
        }
    });
    parts.collect::<Vec<_>>().join(";")
}

fn end_of(time: &EventTime) -> Option<When> {
    match time {
        EventTime::Timed { ends_at, .. } => Some(When::At(*ends_at)),
        EventTime::AllDay { end_date, .. } => Some(When::Day(day(end_date)? + Days::new(1))),
    }
}

/// Writes the time of an event with a named time zone, which a series needs to keep its time of day.
fn set_time(component: &mut Component, time: &EventTime, zone: Tz) -> Result<()> {
    let bad = Error::Invalid("the date is not valid");
    let (Some(start), Some(end)) = (start_of(time), end_of(time)) else {
        return Err(bad);
    };
    component.remove("DURATION");
    for (name, when) in [("DTSTART", start), ("DTEND", end)] {
        match when {
            When::Day(_) => component.set(name, ";VALUE=DATE", &when.key()),
            When::At(at) => {
                let local = ics::local_time(at, zone).format("%Y%m%dT%H%M%S");
                component.set(name, &format!(";TZID={}", zone.name()), &local.to_string());
            }
        }
    }
    Ok(())
}

/// When a series begins that is planned from `event.time` on. That day need not fit the rule.
fn first_time(event: &Event, zone: Tz) -> Result<EventTime> {
    let mut component = Component::new(KIND);
    set_time(&mut component, &event.time, zone)?;
    let rule = rule_value(&event.repeat, is_day(&event.time), zone);
    component.add("RRULE", "", &rule);
    let first = ics::first_by_rule(&Component::new("VCALENDAR"), &component);
    let first = first.ok_or(Error::Invalid("the event would never take place"))?;
    Ok(time_at(first, &event.time))
}

fn dates_of(event: &Event, zone: Tz, from: i64, to: i64) -> Result<Vec<Planned>> {
    let root = new_series("", event, zone)?;
    let dates = ics::occurrences(&root, from, to).into_iter();
    let dates = dates.filter_map(|date| {
        let time = time_at(date.start, &event.time);
        let event = Event {
            id: None,
            time,
            ..event.clone()
        };
        Some((event, date.planned?.key()))
    });
    Ok(dates.collect())
}

/// A file with a new series. `event` is its first date.
pub(crate) fn new_series(uid: &str, event: &Event, zone: Tz) -> Result<Component> {
    let mut root = new_file(uid, KIND);
    edit(&mut root, None, None, event)?;
    let component = &mut root.children[0];
    set_time(component, &event.time, zone)?;
    let rule = rule_value(&event.repeat, is_day(&event.time), zone);
    component.add("RRULE", "", &rule);
    export::describe_zones(&mut root);
    Ok(root)
}

fn master_of(root: &Component) -> Result<usize> {
    let is_master = |child: &Component| child.name == KIND && child.get("RECURRENCE-ID").is_none();
    let found = root.children.iter().position(is_master);
    found.ok_or_else(|| Error::Refused("the series has no beginning".into()))
}

/// How many dates the rules of a series have before `when`, also those that were taken out.
pub(crate) fn dates_before(root: &Component, when: When) -> Result<usize> {
    Ok(ics::count_before(
        root,
        &root.children[master_of(root)?],
        when,
    ))
}

/// Changes all of a series as the user has changed one of its dates.
pub(crate) fn change_all(
    root: &mut Component,
    before: &Event,
    after: &Event,
    new_rule: bool,
) -> Result<()> {
    let index = master_of(root)?;
    let old = root.children[index].clone();
    let had_dates = ics::is_series(&old);
    let zone = if had_dates {
        ics::zone_of(root, &old)
    } else {
        None
    };
    let zone = zone.unwrap_or_else(device_zone);
    let no_date = || Error::Refused("the series has no date".into());
    let first = ics::written(root, &old).ok_or_else(no_date)?;
    let usual = read(root, first, after.calendar_id).ok_or_else(no_date)?;
    let mut wanted = merged(&usual, &usual, before, after);
    wanted.time = moved(&usual.time, &before.time, &after.time, zone);
    let is_series = !(new_rule && after.repeat.is_empty());
    if !is_series {
        wanted.time = after.time.clone();
    } else if new_rule {
        wanted.time = first_time(&wanted, zone)?;
    }
    let shift = |when: When| moved_start(when, &before.time, &after.time, zone);

    // Dates that were changed on their own.
    let original = root.clone();
    let mut changed = Vec::new();
    for (place, child) in original.children.iter().enumerate() {
        if child.name != KIND || child.get("RECURRENCE-ID").is_none() {
            continue;
        }
        let Some(date) = ics::written(&original, child) else {
            continue;
        };
        let Some(planned) = date.planned else {
            continue;
        };
        if let Some(own) = read(&original, date, after.calendar_id) {
            let mut new = merged(&own, &usual, before, after);
            if start_of(&own.time) == Some(planned) {
                new.time = moved(&own.time, &before.time, &after.time, zone);
            }
            edit(root, Some(planned), Some(&own), &new)?;
        }
        changed.push((place, shift(planned)));
    }

    edit(root, None, Some(&usual), &wanted)?;
    let mut component = root.children[index].clone();
    let lacks_zone = component
        .get("DTSTART")
        .is_some_and(|start| start.param("TZID").is_none());
    if is_series && !is_day(&wanted.time) && lacks_zone && (!had_dates || is_day(&usual.time)) {
        set_time(&mut component, &wanted.time, zone)?;
    }
    let one_rule = old.all("RRULE").count() == 1;
    if new_rule || one_rule {
        component.remove("RRULE");
        if is_series && !after.repeat.is_empty() {
            let rule = rule_value(&after.repeat, is_day(&wanted.time), zone);
            component.add("RRULE", "", &rule);
        }
    }
    if new_rule {
        component.remove("EXRULE");
        component.remove("RDATE");
    }
    let left_out: Vec<_> = ics::times(&original, &old, "EXDATE")
        .into_iter()
        .map(shift)
        .collect();
    component.remove("EXDATE");
    let fits = |root: &Component, when: When| {
        is_series && (!new_rule || ics::has_date(root, &component, when))
    };
    let left_out: Vec<_> = left_out
        .into_iter()
        .filter(|when| fits(root, *when))
        .collect();
    changed.iter_mut().for_each(|(place, planned)| {
        if !fits(root, *planned) {
            *place = usize::MAX;
        }
    });
    let added = ics::times(&original, &component, "RDATE");
    ics::set_times(root, &mut component, "EXDATE", &left_out);
    if !added.is_empty() {
        let added: Vec<_> = added.into_iter().map(shift).collect();
        ics::set_times(root, &mut component, "RDATE", &added);
    }
    let keep: Vec<_> = changed.iter().map(|(place, _)| *place).collect();
    for (place, planned) in changed {
        if place != usize::MAX {
            let (params, value) = ics::written_like(root, component.get("DTSTART"), planned);
            root.children[place].set("RECURRENCE-ID", &params, &value);
        }
    }
    root.children[index] = component;
    let mut place = 0;
    root.children.retain(|child| {
        place += 1;
        child.name != KIND || child.get("RECURRENCE-ID").is_none() || keep.contains(&(place - 1))
    });
    export::describe_zones(root);
    Ok(())
}

/// Leaves only the dates before `when`.
pub(crate) fn end_before(root: &mut Component, when: When) -> Result<()> {
    let index = master_of(root)?;
    let mut component = root.children[index].clone();
    let last = match when {
        When::Day(day) => When::Day(day - Days::new(1)),
        When::At(at) => When::At(at - 1),
    };
    let rules: Vec<_> = component
        .all("RRULE")
        .map(|rule| {
            let parts = rule.value.split(';').filter(|part| {
                let name = part.split('=').next().unwrap_or("").to_uppercase();
                name != "UNTIL" && name != "COUNT"
            });
            format!(
                "{};UNTIL={}",
                parts.collect::<Vec<_>>().join(";"),
                last.key()
            )
        })
        .collect();
    component.remove("RRULE");
    for rule in rules {
        component.add("RRULE", "", &rule);
    }
    keep_times(root, &mut component, |time| time < when);
    root.children[index] = component;
    keep_changed(root, |planned| planned < when);
    Ok(())
}

/// Leaves only the dates from `when` on. `gone` are so many of its rule.
pub(crate) fn begin_at(root: &mut Component, when: When, gone: usize) -> Result<()> {
    let index = master_of(root)?;
    let mut component = root.children[index].clone();
    let first = ics::written(root, &component);
    let first = first.ok_or_else(|| Error::Refused("the series has no date".into()))?;
    let end = match (when, first.start, first.end) {
        (When::Day(day), When::Day(from), When::Day(to)) => When::Day(day + (to - from)),
        (_, from, to) => When::At(when.seconds() + to.seconds() - from.seconds()),
    };
    ics::set_time(root, &mut component, when, end);
    let rules: Vec<_> = component
        .all("RRULE")
        .map(|rule| without_first(rule.value, gone))
        .collect();
    component.remove("RRULE");
    for rule in rules {
        component.add("RRULE", "", &rule);
    }
    keep_times(root, &mut component, |time| time >= when);
    root.children[index] = component;
    keep_changed(root, |planned| planned >= when);
    Ok(())
}

/// The rest of a series from `when` on as a series of its own, changed as the user has changed the
/// date there. `gone` dates stay in the old one.
pub(crate) fn rest(
    root: &Component,
    uid: &str,
    when: When,
    gone: usize,
    (before, after): (&Event, &Event),
    new_rule: bool,
) -> Result<Component> {
    let mut root = root.clone();
    begin_at(&mut root, when, gone)?;
    let mut after = after.clone();
    if !new_rule {
        after.repeat = without_first(&after.repeat, gone);
    }
    change_all(&mut root, before, &after, new_rule)?;
    for child in &mut root.children {
        if child.name == KIND {
            child.set("UID", "", uid);
        }
    }
    Ok(root)
}

fn keep_times(root: &Component, component: &mut Component, keep: impl Fn(When) -> bool) {
    for name in ["EXDATE", "RDATE"] {
        let mut times = ics::times(root, component, name);
        times.retain(|time| keep(*time));
        ics::set_times(root, component, name, &times);
    }
}

fn keep_changed(root: &mut Component, keep: impl Fn(When) -> bool) {
    let original = root.clone();
    root.children.retain(|child| {
        let planned = ics::written(&original, child).and_then(|date| date.planned);
        planned.is_none_or(&keep)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const BERLIN: Tz = Tz::Europe__Berlin;

    /// Mondays and Thursdays at noon, over the change of the clocks. One was moved, one renamed and one
    /// left out.
    const COURSE: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Course\r\nX-MINE:1\r\n\
        DTSTART;TZID=Europe/Berlin:20260316T120000\r\nDTEND;TZID=Europe/Berlin:20260316T130000\r\n\
        RRULE:FREQ=WEEKLY;BYDAY=MO,TH;COUNT=8\r\nEXDATE;TZID=Europe/Berlin:20260402T120000\r\n\
        END:VEVENT\r\n\
        BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Course\r\nRECURRENCE-ID;TZID=Europe/Berlin:20260323T120000\r\n\
        DTSTART;TZID=Europe/Berlin:20260324T180000\r\nDTEND;TZID=Europe/Berlin:20260324T190000\r\n\
        END:VEVENT\r\n\
        BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Exam\r\nRECURRENCE-ID;TZID=Europe/Berlin:20260406T120000\r\n\
        DTSTART;TZID=Europe/Berlin:20260406T120000\r\nDTEND;TZID=Europe/Berlin:20260406T130000\r\n\
        END:VEVENT\r\nEND:VCALENDAR\r\n";

    fn at(text: &str) -> When {
        let local = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        When::At(ics::utc_time(local, BERLIN))
    }

    /// Title and local time of every date.
    fn dates(root: &Component) -> Vec<String> {
        let found = ics::occurrences(root, 0, 4_000_000_000);
        let mut found: Vec<_> = found
            .into_iter()
            .map(|date| {
                let format = match date.start {
                    When::Day(_) => "%m-%d",
                    When::At(_) => "%m-%d %H:%M",
                };
                let start = on_clock(date.start, BERLIN).format(format);
                format!("{start} {}", date.component.text("SUMMARY"))
            })
            .collect();
        found.sort();
        found
    }

    fn opened(root: &Component, when: &str) -> Event {
        let mut event = read(root, ics::occurrence(root, Some(at(when))).unwrap(), 1).unwrap();
        event.repeat = "FREQ=WEEKLY;BYDAY=MO,TH;COUNT=8".into();
        event
    }

    #[test]
    fn all_dates_change_but_keep_what_was_changed_on_its_own() {
        let mut root = Component::parse(COURSE).unwrap();
        assert_eq!(
            dates(&root),
            [
                "03-16 12:00 Course",
                "03-19 12:00 Course",
                "03-24 18:00 Course",
                "03-26 12:00 Course",
                "03-30 12:00 Course",
                "04-06 12:00 Exam",
                "04-09 12:00 Course",
            ]
        );
        let before = opened(&root, "2026-03-30 12:00");
        let mut after = before.clone();
        after.title = "Class".into();
        after.repeat = "FREQ=WEEKLY;BYDAY=TU,FR;COUNT=8".into();
        after.time = time_at(at("2026-03-31 09:30"), &before.time);
        change_all(&mut root, &before, &after, false).unwrap();
        assert_eq!(
            dates(&root),
            [
                "03-17 09:30 Class",
                "03-20 09:30 Class",
                "03-24 18:00 Class",
                "03-27 09:30 Class",
                "03-31 09:30 Class",
                "04-07 09:30 Exam",
                "04-10 09:30 Class",
            ]
        );
        assert!(root.write().contains("X-MINE:1\r\n"));
    }

    #[test]
    fn a_new_rule_takes_only_the_exceptions_that_fit() {
        let mut root = Component::parse(COURSE).unwrap();
        let before = opened(&root, "2026-03-30 12:00");
        let mut after = before.clone();
        after.repeat = "FREQ=WEEKLY;BYDAY=TH;UNTIL=20260409".into();
        change_all(&mut root, &before, &after, true).unwrap();
        assert_eq!(
            dates(&root),
            [
                "03-19 12:00 Course",
                "03-26 12:00 Course",
                "04-09 12:00 Course"
            ]
        );
        assert!(root.write().contains("UNTIL=20260409T215959Z\r\n"));

        after.repeat = String::new();
        change_all(&mut root, &before, &after, true).unwrap();
        assert_eq!(dates(&root), ["03-30 12:00 Course"]);
        assert!(!ics::is_series(&root.children[master_of(&root).unwrap()]));
    }

    #[test]
    fn a_series_is_cut_in_two() {
        let mut root = Component::parse(COURSE).unwrap();
        let before = opened(&root, "2026-03-30 12:00");
        let mut after = before.clone();
        after.location = "Room 2".into();
        after.time = time_at(at("2026-03-30 14:00"), &before.time);
        let when = at("2026-03-30 12:00");
        let gone = dates_before(&root, when).unwrap();
        assert_eq!(gone, 4);
        let rest = rest(&root, "b", when, gone, (&before, &after), false).unwrap();
        end_before(&mut root, when).unwrap();
        assert_eq!(
            dates(&root),
            [
                "03-16 12:00 Course",
                "03-19 12:00 Course",
                "03-24 18:00 Course",
                "03-26 12:00 Course"
            ]
        );
        assert_eq!(
            dates(&rest),
            [
                "03-30 14:00 Course",
                "04-06 14:00 Exam",
                "04-09 14:00 Course"
            ]
        );
        let written = rest.write();
        assert_eq!(written.matches("UID:b").count(), 2);
        assert_eq!(written.matches("LOCATION:Room 2").count(), 2);
        assert!(written.contains("COUNT=4") && !root.write().contains("Room 2"));
        // Again, as after a lost answer.
        let once = root.write();
        end_before(&mut root, when).unwrap();
        assert_eq!(root.write(), once);
    }

    #[test]
    fn whole_days_and_times_can_replace_each_other() {
        let mut root = Component::parse(COURSE).unwrap();
        let before = opened(&root, "2026-03-19 12:00");
        let mut after = before.clone();
        after.time = EventTime::AllDay {
            start_date: "2026-03-19".into(),
            end_date: "2026-03-19".into(),
        };
        change_all(&mut root, &before, &after, false).unwrap();
        assert_eq!(dates(&root)[..2], ["03-16 Course", "03-19 Course"]);
        assert_eq!(dates(&root).len(), 7);
        change_all(&mut root, &after, &before, false).unwrap();
        assert!(dates(&root).contains(&"03-16 12:00 Course".to_owned()));
    }

    #[test]
    fn a_new_series_begins_where_its_rule_does() {
        let mut event = opened(&Component::parse(COURSE).unwrap(), "2026-03-30 12:00");
        event.repeat = "FREQ=MONTHLY;BYDAY=-1FR;COUNT=2".into();
        event.time = first_time(&event, BERLIN).unwrap();
        let root = new_series("n", &event, BERLIN).unwrap();
        assert_eq!(dates(&root), ["04-24 12:00 Course", "05-29 12:00 Course"]);
        assert!(root.write().contains("BEGIN:VTIMEZONE"));
        event.repeat = "FREQ=DAILY;UNTIL=20200101".into();
        assert!(first_time(&event, BERLIN).is_err());
    }
}
