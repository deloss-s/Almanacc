//! Events. Each time a series appears is an event here, as with Google. See `series` for changes of
//! all of them.

use std::{collections::HashSet, time::Duration};

use almanacc_core::{
    Error, Result, mime,
    model::{Event, EventTime, reminders},
    provider::{CalendarProvider, Pushed},
    storage::{
        Database, EventChange, Imported, NewCalendar, RemoteCalendar, RemoteEvent, SeriesChange,
    },
    sync::now,
};
use async_trait::async_trait;
use chrono::{Days, NaiveDate};

use super::{
    ATTEMPTS, COLOR, CalDav, Collection, clash, dav::Changes, export, ics, ics::Component,
    ics::Occurrence, ics::When, import, is_due, new_file, path_of, series, stamp, too_busy,
};

const POLL: Duration = Duration::from_secs(60);
/// Which part of the calendar is kept on this device.
const DAYS_BACK: i64 = 365;
const DAYS_AHEAD: i64 = 730;
/// After this time everything is compared again, which also moves the kept part along.
const COMPARE_AFTER: i64 = 14 * 24 * 3600;
pub(crate) const KIND: &str = "VEVENT";
/// When a whole day rings on the day itself, as calendars of phones write it.
const MORNING: &str = "PT9H";

const FIELDS: &[fn(&Event, &Event) -> bool] = &[
    |a, b| a.title == b.title,
    |a, b| a.time == b.time,
    |a, b| a.location == b.location,
    |a, b| a.description == b.description,
    |a, b| a.guests == b.guests,
    |a, b| a.reminders == b.reminders,
];

/// The file of an event, and which part of a series it is.
fn parts(remote_id: &str) -> (&str, Option<When>) {
    match remote_id.split_once('#') {
        Some((file, key)) => (file, When::from_key(key)),
        None => (remote_id, None),
    }
}

fn id_in(file: &str, planned: Option<When>) -> String {
    match planned {
        Some(when) => format!("{file}#{}", when.key()),
        None => file.to_owned(),
    }
}

impl CalDav {
    async fn sync_events(
        &self,
        database: &Database,
        mut calendar: RemoteCalendar,
        collection: &Collection,
    ) -> Result<bool> {
        let now = now();
        let known = calendar.sync_token.as_deref();
        if !is_due(collection, known, calendar.compared_at, now, COMPARE_AFTER) {
            return Ok(false);
        }
        let is_recent = calendar
            .compared_at
            .is_some_and(|at| now - at < COMPARE_AFTER);
        let known = known.filter(|_| is_recent);
        let Changes {
            found,
            gone,
            complete,
            version,
        } = self.dav.changes(collection, known, KIND).await?;
        let (from, to) = (now - DAYS_BACK * 86_400, now + DAYS_AHEAD * 86_400);
        let mut events = Vec::new();
        let mut rules = Vec::new();
        for file in &found {
            if let Some(repeat) = series::repeat(&file.content) {
                rules.push((file.id.clone(), repeat));
            }
            for occurrence in ics::occurrences(&file.content, from, to) {
                if occurrence.start.seconds() <= to
                    && occurrence.end.seconds() >= from
                    && let Some(event) = read(&file.content, occurrence, calendar.id)
                {
                    events.push(RemoteEvent {
                        remote_id: id_in(&file.id, occurrence.planned),
                        etag: file.etag.clone(),
                        event: Event {
                            series: occurrence.planned.map(|_| file.id.clone()),
                            ..event
                        },
                        planned: occurrence.planned.map(When::key),
                    });
                }
            }
        }
        let mut removed = Vec::new();
        if !complete {
            let present: HashSet<_> = events.iter().map(|event| &event.remote_id).collect();
            let files = found.iter().map(|file| &file.id).chain(&gone);
            let files: HashSet<_> = files.map(String::as_str).collect();
            removed = database.remote_event_ids(calendar.id)?;
            removed.retain(|id| files.contains(parts(id).0) && !present.contains(id));
        }
        calendar.sync_token = version;
        if complete {
            calendar.compared_at = Some(now);
        }
        let changed = database.apply_remote_events(&calendar, &events, &removed, complete)?;
        Ok(database.set_series(calendar.id, &rules, complete)? || changed)
    }

    /// The server's version of an event.
    async fn fetch_event(&self, path: &str) -> Result<Option<(String, Component)>> {
        self.dav.get(path).await
    }

