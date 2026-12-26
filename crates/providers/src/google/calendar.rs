//! Google Calendar through its own API.
//!
//! Google expands repeating events itself, so every occurrence is an event here. See `series` for
//! changes of all of them.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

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
use chrono::{DateTime, Days, NaiveDate, SecondsFormat, TimeDelta, Utc};
use chrono_tz::Tz;
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::caldav::{
    events, export,
    ics::{self, Component, When},
    import,
};

use super::{
    api::{Api, Failure, Request, escaped, list, text},
    series,
};

const POLL: Duration = Duration::from_secs(60);
/// Which part of the calendar is kept on this device.
const DAYS_BACK: i64 = 365;
const DAYS_AHEAD: i64 = 730;
/// After this time everything is compared again, which also moves the kept part along.
const COMPARE_AFTER: i64 = 14 * 24 * 3600;
const COLOR: &str = "#0b57d0";
/// Google allows no more for one event. The UI has the same limit.
const MOST_REMINDERS: usize = 5;

pub struct GoogleCalendar {
    pub(super) api: Arc<Api>,
}

impl GoogleCalendar {
    pub fn new(api: Arc<Api>) -> Self {
        Self { api }
    }

    fn calendar_url(&self, calendar: &str) -> String {
        let base = &self.api.endpoints.calendar;
        format!("{base}/calendars/{}", escaped(calendar))
    }

    /// The calendar in the user's list, with what the user has set for it.
    fn entry_url(&self, calendar: &str) -> String {
        let base = &self.api.endpoints.calendar;
        format!("{base}/users/me/calendarList/{}", escaped(calendar))
    }

    pub(super) fn events_url(&self, calendar: &str) -> String {
        format!("{}/events", self.calendar_url(calendar))
    }

    pub(super) fn event_url(&self, calendar: &str, event: &str) -> String {
        format!("{}/{}", self.events_url(calendar), escaped(event))
    }

