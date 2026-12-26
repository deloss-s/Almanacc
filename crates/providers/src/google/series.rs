//! Whole series. Google keeps the rules in a master event and works out the dates itself.

use almanacc_core::{Error, Result, model::Event, storage::SeriesChange};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    api::{Failure, Request, list, text},
    calendar::{Defaults, GoogleCalendar, components, date_time, differences, planned, updates},
};
use crate::{
    caldav::{
        ics::{self, Component, When},
        new_file,
    },
    series::{change_all, dates_before, device_zone, end_before, new_series, rest},
};

/// Marks a series with its last change, so that a repeated attempt does nothing twice.
const MARK: &str = "almanaccChange";

/// What a new series takes over from the one that it continues.
const KEPT: &[&str] = &[
    "summary",
    "description",
    "location",
    "attendees",
    "reminders",
    "colorId",
    "transparency",
    "visibility",
    "guestsCanInviteOthers",
    "guestsCanModify",
    "guestsCanSeeOtherGuests",
];

/// The value of the rule by which a master event repeats.
pub(super) fn repeat(item: &Value) -> String {
    let lines: Vec<_> = list(&item["recurrence"]).map(text).collect();
    let mut rules = lines.iter().filter_map(|line| line.strip_prefix("RRULE:"));
    rules.next().unwrap_or("").to_owned()
}

/// Time and rules of a component in the words of Google.
fn plan(root: &Component) -> Result<Map<String, Value>> {
    let event = root.children.iter().find(|child| child.name == "VEVENT");
    let event = event.ok_or(Error::NotFound)?;
    let mut body = Map::new();
    for (name, field) in [("DTSTART", "start"), ("DTEND", "end")] {
        let time = event.get(name).ok_or(Error::NotFound)?;
        let when = ics::Moment::read(root, time).ok_or(Error::NotFound)?.when();
        let value = match when {
            When::Day(day) => {
                json!({ "date": day.to_string(), "dateTime": null, "timeZone": null })
            }
            When::At(at) => json!({
                "dateTime": date_time(at),
                "date": null,
                "timeZone": time.param("TZID").unwrap_or_else(|| "UTC".into()),
            }),
        };
        body.insert(field.into(), value);
    }
    let lines: Vec<_> = event
        .lines()
        .iter()
        .filter(|line| {
            ["RRULE", "RDATE", "EXDATE", "EXRULE"]
                .iter()
                .any(|name| line.starts_with(name))
        })
        .collect();
    let lines = if lines.is_empty() {
        Value::Null
    } else {
        json!(lines)
    };
    body.insert("recurrence".into(), lines);
    Ok(body)
}

fn root_of(item: &Value) -> Result<Component> {
    let mut root = new_file("", "VEVENT");
    root.children = components(std::slice::from_ref(item), &Defaults::default())?;
    Ok(root)
}

impl GoogleCalendar {
    async fn master(&self, calendar: &str, id: &str) -> Result<Option<Value>> {
        match self
            .api
            .call(Request::get(self.event_url(calendar, id)))
            .await
        {
            Ok(item) if item["status"] == "cancelled" => Ok(None),
            Ok(item) => Ok(Some(item)),
            Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(None),
            Err(failure) => Err(failure.error),
        }
    }

    pub(super) async fn change_series(&self, change: &SeriesChange) -> Result<()> {
        let (before, event) = match (&change.before, &change.event) {
            (Some(before), event) => (before, event.as_ref()),
            (None, Some(event)) => {
                let root = new_series(&change.new_id, event, device_zone())?;
                let mut body = differences(None, event, &Value::Null);
                body.extend(plan(&root)?);
                return self.add_series(change, body, &event.guests).await;
            }
            (None, None) => return Ok(()),
        };
        let mut calendar = change.base_calendar.as_str();
        let mut item = self.master(calendar, &change.series).await?;
        if item.is_none() && calendar != change.calendar {
            // An earlier attempt may have moved it, but its answer was lost.
            calendar = &change.calendar;
            item = self.master(calendar, &change.series).await?;
        }
        let Some(mut item) = item else {
            return match event {
                Some(_) => Err(Error::Refused(
                    "it was deleted somewhere else in the meantime".into(),
                )),
                None => Ok(()),
            };
        };
        if item["extendedProperties"]["private"][MARK] == change.new_id {
            return Ok(());
        }
        let guests = [
            before.guests.as_str(),
            event.map_or("", |event| &event.guests),
        ];
        let mut root = root_of(&item)?;
        let when = When::from_key(&change.planned).filter(|_| change.following);
        let gone = match when {
            Some(when) => dates_before(&root, when)?,
            None => 0,
        };
        let mut body = match (when.filter(|_| gone > 0), event) {
            (Some(when), event) => {
                if let Some(event) = event {
                    self.add_rest(
                        change,
                        calendar,
                        (&item, &root),
                        (when, gone),
                        before,
                        event,
                    )
                    .await?;
                }
                end_before(&mut root, when)?;
                let mut body = plan(&root)?;
                body.retain(|name, _| name == "recurrence");
                body
            }
            (None, None) => {
                let url = self.event_url(calendar, &change.series);
                let request =
                    Request::new(Method::DELETE, url).query("sendUpdates", updates(&guests));
                return match self.api.call(request).await {
                    Ok(_)
                    | Err(Failure {
                        error: Error::NotFound,
                        ..
                    }) => Ok(()),
                    Err(failure) => Err(failure.error),
                };
            }
            (None, Some(event)) => {
                if calendar != change.calendar {
                    let url = format!("{}/move", self.event_url(calendar, &change.series));
                    let request = Request::new(Method::POST, url)
                        .query("destination", &change.calendar)
                        .query("sendUpdates", updates(&guests));
                    item = self.api.call(request).await?;
                    calendar = &change.calendar;
                }
                let old = plan(&root)?;
                change_all(&mut root, before, event, change.new_rule)?;
                let mut body = fields(&item, before, event);
                let new = plan(&root)?;
                // Google forgets the dates that were changed on their own when it gets another time.
                if new != old {
                    body.extend(new);
                }
                body
            }
        };
        body.insert(
            "extendedProperties".into(),
            json!({ "private": { MARK: change.new_id } }),
        );
        let etag = text(&item["etag"]);
        let request = Request::new(Method::PATCH, self.event_url(calendar, &change.series))
            .query("sendUpdates", updates(&guests))
            .if_match(&etag)
            .json(&Value::Object(body));
        match self.api.call(request).await {
            Ok(_) => Ok(()),
            Err(Failure { status: 412, .. }) => Err(Error::Provider(
                "somebody else is changing the same event".into(),
            )),
            Err(failure) => Err(failure.error),
        }
    }