    /// Reads the event again after it was written.
    async fn saved(&self, path: &str, change: &EventChange, id: String) -> Result<Pushed> {
        let Some((etag, content)) = self.fetch_event(path).await? else {
            return Ok(Pushed::Conflict(None));
        };
        let found = remote(&content, &id, etag, change.event.calendar_id);
        Ok(found.map_or(Pushed::Conflict(None), Pushed::Saved))
    }

    async fn delete_event(&self, change: &EventChange) -> Result<Pushed> {
        let (file, planned) = parts(&change.remote_id);
        if file.is_empty() {
            return Ok(Pushed::Deleted);
        }
        let Some(base) = &change.base else {
            // It was never confirmed, but it may be there.
            let path = path_of(&change.calendar, file);
            self.dav.delete(&path, "").await?;
            return Ok(Pushed::Deleted);
        };
        let path = path_of(&change.base_calendar, file);
        for _ in 0..ATTEMPTS {
            let Some((etag, mut content)) = self.fetch_event(&path).await? else {
                return Ok(Pushed::Deleted);
            };
            let theirs = remote(&content, &change.remote_id, etag.clone(), base.calendar_id);
            let Some(theirs) = theirs else {
                return Ok(Pushed::Deleted);
            };
            if FIELDS.iter().any(|same| !same(base, &theirs.event)) {
                return Ok(Pushed::Conflict(Some(theirs)));
            }
            let done = match planned {
                Some(when) => {
                    ics::leave_out(&mut content, when);
                    self.replace(&path, &etag, &content, KIND).await?
                }
                None => self.dav.delete(&path, &etag).await?,
            };
            if done {
                return Ok(Pushed::Deleted);
            }
        }
        Err(too_busy())
    }

    async fn create_event(&self, change: &EventChange) -> Result<Pushed> {
        let id = change.remote_id.clone();
        let path = path_of(&change.calendar, &id);
        let mut content = new_file(&id, KIND);
        edit(&mut content, None, None, &change.event)?;
        if self.dav.put(&path, None, &content).await? {
            return self.saved(&path, change, id).await;
        }
        // An earlier attempt did it, but its answer was lost.
        for _ in 0..ATTEMPTS {
            let Some((etag, mut content)) = self.fetch_event(&path).await? else {
                return Ok(Pushed::Conflict(None));
            };
            edit(&mut content, None, None, &change.event)?;
            if self.dav.put(&path, Some(&etag), &content).await? {
                return self.saved(&path, change, id).await;
            }
        }
        Err(too_busy())
    }

    async fn update_event(&self, change: &EventChange, base: &Event) -> Result<Pushed> {
        let (file, planned) = parts(&change.remote_id);
        let is_moving = change.base_calendar != change.calendar;
        if is_moving && planned.is_some() {
            return Err(Error::Refused(
                "a single day of a repeating event cannot move to another calendar".into(),
            ));
        }
        let (old, new) = (
            path_of(&change.base_calendar, file),
            path_of(&change.calendar, file),
        );
        for _ in 0..ATTEMPTS {
            let mut source = &old;
            let mut current = self.fetch_event(source).await?;
            if current.is_none() && is_moving {
                // An earlier attempt may have moved it, but its answer was lost.
                source = &new;
                current = self.fetch_event(source).await?;
            }
            let Some((etag, mut content)) = current else {
                return Ok(Pushed::Conflict(None));
            };
            let theirs = remote(&content, &change.remote_id, etag.clone(), base.calendar_id);
            let Some(theirs) = theirs else {
                return Ok(Pushed::Conflict(None));
            };
            if clash(base, &change.event, &theirs.event, FIELDS) {
                return Ok(Pushed::Conflict(Some(theirs)));
            }
            edit(&mut content, planned, Some(base), &change.event)?;
            let done = if is_moving && source == &old {
                // It may be there already.
                let there = self.fetch_event(&new).await?;
                let there = there.as_ref().map(|(etag, _)| etag.as_str());
                self.dav.put(&new, there, &content).await? && self.dav.delete(&old, &etag).await?
            } else {
                self.dav.put(source, Some(&etag), &content).await?
            };
            if done {
                let id = change.remote_id.clone();
                return self.saved(&new, change, id).await;
            }
        }
        Err(too_busy())
    }
}