    async fn calendars(&self) -> Result<Vec<Found>> {
        let mut found: Vec<Found> = Vec::new();
        let mut page = String::new();
        loop {
            let url = format!("{}/users/me/calendarList", self.api.endpoints.calendar);
            let mut request = Request::get(url).query("maxResults", 250);
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            found.extend(list(&answer["items"]).map(Found::read));
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                break;
            }
        }
        found.sort_by_key(|calendar| (!calendar.is_primary, calendar.calendar.read_only));
        Ok(found)
    }

    /// Returns whether anything visible is different.
    async fn sync_events(
        &self,
        database: &Database,
        mut calendar: RemoteCalendar,
        reminders: &Defaults,
    ) -> Result<bool> {
        let now = now();
        let is_recent = calendar
            .compared_at
            .is_some_and(|at| now - at < COMPARE_AFTER);
        let mut token = calendar.sync_token.take().filter(|_| is_recent);
        let mut events = Vec::new();
        let mut removed = Vec::new();
        let mut page = String::new();
        loop {
            // These must stay the same as long as the token is used.
            let mut request = Request::get(self.events_url(&calendar.remote_id))
                .query("singleEvents", true)
                .query("maxResults", 2500);
            request = match &token {
                Some(token) => request.query("syncToken", token),
                None => request
                    .query("timeMin", date_time(now - DAYS_BACK * 86_400))
                    .query("timeMax", date_time(now + DAYS_AHEAD * 86_400)),
            };
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = match self.api.call(request).await {
                // The token is too old, so everything is read again.
                Err(Failure {
                    status: 400 | 410, ..
                }) if token.is_some() => {
                    token = None;
                    page.clear();
                    events.clear();
                    removed.clear();
                    continue;
                }
                answer => answer?,
            };
            for item in list(&answer["items"]) {
                match read_event(item, calendar.id, reminders) {
                    Some(event) => events.push(event),
                    None => removed.push(text(&item["id"])),
                }
            }
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                calendar.sync_token =
                    Some(text(&answer["nextSyncToken"])).filter(|t| !t.is_empty());
                break;
            }
        }
        let complete = token.is_none();
        if complete {
            calendar.compared_at = Some(now);
        }
        let rules = self.rules(&calendar, &events, complete).await?;
        let changed = database.apply_remote_events(&calendar, &events, &removed, complete)?;
        Ok(database.set_series(calendar.id, &rules, complete)? || changed)
    }

    /// How the series of the events repeat. The occurrences do not tell it.
    async fn rules(
        &self,
        calendar: &RemoteCalendar,
        events: &[RemoteEvent],
        complete: bool,
    ) -> Result<Vec<(String, String)>> {
        let series = events.iter().filter_map(|event| event.event.series.clone());
        let series: HashSet<String> = series.collect();
        let mut rules = Vec::new();
        if complete && !series.is_empty() {
            for item in self.everything(&calendar.remote_id).await? {
                let id = text(&item["id"]);
                if series.contains(&id) {
                    rules.push((id, series::repeat(&item)));
                }
            }
        } else {
            for id in series {
                let request = Request::get(self.event_url(&calendar.remote_id, &id));
                match self.api.call(request).await {
                    Ok(item) => rules.push((id, series::repeat(&item))),
                    // It has gone in this moment.
                    Err(Failure {
                        error: Error::NotFound,
                        ..
                    }) => {}
                    Err(failure) => return Err(failure.error),
                }
            }
        }
        Ok(rules)
    }

    /// Repeating events as such, together with their exceptions.
    async fn everything(&self, calendar: &str) -> Result<Vec<Value>> {
        let mut found = Vec::new();
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.events_url(calendar))
                .query("singleEvents", false)
                .query("maxResults", 2500);
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            found.extend(list(&answer["items"]).cloned());
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok(found);
            }
        }
    }

    async fn fetch(&self, calendar: &str, change: &EventChange) -> Result<Option<Value>> {
        let request = Request::get(self.event_url(calendar, &change.remote_id));
        match self.api.call(request).await {
            Ok(item) if item["status"] == "cancelled" => Ok(None),
            Ok(item) => Ok(Some(item)),
            Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(None),
            Err(failure) => Err(failure.error),
        }
    }

    /// Returns false if everything was there already.
    async fn import(
        &self,
        calendar: &str,
        copies: Vec<Copied>,
        there: &HashSet<String>,
    ) -> Result<bool> {
        let mut any = false;
        for copy in copies {
            if there.contains(&copy.uid) {
                continue;
            }
            // This makes a private copy, and nobody gets mail about it.
            let url = format!("{}/import", self.events_url(calendar));
            let request = Request::new(Method::POST, url).json(&Value::Object(copy.body));
            let created = match self.api.call(request).await {
                Err(Failure { status: 409, .. }) => continue,
                created => created?,
            };
            any = true;
            let id = text(&created["id"]);
            if let Err(error) = self.import_exceptions(calendar, &id, copy.exceptions).await {
                // Without them the series is wrong, and the next import would leave it so.
                let request = Request::new(Method::DELETE, self.event_url(calendar, &id))
                    .query("sendUpdates", "none");
                let _ = self.api.call(request).await;
                return Err(error);
            }
        }
        Ok(any)
    }

    async fn import_exceptions(
        &self,
        calendar: &str,
        series: &str,
        exceptions: Vec<(When, Map<String, Value>)>,
    ) -> Result<()> {
        let times = || exceptions.iter().map(|(planned, _)| planned.seconds());
        let (Some(first), Some(last)) = (times().min(), times().max()) else {
            return Ok(());
        };
        let mut instances = HashMap::new();
        let mut page = String::new();
        loop {
            let url = format!("{}/instances", self.event_url(calendar, series));
            let mut request = Request::get(url)
                .query("maxResults", 2500)
                .query("timeMin", date_time(first - 2 * 86_400))
                .query("timeMax", date_time(last + 2 * 86_400));
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            for item in list(&answer["items"]) {
                if let Some(planned) = planned(&item["originalStartTime"]) {
                    instances.insert(planned.key(), text(&item["id"]));
                }
            }
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                break;
            }
        }
        for (planned, body) in exceptions {
            // An exception to a day that the series does not have means nothing.
            let Some(id) = instances.get(&planned.key()) else {
                continue;
            };
            let request = Request::new(Method::PATCH, self.event_url(calendar, id))
                .query("sendUpdates", "none")
                .json(&Value::Object(body));
            self.api.call(request).await?;
        }
        Ok(())
    }

    async fn delete(&self, change: &EventChange) -> Result<Pushed> {
        let calendar = if change.base.is_some() {
            &change.base_calendar
        } else {
            &change.calendar
        };
        if change.remote_id.is_empty() {
            return Ok(Pushed::Deleted);
        }
        let mut etag = change.etag.clone();
        loop {
            let guests = change.base.as_ref().map_or("", |base| base.guests.as_str());
            let url = self.event_url(calendar, &change.remote_id);
            let request = Request::new(Method::DELETE, url)
                .query("sendUpdates", updates(&[guests]))
                .if_match(&etag);
            match self.api.call(request).await {
                Ok(_)
                | Err(Failure {
                    error: Error::NotFound,
                    ..
                }) => return Ok(Pushed::Deleted),
                Err(Failure { status: 412, .. }) => {
                    let Some(item) = self.fetch(calendar, change).await? else {
                        return Ok(Pushed::Deleted);
                    };
                    match self.is_conflict(change, &item) {
                        Some(server) => return Ok(Pushed::Conflict(Some(server))),
                        None => next_etag(&mut etag, &item)?,
                    }
                }
                Err(failure) => return Err(failure.error),
            }
        }
    }

    /// The server's version of an event, if somebody has changed anything that the app knows.
    fn is_conflict(&self, change: &EventChange, item: &Value) -> Option<RemoteEvent> {
        let base = change.base.as_ref()?;
        let server = read_event(item, base.calendar_id, &Defaults::same(&base.reminders))?;
        let same = Event {
            id: base.id,
            series: base.series.clone(),
            repeat: base.repeat.clone(),
            ..server.event.clone()
        } == *base;
        (!same).then_some(server)
    }

    async fn create(&self, change: &EventChange) -> Result<Pushed> {
        let event = &change.event;
        let mut body = differences(None, event, &Value::Null);
        body.insert("id".into(), json!(change.remote_id));
        let request = Request::new(Method::POST, self.events_url(&change.calendar))
            .query("sendUpdates", updates(&[&event.guests]))
            .json(&Value::Object(body));
        let item = match self.api.call(request).await {
            // An earlier attempt did it, but its answer was lost.
            Err(Failure { status: 409, .. }) => {
                let created = self.fetch(&change.calendar, change).await?;
                let created = created.ok_or_else(|| {
                    Error::Refused("it was deleted somewhere else in the meantime".into())
                })?;
                let body = differences(None, event, &created);
                self.patch(&change.calendar, change, "", body, &[&event.guests])
                    .await?
            }
            item => item?,
        };
        saved(&item, change)
    }

    async fn patch(
        &self,
        calendar: &str,
        change: &EventChange,
        etag: &str,
        body: Map<String, Value>,
        guests: &[&str],
    ) -> std::result::Result<Value, Failure> {
        let url = self.event_url(calendar, &change.remote_id);
        let request = Request::new(Method::PATCH, url)
            .query("sendUpdates", updates(guests))
            .if_match(etag)
            .json(&Value::Object(body));
        self.api.call(request).await
    }

    async fn update(&self, change: &EventChange, base: &Event) -> Result<Pushed> {
        let event = &change.event;
        let guests = [base.guests.as_str(), event.guests.as_str()];
        let mut etag = change.etag.clone();
        let mut calendar = change.base_calendar.as_str();
        // These lists replace the old ones, so what else is known about them has to be kept.
        let mut current = Value::Null;
        if base.guests != event.guests || base.reminders != event.reminders {
            current = match self.fetch(calendar, change).await? {
                Some(item) => item,
                None => return Ok(Pushed::Conflict(None)),
            };
            if let Some(server) = self.is_conflict(change, &current) {
                return Ok(Pushed::Conflict(Some(server)));
            }
            etag = text(&current["etag"]);
        }
        if change.base_calendar != change.calendar {
            let url = format!("{}/move", self.event_url(calendar, &change.remote_id));
            let request = Request::new(Method::POST, url)
                .query("destination", &change.calendar)
                .query("sendUpdates", updates(&guests));
            match self.api.call(request).await {
                Ok(item) => etag = text(&item["etag"]),
                Err(Failure {
                    error: Error::NotFound,
                    ..
                }) => {
                    // An earlier attempt may have moved it, but its answer was lost.
                    let Some(item) = self.fetch(&change.calendar, change).await? else {
                        return Ok(Pushed::Conflict(None));
                    };
                    etag = text(&item["etag"]);
                }
                Err(failure) => return Err(failure.error),
            }
            calendar = &change.calendar;
        }
        loop {
            let body = differences(Some(base), event, &current);
            let result = if body.is_empty() {
                let item = self.fetch(calendar, change).await?;
                item.ok_or(Failure::from(Error::NotFound))
            } else {
                self.patch(calendar, change, &etag, body, &guests).await
            };
            match result {
                Ok(item) => return saved(&item, change),
                Err(Failure { status: 412, .. }) => {
                    let Some(item) = self.fetch(calendar, change).await? else {
                        return Ok(Pushed::Conflict(None));
                    };
                    if let Some(server) = self.is_conflict(change, &item) {
                        return Ok(Pushed::Conflict(Some(server)));
                    }
                    next_etag(&mut etag, &item)?;
                }
                Err(Failure {
                    error: Error::NotFound,
                    ..
                }) => return Ok(Pushed::Conflict(None)),
                Err(failure) => return Err(failure.error),
            }
        }
    }
}

