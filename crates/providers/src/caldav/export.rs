//! A whole calendar as one iCalendar file.

use std::collections::BTreeMap;

use almanacc_core::{Result, model::Event};
use chrono::{DateTime, Datelike, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;

use super::{
    events::{KIND, edit},
    ics::Component,
    new_file,
};

/// How many years a described time zone reaches beyond today.
const YEARS_AHEAD: i32 = 10;

/// An event of any provider as a component.
pub fn component(uid: &str, event: &Event) -> Result<Component> {
    let mut root = new_file(uid, KIND);
    edit(&mut root, None, None, event)?;
    Ok(root.children.remove(0))
}

/// Puts events and their time zones into one file. A zone that no part describes is added.
pub fn file(name: &str, parts: impl IntoIterator<Item = Component>) -> String {
    let mut root = Component::new("VCALENDAR");
    root.add("VERSION", "", "2.0");
    root.add("PRODID", "", "-//Almanacc//EN");
    root.set_text("X-WR-CALNAME", name);
    let mut zones: BTreeMap<String, Component> = BTreeMap::new();
    let mut events = Vec::new();
    for part in parts {
        match part.name.as_str() {
            "VTIMEZONE" => {
                zones.entry(part.text("TZID")).or_insert(part);
            }
            KIND => events.push(part),
            _ => {}
        }
    }
    let mut first_years: BTreeMap<String, i32> = BTreeMap::new();
    for event in &events {
        for name in ["DTSTART", "DTEND", "RECURRENCE-ID", "EXDATE", "RDATE"] {
            for property in event.all(name) {
                let Some(zone) = property.param("TZID") else {
                    continue;
                };
                let year = property.value.get(..4).and_then(|year| year.parse().ok());
                let first = first_years.entry(zone).or_insert(i32::MAX);
                *first = year.unwrap_or(i32::MAX).min(*first);
            }
        }
    }
    for (name, year) in first_years {
        if !zones.contains_key(&name)
            && let Ok(zone) = name.parse::<Tz>()
        {
            zones.insert(name, describe(zone, year));
        }
    }
    root.children = zones.into_values().chain(events).collect();
    root.write()
}

/// Adds a description of each official time zone in which an event of the file begins.
pub fn describe_zones(root: &mut Component) {
    let mut wanted: BTreeMap<String, i32> = BTreeMap::new();
    for start in root
        .children
        .iter()
        .filter_map(|child| child.get("DTSTART"))
    {
        if let Some(zone) = start.param("TZID") {
            let year = start.value.get(..4).and_then(|year| year.parse().ok());
            let first = wanted.entry(zone).or_insert(i32::MAX);
            *first = year.unwrap_or(i32::MAX).min(*first);
        }
    }
    for (name, year) in wanted {
        let is_there = |child: &Component| {
            child.name == "VTIMEZONE" && child.get("TZID").is_some_and(|id| id.value == name)
        };
        if !root.children.iter().any(is_there)
            && let Ok(zone) = name.parse::<Tz>()
        {
            root.children.insert(0, describe(zone, year));
        }
    }
}

/// Lists every change of the clock from the year before `first` on.
fn describe(zone: Tz, first: i32) -> Component {
    let last = Utc::now().year() + YEARS_AHEAD;
    let start = |year| {
        Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0)
            .single()
            .map_or(0, |time| time.timestamp())
    };
    let offset = |at: i64| {
        let local = zone.offset_from_utc_datetime(&naive(at));
        i64::from(local.fix().local_minus_utc())
    };
    let mut found = Component::new("VTIMEZONE");
    found.add("TZID", "", zone.name());
    // Nobody plans in years before this, and broken dates must not take forever.
    let mut day = start(first.clamp(1900, last) - 1);
    let mut before = offset(day);
    found
        .children
        .push(observance(day, before, before, before, i64::MAX));
    let mut winter = before;
    while day < start(last + 1) {
        let next = day + 86_400;
        let after = offset(next);
        if after != before {
            let (mut low, mut high) = (day, next);
            while high - low > 1 {
                let middle = low + (high - low) / 2;
                if offset(middle) == before {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            winter = winter.min(before).min(after);
            found
                .children
                .push(observance(high, before, after, winter, before));
            before = after;
        }
        day = next;
    }
    found
}

/// The clock goes from one offset to another at a moment. The times in it are local ones.
fn observance(at: i64, from: i64, to: i64, winter: i64, before: i64) -> Component {
    let is_summer = to > winter && to > before;
    let mut found = Component::new(if is_summer { "DAYLIGHT" } else { "STANDARD" });
    let start = naive(at + from).format("%Y%m%dT%H%M%S").to_string();
    found.add("DTSTART", "", &start);
    found.add("TZOFFSETFROM", "", &offset_text(from));
    found.add("TZOFFSETTO", "", &offset_text(to));
    found
}

fn offset_text(seconds: i64) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let seconds = seconds.abs();
    let text = format!("{sign}{:02}{:02}", seconds / 3600, seconds / 60 % 60);
    match seconds % 60 {
        0 => text,
        rest => format!("{text}{rest:02}"),
    }
}

fn naive(at: i64) -> NaiveDateTime {
    DateTime::from_timestamp(at, 0)
        .unwrap_or_default()
        .naive_utc()
}

#[cfg(test)]
mod tests {
    use super::{
        super::ics::{occurrences, utc_text},
        *,
    };

    #[test]
    fn a_file_describes_its_time_zones() {
        let mut event = Component::new(KIND);
        event.add("UID", "", "a");
        event.add("DTSTART", ";TZID=Europe/Berlin", "20260301T120000");
        event.add("DTEND", ";TZID=Europe/Berlin", "20260301T130000");
        event.add("RRULE", "", "FREQ=MONTHLY;COUNT=9");
        let mut foreign = Component::new("VTIMEZONE");
        foreign.add("TZID", "", "Mine");
        let task = Component::new("VTODO");
        let text = file("Trips, 2026", [foreign.clone(), event, foreign, task]);
        assert!(text.contains("X-WR-CALNAME:Trips\\, 2026\r\n"));
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 2);
        assert!(!text.contains("VTODO"));
        assert!(text.contains(
            "BEGIN:DAYLIGHT\r\nDTSTART:20260329T020000\r\nTZOFFSETFROM:+0100\r\n\
             TZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nDTSTART:20261025T030000\r\n\
             TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n"
        ));

        // The description alone leads to the same times, without any knowledge of the zone.
        let text = text.replace("Europe/Berlin", "Somewhere");
        let root = Component::parse(&text).unwrap();
        let starts: Vec<_> = occurrences(&root, 0, 4_000_000_000)
            .iter()
            .map(|occurrence| utc_text(occurrence.start.seconds()))
            .collect();
        assert_eq!(starts[0], "20260301T110000Z");
        assert_eq!(starts[1], "20260401T100000Z");
        assert_eq!(starts[8], "20261101T110000Z");
    }
}