#[async_trait]
impl CalendarProvider for CalDav {
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool> {
        let found = self.collections(|collection| collection.events).await?;
        let list: Vec<_> = found
            .iter()
            .map(|collection| NewCalendar {
                remote_id: collection.path.clone(),
                name: collection.name.clone(),
                color: collection.color.clone().unwrap_or_else(|| COLOR.into()),
                visible: true,
                read_only: collection.read_only,
            })
            .collect();
        let mut changed = database.set_remote_calendars(account_id, &list)?;
        let mut first_error = None;
        for calendar in database.remote_calendars(account_id)? {
            let collection = found.iter().find(|found| found.path == calendar.remote_id);
            let Some(collection) = collection else {
                continue;
            };
            match self.sync_events(database, calendar, collection).await {
                Ok(any) => changed |= any,
                // It was deleted a moment ago.
                Err(Error::NotFound) => {}
                // One calendar that cannot be read must not hide the others.
                Err(error @ Error::Refused(_)) => {
                    first_error.get_or_insert(error);
                }
                Err(error) => return Err(error),
            }
        }
        first_error.map_or(Ok(changed), Err)
    }

    async fn push(&self, change: &EventChange) -> Result<Pushed> {
        match &change.base {
            _ if change.deleted => self.delete_event(change).await,
            Some(base) => self.update_event(change, base).await,
            None => self.create_event(change).await,
        }
    }

    async fn push_series(&self, change: &SeriesChange) -> Result<()> {
        self.change_series(change).await
    }

    async fn export_calendar(&self, remote_id: &str, name: &str) -> Result<String> {
        let files = self.dav.everything(remote_id, KIND).await?;
        let parts = files.into_iter().flat_map(|file| file.content.children);
        Ok(export::file(name, parts))
    }

    async fn import_calendar(&self, remote_id: &str, text: &str) -> Result<Imported> {
        let parts = import::parts(text)?;
        let there = self.dav.everything(remote_id, KIND).await?;
        let there: HashSet<_> = there
            .iter()
            .flat_map(|file| &file.content.children)
            .map(|child| child.text("UID"))
            .collect();
        let mut tally = import::Tally::default();
        for mut part in parts {
            if there.contains(&part.uid) {
                tally.note(Ok(false))?;
                continue;
            }
            part.file.children.iter_mut().for_each(without_invitations);
            // The same event always gets the same name, so repeating an import is safe.
            let path = path_of(remote_id, &import::name_of(&part.uid));
            tally.note(self.dav.put(&path, None, &part.file).await)?;
        }
        tally.finish()
    }

    async fn create_calendar(&self, name: &str, color: &str) -> Result<NewCalendar> {
        Ok(NewCalendar {
            remote_id: self.dav.create(name, Some(color), KIND).await?,
            name: name.into(),
            color: color.into(),
            visible: true,
            read_only: false,
        })
    }

    async fn rename_calendar(&self, remote_id: &str, name: &str) -> Result<()> {
        self.dav.rename(remote_id, name).await
    }

    async fn delete_calendar(&self, remote_id: &str) -> Result<()> {
        self.dav.delete(remote_id, "").await.map(|_| ())
    }

    fn poll_interval(&self) -> Duration {
        POLL
    }
}

fn remote(content: &Component, id: &str, etag: String, calendar_id: i64) -> Option<RemoteEvent> {
    let (file, planned) = parts(id);
    let occurrence = ics::occurrence(content, planned)?;
    Some(RemoteEvent {
        remote_id: id.to_owned(),
        etag,
        event: Event {
            series: planned.map(|_| file.to_owned()),
            ..read(content, occurrence, calendar_id)?
        },
        planned: planned.map(When::key),
    })
}

/// Returns `None` for cancelled events.
pub(crate) fn read(
    root: &Component,
    occurrence: Occurrence<'_>,
    calendar_id: i64,
) -> Option<Event> {
    let component = occurrence.component;
    if component.text("STATUS").eq_ignore_ascii_case("CANCELLED") {
        return None;
    }
    let time = match (occurrence.start, occurrence.end) {
        (When::Day(first), When::Day(after)) => EventTime::AllDay {
            start_date: first.to_string(),
            end_date: (after - Days::new(1)).max(first).to_string(),
        },
        (start, end) => EventTime::Timed {
            starts_at: start.seconds(),
            ends_at: end.seconds(),
        },
    };
    let guests: Vec<_> = component
        .all("ATTENDEE")
        .filter(|guest| !is_thing(*guest))
        .filter_map(|guest| address_of(guest.value))
        .collect();
    let alarms = component.children.iter();
    let minutes = alarms.filter_map(|alarm| reminder(root, alarm, occurrence));
    Some(Event {
        id: None,
        calendar_id,
        title: match component.text("SUMMARY") {
            title if title.is_empty() => "(no title)".into(),
            title => title,
        },
        time,
        location: component.text("LOCATION"),
        description: component.text("DESCRIPTION"),
        guests: guests.join(", "),
        reminders: reminders(minutes),
        series: None,
        repeat: String::new(),
    })
}