#[async_trait]
impl CalendarProvider for GoogleCalendar {
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool> {
        let found = self.calendars().await?;
        let list: Vec<_> = found.iter().map(|found| found.calendar.clone()).collect();
        let mut changed = database.set_remote_calendars(account_id, &list)?;
        let mut first_error = None;
        for calendar in database.remote_calendars(account_id)? {
            let reminders = found
                .iter()
                .find(|found| found.calendar.remote_id == calendar.remote_id)
                .map(|found| found.reminders.clone())
                .unwrap_or_default();
            match self.sync_events(database, calendar, &reminders).await {
                Ok(any) => changed |= any,
                // Google lists some public calendars that do not exist any more.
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
        if change.deleted {
            return self.delete(change).await;
        }
        match &change.base {
            Some(base) => self.update(change, base).await,
            None => self.create(change).await,
        }
    }

    async fn push_series(&self, change: &SeriesChange) -> Result<()> {
        self.change_series(change).await
    }

    async fn create_calendar(&self, name: &str, _color: &str) -> Result<NewCalendar> {
        let url = format!("{}/calendars", self.api.endpoints.calendar);
        let request = Request::new(Method::POST, url)
            .json(&json!({ "summary": name }))
            .once();
        let item = match self.api.call(request).await {
            Err(Failure {
                error: Error::Unconfirmed,
                ..
            }) => {
                return Err(Error::Provider(
                    "Google did not confirm the calendar".into(),
                ));
            }
            item => item?,
        };
        Ok(NewCalendar {
            remote_id: text(&item["id"]),
            name: name.into(),
            color: COLOR.into(),
            visible: true,
            read_only: false,
        })
    }

    async fn rename_calendar(&self, remote_id: &str, name: &str) -> Result<()> {
        let entry_url = self.entry_url(remote_id);
        let entry = self.api.call(Request::get(entry_url.clone())).await?;
        let is_owner = entry["accessRole"] == "owner";
        if is_owner {
            let request = Request::new(Method::PATCH, self.calendar_url(remote_id))
                .json(&json!({ "summary": name }));
            self.api.call(request).await?;
        }
        // The user's own name for a calendar hides the real one.
        if !is_owner || !text(&entry["summaryOverride"]).is_empty() {
            let request =
                Request::new(Method::PATCH, entry_url).json(&json!({ "summaryOverride": name }));
            self.api.call(request).await?;
        }
        Ok(())
    }

    async fn delete_calendar(&self, remote_id: &str) -> Result<()> {
        let entry_url = self.entry_url(remote_id);
        let entry = match self.api.call(Request::get(entry_url.clone())).await {
            Err(Failure {
                error: Error::NotFound,
                ..
            }) => return Ok(()),
            entry => entry?,
        };
        if entry["primary"] == true {
            return Err(Error::Invalid(
                "Google does not allow the main calendar to be deleted",
            ));
        }
        // The calendar of somebody else only leaves the list.
        let url = if entry["accessRole"] == "owner" {
            self.calendar_url(remote_id)
        } else {
            entry_url
        };
        match self.api.call(Request::new(Method::DELETE, url)).await {
            Ok(_)
            | Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(()),
            Err(failure) => Err(failure.error),
        }
    }

    async fn export_calendar(&self, remote_id: &str, name: &str) -> Result<String> {
        let entry = self
            .api
            .call(Request::get(self.entry_url(remote_id)))
            .await?;
        let reminders = Defaults::read(&entry["defaultReminders"]);
        let items = self.everything(remote_id).await?;
        Ok(export::file(name, components(&items, &reminders)?))
    }

    async fn import_calendar(&self, remote_id: &str, text: &str) -> Result<Imported> {
        let parts = import::parts(text)?;
        let there = self.everything(remote_id).await?;
        let there: HashSet<_> = there
            .iter()
            .map(|item| self::text(&item["iCalUID"]))
            .collect();
        let mut tally = import::Tally::default();
        for part in &parts {
            let result = match copies(part) {
                Ok(copies) => self.import(remote_id, copies, &there).await,
                Err(error) => Err(error),
            };
            tally.note(result)?;
        }
        tally.finish()
    }

    fn poll_interval(&self) -> Duration {
        POLL
    }
}

/// Google's events in the words of iCalendar.
pub(super) fn components(items: &[Value], reminders: &Defaults) -> Result<Vec<Component>> {
    let mut found = Vec::new();
    for item in items {
        let Some(event) = read_event(item, 0, reminders) else {
            continue;
        };
        let id = &event.remote_id;
        let uid = Some(text(&item["iCalUID"])).filter(|uid| !uid.is_empty());
        let mut component = export::component(uid.as_ref().unwrap_or(id), &event.event)?;
        for (name, field) in [
            ("DTSTART", "start"),
            ("DTEND", "end"),
            ("RECURRENCE-ID", "originalStartTime"),
        ] {
            if let Some((params, value)) = moment(&item[field]) {
                component.set(name, &params, &value);
            }
        }
        for line in list(&item["recurrence"]) {
            component.add_line(&text(line));
        }
        // Days that were taken out of the series.
        for other in items {
            if other["status"] == "cancelled"
                && other["recurringEventId"] == item["id"]
                && let Some((params, value)) = moment(&other["originalStartTime"])
            {
                component.add("EXDATE", &params, &value);
            }
        }
        found.push(component);
    }
    Ok(found)
}

/// An event of a file in the words of Google.
struct Copied {
    uid: String,
    body: Map<String, Value>,
    /// Changed parts of a series, by the time at which they were planned.
    exceptions: Vec<(When, Map<String, Value>)>,
}

fn copies(part: &import::Part) -> Result<Vec<Copied>> {
    let root = &part.file;
    let (changed, whole): (Vec<_>, Vec<_>) = root
        .children
        .iter()
        .filter(|child| child.name == "VEVENT")
        .partition(|child| child.get("RECURRENCE-ID").is_some());
    let copied = |event: &Component, uid: String| -> Result<Option<Copied>> {
        let Some(mut body) = copy(root, event)? else {
            return Ok(None);
        };
        body.insert("iCalUID".into(), json!(uid));
        Ok(Some(Copied {
            uid,
            body,
            exceptions: Vec::new(),
        }))
    };
    let Some(event) = whole.first() else {
        // Single days of a series that is not in the file.
        let single = changed.iter().filter_map(|event| {
            let planned = ics::written(root, event)?.planned?;
            copied(event, format!("{}-{}", part.uid, planned.key())).transpose()
        });
        return single.collect();
    };
    let Some(mut found) = copied(event, part.uid.clone())? else {
        return Ok(Vec::new());
    };
    if ics::is_series(event) {
        let recurrence = recurrence(root, event)?;
        found.body.insert("recurrence".into(), json!(recurrence));
        for event in changed {
            let Some(planned) = ics::written(root, event).and_then(|written| written.planned)
            else {
                continue;
            };
            let gone = || Map::from_iter([("status".to_owned(), json!("cancelled"))]);
            let body = copy(root, event)?.unwrap_or_else(gone);
            found.exceptions.push((planned, body));
        }
    }
    Ok(vec![found])
}

fn unknown_zone() -> Error {
    Error::Refused("the file has an event in an unknown time zone".into())
}

/// The fields of an event, or `None` if it is cancelled.
fn copy(root: &Component, component: &Component) -> Result<Option<Map<String, Value>>> {
    let written = ics::written(root, component);
    let written = written.ok_or(Error::Invalid("the file has an event without a date"))?;
    let Some(mut event) = events::read(root, written, 0) else {
        return Ok(None);
    };
    // As guests they would get mail when the user changes the event.
    if !event.guests.is_empty() {
        let guests = std::mem::take(&mut event.guests);
        let space = if event.description.is_empty() {
            ""
        } else {
            "\n\n"
        };
        event.description += &format!("{space}Guests: {guests}");
    }
    // Google allows no more than four weeks.
    event.reminders = reminders(event.reminders.iter().map(|minutes| *minutes.min(&40_320)));
    let mut body = differences(None, &event, &Value::Null);
    if matches!(event.time, EventTime::Timed { .. }) {
        let zone = ics::zone_of(root, component).ok_or_else(unknown_zone)?;
        for name in ["start", "end"] {
            body[name]["timeZone"] = json!(zone.name());
        }
    }
    if component.text("TRANSP").eq_ignore_ascii_case("TRANSPARENT") {
        body.insert("transparency".into(), json!("transparent"));
    }
    if ["PRIVATE", "CONFIDENTIAL"].contains(&component.text("CLASS").to_uppercase().as_str()) {
        body.insert("visibility".into(), json!("private"));
    }
    Ok(Some(body))
}

/// The rules of a series, with all time zones by their official names.
fn recurrence(root: &Component, component: &Component) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    for name in ["RRULE", "EXRULE"] {
        let rules = component.all(name);
        lines.extend(rules.map(|rule| format!("{name}:{}", rule.value)));
    }
    for name in ["RDATE", "EXDATE"] {
        for when in ics::times(root, component, name) {
            lines.push(match when {
                When::Day(_) => format!("{name};VALUE=DATE:{}", when.key()),
                When::At(at) => {
                    let zone = ics::zone_of(root, component).ok_or_else(unknown_zone)?;
                    let time = DateTime::from_timestamp(at, 0).unwrap_or_default();
                    let time = time.with_timezone(&zone).format("%Y%m%dT%H%M%S");
                    format!("{name};TZID={}:{time}", zone.name())
                }
            });
        }
    }
    Ok(lines)
}

/// When a part of a series was planned.
pub(super) fn planned(time: &Value) -> Option<When> {
    if let Some(day) = time["date"].as_str() {
        return NaiveDate::parse_from_str(day, "%Y-%m-%d")
            .ok()
            .map(When::Day);
    }
    let at = DateTime::parse_from_rfc3339(time["dateTime"].as_str()?).ok()?;
    Some(When::At(at.timestamp()))
}

/// Parameters and value of a date or a time, in the time zone that Google names.
fn moment(time: &Value) -> Option<(String, String)> {
    if let Some(day) = time["date"].as_str() {
        return Some((";VALUE=DATE".into(), day.replace('-', "")));
    }
    let at = DateTime::parse_from_rfc3339(time["dateTime"].as_str()?).ok()?;
    Some(match text(&time["timeZone"]).parse::<Tz>() {
        Ok(zone) if zone != Tz::UTC => (
            format!(";TZID={}", zone.name()),
            at.with_timezone(&zone).format("%Y%m%dT%H%M%S").to_string(),
        ),
        _ => (String::new(), ics::utc_text(at.timestamp())),
    })
}

/// A calendar in the list of the account.
struct Found {
    calendar: NewCalendar,
    is_primary: bool,
    /// Minutes before an event, unless the event says otherwise.
    reminders: Defaults,
}

impl Found {
    fn read(item: &Value) -> Self {
        let name = match text(&item["summaryOverride"]) {
            own if own.is_empty() => text(&item["summary"]),
            own => own,
        };
        let color = text(&item["backgroundColor"]);
        let is_color = color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|digit| digit.is_ascii_hexdigit());
        let role = text(&item["accessRole"]);
        Self {
            calendar: NewCalendar {
                remote_id: text(&item["id"]),
                name,
                color: if is_color { color } else { COLOR.into() },
                visible: item["selected"] == true || item["primary"] == true,
                read_only: role != "owner" && role != "writer",
            },
            is_primary: item["primary"] == true,
            reminders: Defaults::read(&item["defaultReminders"]),
        }
    }
}