    async fn add_series(
        &self,
        change: &SeriesChange,
        mut body: Map<String, Value>,
        guests: &str,
    ) -> Result<()> {
        body.insert("id".into(), json!(change.new_id));
        let request = Request::new(Method::POST, self.events_url(&change.calendar))
            .query("sendUpdates", updates(&[guests]))
            .json(&Value::Object(body));
        match self.api.call(request).await {
            // An earlier attempt did it, but its answer was lost.
            Ok(_) | Err(Failure { status: 409, .. }) => Ok(()),
            Err(failure) => Err(failure.error),
        }
    }

    async fn add_rest(
        &self,
        change: &SeriesChange,
        calendar: &str,
        (item, root): (&Value, &Component),
        (when, gone): (When, usize),
        before: &Event,
        event: &Event,
    ) -> Result<()> {
        let mut root = root.clone();
        // Google knows dates that were left out only as cancelled events.
        let mut left_out = ics::times(&root, &root.children[0], "EXDATE");
        for id in self.cancelled(calendar, &change.series, when).await? {
            if !left_out.contains(&id) {
                left_out.push(id);
            }
        }
        let mut series = root.children[0].clone();
        ics::set_times(&root, &mut series, "EXDATE", &left_out);
        root.children[0] = series;
        let rest = rest(
            &root,
            &change.new_id,
            when,
            gone,
            (before, event),
            change.new_rule,
        )?;
        let mut body = Map::new();
        for name in KEPT {
            if !item[*name].is_null() {
                body.insert((*name).into(), item[*name].clone());
            }
        }
        body.extend(fields(item, before, event));
        body.extend(plan(&rest)?);
        self.add_series(change, body, &event.guests).await
    }

    async fn cancelled(&self, calendar: &str, series: &str, from: When) -> Result<Vec<When>> {
        let mut found = Vec::new();
        let mut page = String::new();
        loop {
            let url = format!("{}/instances", self.event_url(calendar, series));
            let mut request = Request::get(url)
                .query("maxResults", 2500)
                .query("showDeleted", true)
                .query("timeMin", date_time(from.seconds() - 86_400));
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            let gone = list(&answer["items"]).filter(|item| item["status"] == "cancelled");
            found.extend(gone.filter_map(|item| planned(&item["originalStartTime"])));
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok(found);
            }
        }
    }
}

/// What the user has changed, except the time.
fn fields(item: &Value, before: &Event, after: &Event) -> Map<String, Value> {
    let same_time = Event {
        time: before.time.clone(),
        ..after.clone()
    };
    differences(Some(before), &same_time, item)
}

/// The series of an occurrence and when that was planned.
pub(super) fn place(item: &Value) -> (Option<String>, Option<String>) {
    let series = Some(text(&item["recurringEventId"])).filter(|id| !id.is_empty());
    let when = planned(&item["originalStartTime"]).map(When::key);
    (series.clone(), when.filter(|_| series.is_some()))
}

#[cfg(test)]
mod tests {
    use almanacc_core::model::EventTime;

    use super::{super::calendar::read_event, *};

    #[test]
    fn a_plan_names_the_zone_and_the_rules() {
        let item = json!({
            "id": "s", "summary": "Course",
            "start": { "dateTime": "2026-03-16T12:00:00+01:00", "timeZone": "Europe/Berlin" },
            "end": { "dateTime": "2026-03-16T13:00:00+01:00", "timeZone": "Europe/Berlin" },
            "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO"],
        });
        let mut root = root_of(&item).unwrap();
        let body = plan(&root).unwrap();
        assert_eq!(body["start"]["dateTime"], "2026-03-16T11:00:00Z");
        assert_eq!(body["start"]["timeZone"], "Europe/Berlin");
        assert_eq!(body["recurrence"], item["recurrence"]);

        let before = Event {
            repeat: repeat(&item),
            ..read_event(&item, 1, &Defaults::default()).unwrap().event
        };
        let after = Event {
            time: EventTime::AllDay {
                start_date: "2026-03-17".into(),
                end_date: "2026-03-17".into(),
            },
            repeat: "FREQ=WEEKLY;BYDAY=TU".into(),
            ..before.clone()
        };
        change_all(&mut root, &before, &after, false).unwrap();
        let body = plan(&root).unwrap();
        assert_eq!(body["start"]["date"], "2026-03-17");
        assert_eq!(body["end"]["date"], "2026-03-18");
        assert_eq!(body["recurrence"], json!(["RRULE:FREQ=WEEKLY;BYDAY=TU"]));
        assert!(fields(&item, &before, &after).is_empty());
    }
}