/// Tells the server not to write to the guests (RFC 6638).
fn without_invitations(event: &mut Component) {
    for line in event.lines_mut() {
        let (name, property) = ics::split(line);
        let is_person = ["ATTENDEE", "ORGANIZER"]
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known));
        if is_person && property.param("SCHEDULE-AGENT").is_none() {
            let at = name.len();
            line.insert_str(at, ";SCHEDULE-AGENT=NONE");
        }
    }
}

fn is_thing(guest: ics::Property<'_>) -> bool {
    let kind = guest.param("CUTYPE").unwrap_or_default();
    ["ROOM", "RESOURCE"].contains(&kind.to_uppercase().as_str())
}

fn address_of(value: &str) -> Option<String> {
    let start = value.get(..7)?;
    start
        .eq_ignore_ascii_case("mailto:")
        .then(|| value[7..].trim().to_owned())
        .filter(|address| !address.is_empty())
}

fn is_reminder(alarm: &Component) -> bool {
    alarm.name == "VALARM" && !alarm.text("ACTION").eq_ignore_ascii_case("EMAIL")
}

/// How many minutes before the event an alarm goes off. Many apps let whole days ring in the morning
/// of the day, which is 0 here.
fn reminder(root: &Component, alarm: &Component, occurrence: Occurrence<'_>) -> Option<i64> {
    if !is_reminder(alarm) {
        return None;
    }
    let trigger = alarm.get("TRIGGER")?;
    let seconds = match ics::duration(trigger.value) {
        Some(before) => {
            let at_end = trigger
                .param("RELATED")
                .is_some_and(|related| related == "END");
            let length = occurrence.end.seconds() - occurrence.start.seconds();
            before + if at_end { length } else { 0 }
        }
        None => {
            let at = ics::Moment::read(root, trigger)?.when().seconds();
            at - occurrence.start.seconds()
        }
    };
    let is_day = matches!(occurrence.start, When::Day(_));
    match seconds {
        1..86_400 if is_day => Some(0),
        _ => (seconds <= 0).then_some(-seconds / 60),
    }
}