fn saved(item: &Value, change: &EventChange) -> Result<Pushed> {
    let event = &change.event;
    // Whether the event uses the reminder of its calendar was not asked, but it did not change it.
    let read = read_event(item, event.calendar_id, &Defaults::same(&event.reminders));
    Ok(read.map_or(Pushed::Conflict(None), Pushed::Saved))
}

/// Nobody has changed anything that matters, so the change can be sent again for the new version.
fn next_etag(etag: &mut String, item: &Value) -> Result<()> {
    let new = text(&item["etag"]);
    if new == *etag {
        return Err(Error::Provider("Google does not accept the version".into()));
    }
    *etag = new;
    Ok(())
}

/// Guests should learn of a change, but nobody gets mail about an event without any.
pub(super) fn updates(guests: &[&str]) -> &'static str {
    if guests.iter().any(|guests| !guests.trim().is_empty()) {
        "all"
    } else {
        "none"
    }
}

/// Writes the address of a link after its words, because the app shows descriptions as plain text.
fn with_addresses(html: &str) -> String {
    // Same length as the original, so that positions fit both.
    let lower = html.to_ascii_lowercase();
    let mut result = String::with_capacity(html.len());
    let mut done = 0;
    while let Some(start) = lower[done..].find("<a ").map(|at| done + at) {
        let Some(opened) = lower[start..].find('>').map(|at| start + at + 1) else {
            break;
        };
        let Some(end) = lower[opened..].find("</a>").map(|at| opened + at) else {
            break;
        };
        result.push_str(&html[done..end]);
        done = end;
        let address = lower[start..opened].find("href=").and_then(|at| {
            let value = &html[start + at + 5..opened - 1];
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            value[1..].split(quote).next()
        });
        if let Some(address) = address.filter(|address| !address.is_empty())
            && !html[opened..end].contains(address.trim_end_matches('/'))
        {
            result.push_str(&format!(" ({address})"));
        }
    }
    result.push_str(&html[done..]);
    result
}

/// Returns `None` for events that are deleted or not worth showing.
pub(super) fn read_event(
    item: &Value,
    calendar_id: i64,
    defaults: &Defaults,
) -> Option<RemoteEvent> {
    // Google lists the place of work of every day as an event.
    if item["status"] == "cancelled" || item["eventType"] == "workingLocation" {
        return None;
    }
    let (start, end) = (&item["start"], &item["end"]);
    let time = if let (Some(first), Some(after)) = (start["date"].as_str(), end["date"].as_str()) {
        // Google names the day after the last one.
        let day = NaiveDate::parse_from_str(after, "%Y-%m-%d").ok()?;
        let last = (day - Days::new(1)).format("%Y-%m-%d").to_string();
        EventTime::AllDay {
            end_date: last.max(first.to_owned()),
            start_date: first.to_owned(),
        }
    } else {
        let seconds = |value: &Value| {
            let time = DateTime::parse_from_rfc3339(value["dateTime"].as_str()?).ok()?;
            Some(time.timestamp())
        };
        let starts_at = seconds(start)?;
        EventTime::Timed {
            starts_at,
            ends_at: seconds(end).unwrap_or(starts_at).max(starts_at),
        }
    };
    let title = match text(&item["summary"]) {
        title if !title.is_empty() => title,
        _ if item["visibility"] == "private" => "Busy".into(),
        _ => "(no title)".into(),
    };
    let description = text(&item["description"]);
    let guests: Vec<_> = list(&item["attendees"])
        .filter(|guest| guest["resource"] != true)
        .map(|guest| text(&guest["email"]))
        .filter(|address| !address.is_empty())
        .collect();
    let own = &item["reminders"];
    let is_day = matches!(time, EventTime::AllDay { .. });
    let (series, planned) = series::place(item);
    Some(RemoteEvent {
        remote_id: text(&item["id"]),
        etag: text(&item["etag"]),
        event: Event {
            id: None,
            calendar_id,
            title,
            time,
            location: text(&item["location"]),
            // Google's own pages write simple HTML here.
            description: if description.contains("</") || description.contains("<br") {
                mime::plain_lines(&with_addresses(&description))
                    .trim()
                    .to_owned()
            } else {
                description
            },
            guests: guests.join(", "),
            reminders: if own["useDefault"] != true {
                minutes_of(&own["overrides"])
            } else if is_day {
                defaults.days.clone()
            } else {
                defaults.timed.clone()
            },
            series,
            repeat: String::new(),
        },
        planned,
    })
}