/// Puts the fields of `event` that differ from `base` into the file.
pub(crate) fn edit(
    root: &mut Component,
    planned: Option<When>,
    base: Option<&Event>,
    event: &Event,
) -> Result<()> {
    let index = if base.is_none() {
        root.children.iter().position(|child| child.name == KIND)
    } else {
        ics::component_of(root, planned)
    };
    let index = index.ok_or(Error::NotFound)?;
    let mut component = root.children[index].clone();
    let differs = |same: fn(&Event, &Event) -> bool| base.is_none_or(|base| !same(base, event));
    if differs(|a, b| a.title == b.title) {
        component.set_text("SUMMARY", &event.title);
    }
    if differs(|a, b| a.location == b.location) {
        component.set_text("LOCATION", &event.location);
    }
    if differs(|a, b| a.description == b.description) {
        component.set_text("DESCRIPTION", &event.description);
        // Another program keeps the same text with its layout here.
        component.remove("X-ALT-DESC");
    }
    if differs(|a, b| a.time == b.time) {
        let (start, end) = match &event.time {
            EventTime::Timed { starts_at, ends_at } => (When::At(*starts_at), When::At(*ends_at)),
            EventTime::AllDay {
                start_date,
                end_date,
            } => {
                let day = |text: &str| {
                    let day = NaiveDate::parse_from_str(text, "%Y-%m-%d");
                    day.map_err(|_| Error::Invalid("the date is not valid"))
                };
                let after = day(end_date)? + Days::new(1);
                (When::Day(day(start_date)?), When::Day(after))
            }
        };
        ics::set_time(root, &mut component, start, end);
        let sequence = component.text("SEQUENCE").parse::<u32>().unwrap_or(0);
        component.set("SEQUENCE", "", &(sequence + 1).to_string());
    }
    if differs(|a, b| a.guests == b.guests) {
        let wanted = mime::split_addresses(&event.guests);
        let is_wanted = |address: &str| {
            let mut wanted = wanted.iter();
            wanted.any(|(_, other)| other.eq_ignore_ascii_case(address))
        };
        component.retain("ATTENDEE", |guest| {
            is_thing(guest) || address_of(guest.value).is_none_or(|address| is_wanted(&address))
        });
        let known: Vec<_> = component
            .all("ATTENDEE")
            .filter_map(|guest| address_of(guest.value))
            .collect();
        for (name, address) in &wanted {
            if known
                .iter()
                .any(|other| other.eq_ignore_ascii_case(address))
            {
                continue;
            }
            // Quotes and line breaks cannot be written here.
            let name: String = name
                .chars()
                .filter(|letter| *letter != '"' && !letter.is_control())
                .collect();
            let name = if name.is_empty() {
                name
            } else {
                format!(";CN=\"{name}\"")
            };
            component.add("ATTENDEE", &name, &format!("mailto:{address}"));
        }
    }
    let is_day = |event: &Event| matches!(event.time, EventTime::AllDay { .. });
    if base.is_none_or(|base| base.reminders != event.reminders || is_day(base) != is_day(event)) {
        component.children.retain(|child| !is_reminder(child));
        for minutes in &event.reminders {
            let mut alarm = Component::new("VALARM");
            alarm.add("ACTION", "", "DISPLAY");
            alarm.set_text("DESCRIPTION", &event.title);
            let trigger = if *minutes == 0 && is_day(event) {
                MORNING.into()
            } else {
                format!("-PT{minutes}M")
            };
            alarm.add("TRIGGER", "", &trigger);
            component.children.push(alarm);
        }
    }
    stamp(&mut component, now());
    root.children[index] = component;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_days_ring_in_the_morning() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Trip\r\n\
            DTSTART;VALUE=DATE:20260301\r\nDTEND;VALUE=DATE:20260302\r\n\
            BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:PT8H\r\nEND:VALARM\r\n\
            BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15H\r\nEND:VALARM\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut root = Component::parse(text).unwrap();
        let base = remote(&root, "a", String::new(), 7).unwrap().event;
        assert_eq!(base.reminders, [0, 900]);
        let event = Event {
            reminders: vec![0],
            ..base.clone()
        };
        edit(&mut root, None, Some(&base), &event).unwrap();
        let written = root.write();
        assert!(written.contains("TRIGGER:PT9H") && !written.contains("-PT15H"));
        assert_eq!(
            remote(&root, "a", String::new(), 7)
                .unwrap()
                .event
                .reminders,
            [0]
        );
    }

    #[test]
    fn only_what_was_changed_is_replaced() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Lunch\\, late\r\n\
            DTSTART;TZID=Europe/Berlin:20260301T120000\r\nDTEND;TZID=Europe/Berlin:20260301T130000\r\n\
            X-MINE:1\r\nATTENDEE;PARTSTAT=ACCEPTED:mailto:Anna@example.com\r\n\
            ATTENDEE;CUTYPE=ROOM:mailto:room@example.com\r\n\
            BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-P1D\r\nEND:VALARM\r\n\
            BEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut root = Component::parse(text).unwrap();
        let base = remote(&root, "a", String::new(), 7).unwrap().event;
        assert_eq!(base.title, "Lunch, late");
        assert_eq!(base.guests, "Anna@example.com");
        assert_eq!(base.reminders, [15]);
        let EventTime::Timed { starts_at, ends_at } = base.time else {
            panic!("this is no day");
        };
        let event = Event {
            guests: "anna@example.com, Ben <ben@example.com>".into(),
            time: EventTime::Timed {
                starts_at: starts_at + 3600,
                ends_at: ends_at + 3600,
            },
            reminders: vec![5, 60],
            ..base.clone()
        };
        edit(&mut root, None, Some(&base), &event).unwrap();
        let written = root.write();
        for line in [
            "DTSTART;TZID=Europe/Berlin:20260301T130000",
            "X-MINE:1",
            "ATTENDEE;PARTSTAT=ACCEPTED:mailto:Anna@example.com",
            "ATTENDEE;CUTYPE=ROOM:mailto:room@example.com",
            "ATTENDEE;CN=\"Ben\":mailto:ben@example.com",
            "TRIGGER:-P1D",
            "TRIGGER:-PT5M",
            "TRIGGER:-PT60M",
            "SUMMARY:Lunch\\, late",
        ] {
            assert!(
                written.contains(&format!("{line}\r\n")),
                "{line}\n{written}"
            );
        }
        assert!(!written.contains("-PT15M"));
    }
}