/// The reminders of events that have none of their own.
#[derive(Debug, Clone, Default)]
pub(super) struct Defaults {
    timed: Vec<i64>,
    days: Vec<i64>,
}

impl Defaults {
    /// Google does not tell what whole days have. Those of a calendar that reminds at all ring on
    /// their day.
    fn read(item: &Value) -> Self {
        let timed = minutes_of(item);
        let days = if timed.is_empty() { vec![] } else { vec![0] };
        Self { timed, days }
    }

    fn same(minutes: &[i64]) -> Self {
        Self {
            timed: minutes.to_vec(),
            days: minutes.to_vec(),
        }
    }
}

/// The app has nothing to do with reminders by mail.
fn minutes_of(found: &Value) -> Vec<i64> {
    let shown = list(found).filter(|reminder| reminder["method"] == "popup");
    reminders(shown.filter_map(|reminder| reminder["minutes"].as_i64()))
}

/// The fields that the user has changed. Everything else on the server stays as it is. `current` is
/// what the server has, if the guests or reminders are different.
pub(super) fn differences(
    base: Option<&Event>,
    event: &Event,
    current: &Value,
) -> Map<String, Value> {
    let mut body = Map::new();
    let differs = |same: fn(&Event, &Event) -> bool| base.is_none_or(|base| !same(base, event));
    if differs(|a, b| a.title == b.title) {
        body.insert("summary".into(), json!(event.title));
    }
    if differs(|a, b| a.location == b.location) {
        body.insert("location".into(), json!(event.location));
    }
    if differs(|a, b| a.description == b.description) {
        body.insert("description".into(), json!(event.description));
    }
    if differs(|a, b| a.time == b.time) {
        let (start, end) = match &event.time {
            EventTime::Timed { starts_at, ends_at } => (
                json!({ "dateTime": date_time(*starts_at), "date": null }),
                json!({ "dateTime": date_time(*ends_at), "date": null }),
            ),
            EventTime::AllDay {
                start_date,
                end_date,
            } => {
                let after = NaiveDate::parse_from_str(end_date, "%Y-%m-%d").map_or_else(
                    |_| end_date.clone(),
                    |day| (day + Days::new(1)).format("%Y-%m-%d").to_string(),
                );
                let day = |date: &str| json!({ "date": date, "dateTime": null, "timeZone": null });
                (day(start_date), day(&after))
            }
        };
        body.insert("start".into(), start);
        body.insert("end".into(), end);
    }
    if differs(|a, b| a.guests == b.guests) {
        let known: Vec<&Value> = list(&current["attendees"]).collect();
        let mut guests: Vec<Value> = known
            .iter()
            .filter(|guest| guest["resource"] == true)
            .map(|guest| (*guest).clone())
            .collect();
        for (name, address) in mime::split_addresses(&event.guests) {
            let same = |guest: &&&Value| text(&guest["email"]).eq_ignore_ascii_case(&address);
            guests.push(match known.iter().find(same) {
                Some(guest) => (*guest).clone(),
                None if name.is_empty() => json!({ "email": address }),
                None => json!({ "email": address, "displayName": name }),
            });
        }
        if base.is_some() || !guests.is_empty() {
            body.insert("attendees".into(), json!(guests));
        }
    }
    if differs(|a, b| a.reminders == b.reminders) {
        let shown = event
            .reminders
            .iter()
            .map(|minutes| json!({ "method": "popup", "minutes": minutes }));
        let by_mail = list(&current["reminders"]["overrides"])
            .filter(|reminder| reminder["method"] == "email")
            .cloned();
        let overrides: Vec<_> = by_mail.chain(shown).take(MOST_REMINDERS).collect();
        let reminders = json!({ "useDefault": false, "overrides": overrides });
        body.insert("reminders".into(), reminders);
    }
    body
}

pub(super) fn date_time(seconds: i64) -> String {
    let time = DateTime::<Utc>::UNIX_EPOCH + TimeDelta::seconds(seconds);
    time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Defaults {
        Defaults::read(&json!([{ "method": "popup", "minutes": 30 }]))
    }

    #[test]
    fn a_series_is_exported_with_its_exceptions() {
        let at = |day: u32, hour: u32| {
            json!({ "dateTime": format!("2026-03-{day:02}T{hour:02}:00:00+01:00"),
                    "timeZone": "Europe/Berlin" })
        };
        let items = [
            json!({ "id": "a", "iCalUID": "a@google.com", "summary": "Yoga", "start": at(2, 9),
                    "end": at(2, 10), "recurrence": ["RRULE:FREQ=DAILY;COUNT=4"],
                    "reminders": { "useDefault": true } }),
            json!({ "id": "a_1", "status": "cancelled", "recurringEventId": "a",
                    "originalStartTime": at(3, 9) }),
            json!({ "id": "a_2", "iCalUID": "a@google.com", "recurringEventId": "a",
                    "summary": "Late yoga", "originalStartTime": at(4, 9), "start": at(4, 11),
                    "end": at(4, 12) }),
        ];
        let text = export::file("Mia", components(&items, &defaults()).unwrap());
        assert_eq!(text.matches("UID:a@google.com").count(), 2);
        assert!(text.contains("EXDATE;TZID=Europe/Berlin:20260303T090000"));
        assert!(text.contains("TRIGGER:-PT30M"));
        let root = Component::parse(&text).unwrap();
        let found: Vec<_> = ics::occurrences(&root, 0, 4_000_000_000)
            .iter()
            .map(|one| ics::utc_text(one.start.seconds()))
            .collect();
        assert_eq!(found.len(), 3);
        for start in ["20260302T080000Z", "20260304T100000Z", "20260305T080000Z"] {
            assert!(found.iter().any(|one| one == start), "{found:?}");
        }
    }

    #[test]
    fn an_event_keeps_its_reminders_by_mail() {
        let item = json!({
            "id": "a", "etag": "\"1\"", "start": { "dateTime": "2026-03-01T10:00:00Z" },
            "end": { "dateTime": "2026-03-01T11:00:00Z" },
            "reminders": { "useDefault": false, "overrides": [
                { "method": "popup", "minutes": 60 }, { "method": "email", "minutes": 5 },
                { "method": "popup", "minutes": 10 },
            ] },
        });
        let base = read_event(&item, 7, &Defaults::default()).unwrap().event;
        assert_eq!(base.reminders, [10, 60]);
        let event = Event {
            reminders: vec![30],
            ..base.clone()
        };
        let body = differences(Some(&base), &event, &item);
        let expected = json!({ "useDefault": false, "overrides": [
            { "method": "email", "minutes": 5 }, { "method": "popup", "minutes": 30 },
        ] });
        assert_eq!(body["reminders"], expected);
    }

    #[test]
    fn whole_days_end_on_the_last_day_here_and_on_the_next_one_at_google() {
        let item = json!({
            "id": "a", "etag": "\"1\"", "summary": "Trip",
            "start": { "date": "2026-03-01" }, "end": { "date": "2026-03-04" },
            "reminders": { "useDefault": true },
        });
        let event = read_event(&item, 7, &defaults()).unwrap().event;
        let days = EventTime::AllDay {
            start_date: "2026-03-01".into(),
            end_date: "2026-03-03".into(),
        };
        assert_eq!((&event.time, event.reminders.as_slice()), (&days, &[0][..]));
        let body = differences(None, &event, &Value::Null);
        assert_eq!(body["end"]["date"], "2026-03-04");
    }

    #[test]
    fn links_in_a_description_keep_their_address() {
        for (html, text) in [
            (
                r#"<A class="x" HREF="https://example.com/a?b=1&amp;c=2">Приём</A> now"#,
                "Приём (https://example.com/a?b=1&amp;c=2) now",
            ),
            (
                r#"<a href='https://example.com/a'>https://example.com/a</a><br>"#,
                "<a href='https://example.com/a'>https://example.com/a</a><br>",
            ),
            ("<a name=x>Here</a>", "<a name=x>Here</a>"),
            ("<abbr>A</abbr> <a href=", "<abbr>A</abbr> <a href="),
        ] {
            let shown = |html: &str| mime::plain_lines(html).trim().to_owned();
            assert_eq!(shown(&with_addresses(html)), shown(text), "{html}");
        }
    }

    #[test]
    fn only_changed_fields_are_sent_and_known_guests_keep_their_answer() {
        let item = json!({
            "id": "a", "summary": "Lunch", "description": "<b>Menu</b><br>Soup",
            "start": { "dateTime": "2026-03-01T12:00:00+01:00", "timeZone": "Europe/Berlin" },
            "end": { "dateTime": "2026-03-01T13:00:00+01:00", "timeZone": "Europe/Berlin" },
            "attendees": [{ "email": "Anna@example.com", "responseStatus": "accepted" }],
        });
        let base = read_event(&item, 7, &Defaults::default()).unwrap().event;
        assert_eq!(base.description, "Menu\nSoup");
        assert!(differences(Some(&base), &base, &item).is_empty());
        let mut event = base.clone();
        event.guests = "anna@example.com, Ben <ben@example.com>".into();
        let body = differences(Some(&base), &event, &item);
        assert_eq!(body.len(), 1);
        assert_eq!(
            body["attendees"],
            json!([
                { "email": "Anna@example.com", "responseStatus": "accepted" },
                { "email": "ben@example.com", "displayName": "Ben" },
            ])
        );
        event = Event {
            time: EventTime::Timed {
                starts_at: 0,
                ends_at: 60,
            },
            ..base.clone()
        };
        let body = differences(Some(&base), &event, &Value::Null);
        assert_eq!(body["start"]["dateTime"], "1970-01-01T00:00:00Z");
        // The time zone stays, because it is not mentioned.
        assert!(!body["start"].as_object().unwrap().contains_key("timeZone"));
    }
}
