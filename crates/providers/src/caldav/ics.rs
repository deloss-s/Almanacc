//! iCalendar (RFC 5545): just enough to read events and tasks, and to change single properties
//! while everything else in the file stays as it is.

use std::{
    collections::HashMap,
    fmt::Write,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use chrono::{
    DateTime, Local, MappedLocalTime, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeDelta,
    TimeZone, Utc,
};
use rrule::{RRule, RRuleSet, Tz, Unvalidated};

/// No event is shown more often than this.
const MOST_OCCURRENCES: u16 = 5000;

/// A component such as `VEVENT` with its properties, unfolded and otherwise untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    lines: Vec<String>,
    pub children: Vec<Component>,
}

/// The parts of a property. `params` begins with a semicolon if there are any.
#[derive(Debug, Clone, Copy)]
pub struct Property<'a> {
    pub params: &'a str,
    pub value: &'a str,
}

impl Component {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            lines: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn lines_mut(&mut self) -> &mut Vec<String> {
        &mut self.lines
    }

    /// Reads the first calendar or vCard in `text`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.replace("\r\n", "\n");
        let text = text.replace("\n ", "").replace("\n\t", "");
        let mut open: Vec<Self> = Vec::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (name, property) = split(line);
            if name.eq_ignore_ascii_case("BEGIN") {
                open.push(Self::new(&property.value.trim().to_uppercase()));
            } else if name.eq_ignore_ascii_case("END") {
                let done = open.pop()?;
                match open.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => {
                        return Some(done)
                            .filter(|done| ["VCALENDAR", "VCARD"].contains(&done.name.as_str()));
                    }
                }
            } else {
                open.last_mut()?.lines.push(line.to_owned());
            }
        }
        None
    }

    pub fn write(&self) -> String {
        let mut text = String::new();
        self.write_to(&mut text);
        text
    }

    fn write_to(&self, text: &mut String) {
        let _ = write!(text, "BEGIN:{}\r\n", self.name);
        for line in &self.lines {
            // No line may be longer than 75 bytes, and the space at its beginning counts.
            let mut room = 75;
            for letter in line.chars() {
                if letter.len_utf8() > room {
                    text.push_str("\r\n ");
                    room = 74;
                }
                room -= letter.len_utf8();
                text.push(letter);
            }
            text.push_str("\r\n");
        }
        for child in &self.children {
            child.write_to(text);
        }
        let _ = write!(text, "END:{}\r\n", self.name);
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = Property<'a>> {
        self.lines.iter().filter_map(move |line| {
            let (found, property) = split(line);
            found.eq_ignore_ascii_case(name).then_some(property)
        })
    }

    pub fn get(&self, name: &str) -> Option<Property<'_>> {
        self.lines.iter().find_map(|line| {
            let (found, property) = split(line);
            found.eq_ignore_ascii_case(name).then_some(property)
        })
    }

    pub fn text(&self, name: &str) -> String {
        self.get(name)
            .map_or_else(String::new, |property| unescape(property.value))
    }

    pub fn remove(&mut self, name: &str) {
        self.retain(name, |_| false);
    }

    /// Keeps only those properties called `name` for which `keep` is true.
    pub fn retain(&mut self, name: &str, keep: impl Fn(Property<'_>) -> bool) {
        self.lines.retain(|line| {
            let (found, property) = split(line);
            !found.eq_ignore_ascii_case(name) || keep(property)
        });
    }

    /// Adds a finished line such as `RRULE:FREQ=DAILY`.
    pub fn add_line(&mut self, line: &str) {
        self.lines.push(line.replace(['\r', '\n'], ""));
    }

    pub fn add(&mut self, name: &str, params: &str, value: &str) {
        self.lines.push(format!("{name}{params}:{value}"));
    }

    pub fn set(&mut self, name: &str, params: &str, value: &str) {
        self.remove(name);
        self.add(name, params, value);
    }

    /// An empty text removes the property.
    pub fn set_text(&mut self, name: &str, text: &str) {
        self.remove(name);
        if !text.is_empty() {
            self.add(name, "", &escape(text));
        }
    }
}

pub(super) fn split(line: &str) -> (&str, Property<'_>) {
    let mut quoted = false;
    let mut name = None;
    for (at, byte) in line.bytes().enumerate() {
        match byte {
            b'"' => quoted = !quoted,
            b';' if !quoted && name.is_none() => name = Some(at),
            b':' if !quoted => {
                let end = name.unwrap_or(at);
                let property = Property {
                    params: &line[end..at],
                    value: &line[at + 1..],
                };
                return (&line[..end], property);
            }
            _ => {}
        }
    }
    let nothing = Property {
        params: "",
        value: "",
    };
    (line, nothing)
}

impl Property<'_> {
    pub fn param(&self, name: &str) -> Option<String> {
        let mut quoted = false;
        self.params
            .split(|letter| {
                quoted ^= letter == '"';
                letter == ';' && !quoted
            })
            .filter_map(|param| param.split_once('='))
            .find(|(found, _)| found.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim_matches('"').to_owned())
    }
}

pub(super) fn escape(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace(['\n', '\r'], "\\n")
}

pub(super) fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('n' | 'N') => result.push('\n'),
                Some(other) => result.push(other),
                None => {}
            },
            other => result.push(other),
        }
    }
    result
}

/// A day, or an exact moment in seconds since the Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum When {
    Day(NaiveDate),
    At(i64),
}

impl When {
    /// The name of an occurrence that began at this time originally.
    pub fn key(self) -> String {
        match self {
            Self::Day(day) => day.format("%Y%m%d").to_string(),
            Self::At(at) => utc_text(at),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        if key.len() == 8 {
            return NaiveDate::parse_from_str(key, "%Y%m%d").ok().map(Self::Day);
        }
        let time = NaiveDateTime::parse_from_str(key, "%Y%m%dT%H%M%SZ").ok()?;
        Some(Self::At(time.and_utc().timestamp()))
    }

    /// Roughly when it is, for comparisons with a period.
    pub fn seconds(self) -> i64 {
        match self {
            Self::Day(day) => day.and_time(NaiveTime::MIN).and_utc().timestamp(),
            Self::At(at) => at,
        }
    }

    fn plus(self, seconds: i64) -> Self {
        match self {
            Self::Day(day) => Self::Day(day + TimeDelta::days(seconds / 86_400)),
            Self::At(at) => Self::At(at + seconds),
        }
    }
}

pub fn utc_text(at: i64) -> String {
    naive(at).format("%Y%m%dT%H%M%SZ").to_string()
}

fn naive(at: i64) -> NaiveDateTime {
    DateTime::<Utc>::UNIX_EPOCH.naive_utc() + TimeDelta::seconds(at)
}

/// From which local time on which offset in seconds applies.
type Changes = Vec<(NaiveDateTime, i64)>;

static KNOWN_ZONES: LazyLock<Mutex<HashMap<String, Arc<Changes>>>> = LazyLock::new(Mutex::default);

/// Reads a `VTIMEZONE`.
fn changes(zone: &Component) -> Changes {
    let mut changes = Vec::new();
    for part in &zone.children {
        let start = part.get("DTSTART").and_then(|p| local(p.value));
        let offset = part.get("TZOFFSETTO").and_then(|p| offset(p.value));
        if let (Some(start), Some(offset)) = (start, offset) {
            let end = start.max(naive(0)) + TimeDelta::days(366 * 80);
            let rule = Rule::read(part, &Zone::Utc);
            let times = rule.times(start, naive(0) - TimeDelta::days(366), end);
            changes.push((start, offset));
            changes.extend(times.into_iter().map(|time| (time, offset)));
        }
    }
    changes.sort_unstable();
    changes
}

/// How the wall clock of a property relates to the time of the world.
#[derive(Debug, Clone)]
enum Zone {
    Utc,
    /// The clock of whoever looks at it.
    Floating,
    Named(chrono_tz::Tz),
    /// Described in the file.
    Own(Arc<Changes>),
}

impl Zone {
    fn find(root: &Component, id: &str) -> Self {
        // Some programs put their own name before that of the zone.
        let parts: Vec<_> = id.trim_matches('/').split('/').collect();
        for skipped in 0..parts.len() {
            if let Ok(zone) = parts[skipped..].join("/").parse() {
                return Self::Named(zone);
            }
        }
        let described = root.children.iter().find(|child| {
            child.name == "VTIMEZONE" && child.get("TZID").is_some_and(|found| found.value == id)
        });
        let Some(described) = described else {
            return Self::Floating;
        };
        // Working this out takes a while, and most events of a calendar use the same zone.
        let mut known = KNOWN_ZONES.lock().unwrap_or_else(PoisonError::into_inner);
        let changes = known
            .entry(described.write())
            .or_insert_with(|| Arc::new(changes(described)));
        if changes.is_empty() {
            Self::Floating
        } else {
            Self::Own(Arc::clone(changes))
        }
    }

    fn to_utc(&self, local: NaiveDateTime) -> i64 {
        fn resolve<Z: TimeZone>(zone: &Z, local: NaiveDateTime) -> i64 {
            match zone.from_local_datetime(&local) {
                MappedLocalTime::Single(time) | MappedLocalTime::Ambiguous(time, _) => {
                    time.timestamp()
                }
                // The clock jumps over this time. The offset from before the jump applies.
                MappedLocalTime::None => {
                    let before = local - TimeDelta::hours(3);
                    let offset = zone
                        .offset_from_local_datetime(&before)
                        .earliest()
                        .map_or(0, |offset| offset.fix().local_minus_utc());
                    local.and_utc().timestamp() - i64::from(offset)
                }
            }
        }
        match self {
            Self::Utc => local.and_utc().timestamp(),
            Self::Floating => resolve(&Local, local),
            Self::Named(zone) => resolve(zone, local),
            Self::Own(changes) => {
                let after = changes.partition_point(|(from, _)| *from <= local);
                local.and_utc().timestamp() - changes[after.saturating_sub(1)].1
            }
        }
    }

    fn to_local(&self, at: i64) -> NaiveDateTime {
        let time = naive(at);
        match self {
            Self::Utc => time,
            Self::Floating => Local.from_utc_datetime(&time).naive_local(),
            Self::Named(zone) => zone.from_utc_datetime(&time).naive_local(),
            Self::Own(changes) => {
                let offset = changes
                    .iter()
                    .rev()
                    .find(|(from, offset)| time + TimeDelta::seconds(*offset) >= *from)
                    .unwrap_or(&changes[0])
                    .1;
                time + TimeDelta::seconds(offset)
            }
        }
    }
}

fn local(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()
}

/// An offset such as `+0130` in seconds.
fn offset(value: &str) -> Option<i64> {
    let digits = value.trim_start_matches(['+', '-']);
    let part = |at: usize| digits.get(at..at + 2)?.parse::<i64>().ok();
    let seconds = part(0)? * 3600 + part(2)? * 60 + part(4).unwrap_or(0);
    Some(if value.starts_with('-') {
        -seconds
    } else {
        seconds
    })
}

/// A duration such as `-PT1H30M` in seconds.
pub fn duration(value: &str) -> Option<i64> {
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, value.trim_start_matches('+')),
    };
    let mut total = 0;
    let mut number = String::new();
    for letter in rest.strip_prefix('P')?.chars() {
        let unit = match letter {
            '0'..='9' => {
                number.push(letter);
                continue;
            }
            'T' => continue,
            'W' => 7 * 86_400,
            'D' => 86_400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        total += number.parse::<i64>().ok()? * unit;
        number.clear();
    }
    Some(sign * total)
}

/// A time as it is written, with the zone that it is written in.
#[derive(Debug, Clone)]
pub struct Moment {
    zone: Option<Zone>,
    /// Begins the day if there is no zone.
    local: NaiveDateTime,
}

impl Moment {
    pub fn read(root: &Component, property: Property<'_>) -> Option<Self> {
        Self::read_value(root, property, property.value)
    }

    fn read_value(root: &Component, property: Property<'_>, value: &str) -> Option<Self> {
        let value = value.trim();
        if value.len() == 8 {
            let day = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
            return Some(Self {
                zone: None,
                local: day.and_time(NaiveTime::MIN),
            });
        }
        let zone = if value.ends_with('Z') {
            Zone::Utc
        } else {
            property
                .param("TZID")
                .map_or(Zone::Floating, |id| Zone::find(root, &id))
        };
        Some(Self {
            zone: Some(zone),
            local: local(value)?,
        })
    }

    pub fn when(&self) -> When {
        match &self.zone {
            None => When::Day(self.local.date()),
            Some(zone) => When::At(zone.to_utc(self.local)),
        }
    }

    /// The zone, or for one without an official name another whose clocks show the same during the
    /// years after this moment.
    fn official(&self) -> Option<chrono_tz::Tz> {
        let zone = match self.zone.as_ref()? {
            Zone::Utc => return Some(chrono_tz::UTC),
            Zone::Named(zone) => return Some(*zone),
            zone => zone,
        };
        let start = zone.to_utc(self.local);
        let samples: Vec<_> = (0..150)
            .map(|step| start + step * 7 * 86_400)
            .map(|at| (naive(at), zone.to_local(at)))
            .collect();
        let same = |zone: &&chrono_tz::Tz| {
            samples
                .iter()
                .all(|(at, local)| zone.from_utc_datetime(at).naive_local() == *local)
        };
        // Better known names first.
        ["Europe/", "America/", "Asia/", "Australia/", ""]
            .into_iter()
            .find_map(|region| {
                let zones = chrono_tz::TZ_VARIANTS.iter();
                zones
                    .filter(|zone| zone.name().starts_with(region))
                    .find(same)
                    .copied()
            })
    }

    /// The day on the clock of this device.
    pub fn day(&self) -> NaiveDate {
        match self.when() {
            When::Day(day) => day,
            When::At(at) => Zone::Floating.to_local(at).date(),
        }
    }

    /// The time on the clock of this device, unless it is a whole day.
    pub fn clock(&self) -> Option<NaiveTime> {
        match self.when() {
            When::Day(_) => None,
            When::At(at) => Some(Zone::Floating.to_local(at).time()),
        }
    }

    /// `when` on the clock of this moment.
    fn local_of(&self, when: When) -> NaiveDateTime {
        match (when, &self.zone) {
            (When::Day(day), _) => day.and_time(NaiveTime::MIN),
            (When::At(at), Some(zone)) => zone.to_local(at),
            (When::At(at), None) => naive(at),
        }
    }

    fn at_local(&self, local: NaiveDateTime) -> Self {
        Self {
            zone: self.zone.clone(),
            local,
        }
    }

    /// Writes `when` in the way in which this moment is written, if that is possible. `property` is
    /// where this moment comes from.
    fn write(&self, when: When, property: Property<'_>) -> (String, String) {
        match (when, &self.zone) {
            (When::Day(day), _) => (";VALUE=DATE".into(), day.format("%Y%m%d").to_string()),
            (When::At(at), None | Some(Zone::Utc)) => (String::new(), utc_text(at)),
            (When::At(at), Some(zone)) => (
                property.params.to_owned(),
                zone.to_local(at).format("%Y%m%dT%H%M%S").to_string(),
            ),
        }
    }
}

/// How a component repeats, on its own clock.
struct Rule {
    rules: Vec<String>,
    dates: Vec<NaiveDateTime>,
}

impl Rule {
    /// `zone` is that of the component's beginning.
    fn read(component: &Component, zone: &Zone) -> Self {
        let rules = component.all("RRULE").map(|property| {
            let parts = property.value.to_uppercase();
            let parts = parts.split(';').map(|part| match part.split_once('=') {
                // The library knows only one way to write this.
                Some(("UNTIL", until)) => match (until.len(), local(until)) {
                    (16, Some(time)) => {
                        let time = zone.to_local(time.and_utc().timestamp());
                        format!("UNTIL={}", time.format("%Y%m%dT%H%M%SZ"))
                    }
                    (_, Some(_)) => format!("UNTIL={until}Z"),
                    _ => format!("UNTIL={until}T235959Z"),
                },
                _ => part.to_owned(),
            });
            parts.collect::<Vec<_>>().join(";")
        });
        Self {
            rules: rules.collect(),
            dates: Vec::new(),
        }
    }

    /// All times between `from` and `to` at which something repeats that began at `start`.
    fn times(
        &self,
        start: NaiveDateTime,
        from: NaiveDateTime,
        to: NaiveDateTime,
    ) -> Vec<NaiveDateTime> {
        let zoned = |time: NaiveDateTime| time.and_utc().with_timezone(&Tz::UTC);
        let mut times: Vec<_> = std::iter::once(start)
            .chain(self.dates.iter().copied())
            .filter(|time| (from..=to).contains(time))
            .collect();
        for rule in &self.rules {
            // A rule that nobody understands leaves at least the first time.
            let Ok(rule) = rule.parse::<RRule<Unvalidated>>() else {
                continue;
            };
            let Ok(rule) = rule.validate(zoned(start)) else {
                continue;
            };
            let set = RRuleSet::new(zoned(start))
                .rrule(rule)
                .after(zoned(from))
                .before(zoned(to));
            let found = set.all(MOST_OCCURRENCES).dates;
            times.extend(found.into_iter().map(|time| time.naive_utc()));
        }
        times.sort_unstable();
        times.dedup();
        times
    }
}

/// One appearance of an event.
#[derive(Debug, Clone, Copy)]
pub struct Occurrence<'a> {
    /// Set for a part of a series: when it was planned to begin.
    pub planned: Option<When>,
    pub start: When,
    /// The first day after it, if it lasts whole days.
    pub end: When,
    pub component: &'a Component,
}

pub fn is_series(component: &Component) -> bool {
    component.get("RRULE").is_some() || component.get("RDATE").is_some()
}

fn master<'a>(root: &'a Component, kind: &str) -> Option<&'a Component> {
    root.children
        .iter()
        .find(|child| child.name == kind && child.get("RECURRENCE-ID").is_none())
}

fn planned(root: &Component, component: &Component) -> Option<When> {
    Moment::read(root, component.get("RECURRENCE-ID")?).map(|moment| moment.when())
}

/// An event as it stands in the file. For a series that is the first time.
pub fn written<'a>(root: &Component, component: &'a Component) -> Option<Occurrence<'a>> {
    let start = Moment::read(root, component.get("DTSTART")?)?.when();
    Some(Occurrence {
        planned: planned(root, component),
        start,
        end: start.plus(length(root, component, start)),
        component,
    })
}

/// All times in properties such as `EXDATE`.
pub fn times(root: &Component, component: &Component, name: &str) -> Vec<When> {
    let mut list = Vec::new();
    for property in component.all(name) {
        for value in property.value.split(',') {
            // Of a period only the beginning counts.
            let value = value.split('/').next().unwrap_or(value);
            list.extend(Moment::read_value(root, property, value).map(|m| m.when()));
        }
    }
    list
}

/// The official name of the time zone in which an event begins.
pub fn zone_of(root: &Component, component: &Component) -> Option<chrono_tz::Tz> {
    Moment::read(root, component.get("DTSTART")?)?.official()
}

fn length(root: &Component, component: &Component, start: When) -> i64 {
    let end = component
        .get("DTEND")
        .and_then(|end| Moment::read(root, end))
        .map(|end| end.when().seconds() - start.seconds())
        .or_else(|| duration(component.get("DURATION")?.value));
    match start {
        When::Day(_) => end.unwrap_or(0).max(86_400),
        When::At(_) => end.unwrap_or(0).max(0),
    }
}

/// The events in a file that touch the period. Changed parts of a series are always included.
pub fn occurrences(root: &Component, from: i64, to: i64) -> Vec<Occurrence<'_>> {
    let mut found = Vec::new();
    for component in &root.children {
        if component.name == "VEVENT"
            && let Some(planned) = planned(root, component)
            && let Some(start) = component.get("DTSTART")
            && let Some(start) = Moment::read(root, start)
        {
            let start = start.when();
            found.push(Occurrence {
                planned: Some(planned),
                start,
                end: start.plus(length(root, component, start)),
                component,
            });
        }
    }
    let Some(component) = master(root, "VEVENT") else {
        return found;
    };
    let Some(first) = component.get("DTSTART").and_then(|p| Moment::read(root, p)) else {
        return found;
    };
    let length = length(root, component, first.when());
    if !is_series(component) {
        let start = first.when();
        if start.seconds() <= to && start.seconds() + length >= from {
            found.push(Occurrence {
                planned: None,
                start,
                end: start.plus(length),
                component,
            });
        }
        return found;
    }
    let zone = first.zone.clone().unwrap_or(Zone::Utc);
    let mut rule = Rule::read(component, &zone);
    let list = |name: &str| times(root, component, name);
    rule.dates = list("RDATE")
        .into_iter()
        .map(|when| first.local_of(when))
        .collect();
    let mut left_out = list("EXDATE");
    left_out.extend(found.iter().filter_map(|occurrence| occurrence.planned));
    let day = TimeDelta::days(1);
    let times = rule.times(first.local, naive(from - length) - day, naive(to) + day);
    for time in times {
        let start = first.at_local(time).when();
        if !left_out.contains(&start) && start.seconds() <= to && start.seconds() + length >= from {
            found.push(Occurrence {
                planned: Some(start),
                start,
                end: start.plus(length),
                component,
            });
        }
    }
    found
}

/// The first time that the rule of a component names. Its own beginning need not fit the rule.
pub fn first_by_rule(root: &Component, component: &Component) -> Option<When> {
    let first = Moment::read(root, component.get("DTSTART")?)?;
    let rule = Rule::read(component, first.zone.as_ref().unwrap_or(&Zone::Utc));
    let start = first.local.and_utc().with_timezone(&Tz::UTC);
    let rule = rule.rules.first()?.parse::<RRule<Unvalidated>>().ok()?;
    let set = RRuleSet::new(start).rrule(rule.validate(start).ok()?);
    let found = set.all(1).dates.into_iter().next()?;
    Some(first.at_local(found.naive_utc()).when())
}

/// How many times the rules of a series name before `when`.
pub fn count_before(root: &Component, component: &Component, when: When) -> usize {
    let start = component.get("DTSTART").and_then(|p| Moment::read(root, p));
    let Some(first) = start else { return 0 };
    let rule = Rule::read(component, first.zone.as_ref().unwrap_or(&Zone::Utc));
    let until = first.local_of(when) - TimeDelta::seconds(1);
    rule.times(first.local, first.local, until).len()
}

/// Whether a series has a date at `when`.
pub fn has_date(root: &Component, component: &Component, when: When) -> bool {
    let mut file = Component::new("VCALENDAR");
    let zones = root.children.iter();
    file.children = zones.filter(|c| c.name == "VTIMEZONE").cloned().collect();
    file.children.push(component.clone());
    occurrence(&file, Some(when)).is_some()
}

/// Writes properties such as `EXDATE` like the beginning of the component.
pub fn set_times(root: &Component, component: &mut Component, name: &str, times: &[When]) {
    component.remove(name);
    for when in times {
        let (params, value) = written_like(root, component.get("DTSTART"), *when);
        component.add(name, &params, &value);
    }
}

/// A moment on the clocks of a time zone, and back.
pub fn local_time(at: i64, zone: chrono_tz::Tz) -> NaiveDateTime {
    Zone::Named(zone).to_local(at)
}

pub fn utc_time(local: NaiveDateTime, zone: chrono_tz::Tz) -> i64 {
    Zone::Named(zone).to_utc(local)
}

/// Finds one event: a part of a series, or the only one.
pub fn occurrence(root: &Component, wanted: Option<When>) -> Option<Occurrence<'_>> {
    let (from, to) = match wanted {
        Some(when) => (when.seconds() - 1, when.seconds() + 1),
        None => (i64::MIN / 4096, i64::MAX / 4096),
    };
    if wanted.is_none() && is_series(master(root, "VEVENT")?) {
        return None;
    }
    occurrences(root, from, to)
        .into_iter()
        .find(|occurrence| occurrence.planned == wanted)
}

/// The component to change for an event. A part of a series gets its own one.
pub fn component_of(root: &mut Component, wanted: Option<When>) -> Option<usize> {
    let position = |root: &Component| {
        root.children
            .iter()
            .position(|child| child.name == "VEVENT" && planned(root, child) == wanted)
    };
    if let Some(index) = position(root) {
        return Some(index);
    }
    let found = occurrence(root, wanted)?;
    let (start, end) = (found.start, found.end);
    let mut part = found.component.clone();
    for name in ["RRULE", "RDATE", "EXDATE", "EXRULE"] {
        part.remove(name);
    }
    let property = part.get("DTSTART")?;
    let (params, value) = Moment::read(root, property)?.write(start, property);
    part.add("RECURRENCE-ID", &params, &value);
    set_time(root, &mut part, start, end);
    root.children.push(part);
    Some(root.children.len() - 1)
}

/// Sets when an event begins and ends, in the time zone that it has.
pub fn set_time(root: &Component, component: &mut Component, start: When, end: When) {
    let (first, last) = match component.get("DTSTART") {
        Some(property) => match Moment::read(root, property) {
            Some(moment) => (moment.write(start, property), moment.write(end, property)),
            None => (fresh(start), fresh(end)),
        },
        None => (fresh(start), fresh(end)),
    };
    component.remove("DURATION");
    component.set("DTSTART", &first.0, &first.1);
    component.set("DTEND", &last.0, &last.1);
}

/// A time on the clock of this device.
pub fn on_clock(local: NaiveDateTime) -> When {
    When::At(Zone::Floating.to_utc(local))
}

/// The parameters and the value of `when`, in the time zone of `property` if it has one.
pub fn written_like(
    root: &Component,
    property: Option<Property<'_>>,
    when: When,
) -> (String, String) {
    property
        .and_then(|property| Some(Moment::read(root, property)?.write(when, property)))
        .unwrap_or_else(|| fresh(when))
}

fn fresh(when: When) -> (String, String) {
    match when {
        When::Day(_) => (";VALUE=DATE".into(), when.key()),
        When::At(_) => (String::new(), when.key()),
    }
}

/// Takes one part out of a series. Returns false if nothing is left in the file.
pub fn leave_out(root: &mut Component, when: When) -> bool {
    let changed = |child: &Component| child.name == "VEVENT" && planned(root, child) == Some(when);
    let kept: Vec<_> = root
        .children
        .iter()
        .filter(|c| !changed(c))
        .cloned()
        .collect();
    root.children = kept;
    let line = master(root, "VEVENT").and_then(|series| {
        let property = series.get("DTSTART")?;
        Some(Moment::read(root, property)?.write(when, property))
    });
    if let Some((params, value)) = line
        && let Some(series) = root
            .children
            .iter_mut()
            .find(|child| child.name == "VEVENT" && child.get("RECURRENCE-ID").is_none())
    {
        series.add("EXDATE", &params, &value);
    }
    root.children.iter().any(|child| child.name == "VEVENT")
}

/// Moves a repeating task on to its next date. Returns false if this was the last one.
pub fn advance(root: &Component, task: &mut Component) -> bool {
    let read = |task: &Component, name: &str| {
        let property = task.get(name)?;
        Moment::read(root, property)
    };
    // The rule counts from the beginning, if there is one.
    let Some(first) = read(task, "DTSTART").or_else(|| read(task, "DUE")) else {
        return false;
    };
    let count = task.get("RRULE").and_then(|rule| {
        let value = rule.value.to_uppercase();
        let count = value
            .split(';')
            .find_map(|part| part.strip_prefix("COUNT="))?;
        count.parse::<u32>().ok()
    });
    if count.is_some_and(|count| count <= 1) {
        return false;
    }
    let zone = first.zone.clone().unwrap_or(Zone::Utc);
    let next = Rule::read(task, &zone)
        .times(
            first.local,
            first.local,
            first.local + TimeDelta::days(366 * 10),
        )
        .into_iter()
        .find(|time| *time > first.local);
    let Some(next) = next else { return false };
    let shift = next - first.local;
    for name in ["DTSTART", "DUE"] {
        let Some(moment) = read(task, name) else {
            continue;
        };
        let moved = moment.at_local(moment.local + shift).when();
        let Some(property) = task.get(name) else {
            continue;
        };
        let (params, value) = moment.write(moved, property);
        task.set(name, &params, &value);
    }
    if let Some(count) = count {
        let rule = task.get("RRULE").map(|rule| rule.value.to_uppercase());
        let rule = rule.unwrap_or_default();
        let rule = rule.replace(&format!("COUNT={count}"), &format!("COUNT={}", count - 1));
        task.set("RRULE", "", &rule);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar(content: &str) -> Component {
        let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{content}END:VCALENDAR\r\n");
        Component::parse(&text).unwrap()
    }

    fn event(content: &str) -> Component {
        calendar(&format!("BEGIN:VEVENT\r\nUID:a\r\n{content}END:VEVENT\r\n"))
    }

    fn keys(root: &Component, from: &str, to: &str) -> Vec<String> {
        let at = |key| When::from_key(key).unwrap().seconds();
        let mut found: Vec<_> = occurrences(root, at(from), at(to))
            .iter()
            .map(|occurrence| occurrence.start.key())
            .collect();
        found.sort();
        found
    }

    #[test]
    fn what_nobody_understands_survives_and_long_lines_are_folded() {
        let long = "Ж".repeat(100);
        let text = format!(
            "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Mine\r\nBEGIN:VEVENT\r\n\
             ATTENDEE;CN=\"A: B; C\";PARTSTAT=ACCEPTED:mailto:a@example.com\r\n\
             X-THING;X-A=1:a\\,b\r\nSUMMARY:{long}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let root = Component::parse(&text).unwrap();
        let written = root.write();
        assert!(written.lines().all(|line| line.len() <= 75));
        assert_eq!(Component::parse(&written).unwrap(), root);
        let event = &root.children[0];
        let guest = event.get("attendee").unwrap();
        assert_eq!(guest.param("CN").unwrap(), "A: B; C");
        assert_eq!(guest.value, "mailto:a@example.com");
        assert_eq!(event.text("SUMMARY"), long);
        assert_eq!(event.text("X-THING"), "a,b");
        assert_eq!(unescape(&escape("a;b,\\n\nc")), "a;b,\\n\nc");
    }

    #[test]
    fn a_series_keeps_its_local_time_when_the_clocks_change() {
        let root = event(
            "DTSTART;TZID=Europe/Berlin:20260327T090000\r\nDURATION:PT1H\r\n\
             RRULE:FREQ=DAILY;UNTIL=20260330T070000Z\r\nEXDATE;TZID=Europe/Berlin:20260328T090000\r\n",
        );
        assert_eq!(
            keys(&root, "20260101", "20270101"),
            ["20260327T080000Z", "20260329T070000Z", "20260330T070000Z"]
        );
        assert_eq!(keys(&root, "20260329", "20260330"), ["20260329T070000Z"]);
    }

    #[test]
    fn a_zone_that_only_the_file_knows() {
        let root = calendar(
            "BEGIN:VTIMEZONE\r\nTZID:W. Europe Standard Time\r\nBEGIN:STANDARD\r\n\
             DTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
             RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
             BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\n\
             TZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\n\
             END:DAYLIGHT\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\n\
             DTSTART;TZID=W. Europe Standard Time:20260701T120000\r\n\
             DTEND;TZID=W. Europe Standard Time:20260701T130000\r\nEND:VEVENT\r\n",
        );
        assert_eq!(keys(&root, "20260101", "20270101"), ["20260701T100000Z"]);
        let zone = Zone::find(&root, "W. Europe Standard Time");
        let winter = When::from_key("20260115T110000Z").unwrap().seconds();
        assert_eq!(zone.to_local(winter), local("20260115T120000").unwrap());
        assert_eq!(zone.to_utc(zone.to_local(winter)), winter);
    }

    #[test]
    fn parts_of_a_series_are_changed_and_left_out() {
        let mut root = event(
            "DTSTART;VALUE=DATE:20260302\r\nDTEND;VALUE=DATE:20260303\r\nSUMMARY:Water\r\n\
             RRULE:FREQ=WEEKLY;COUNT=3\r\n",
        );
        let second = When::from_key("20260309").unwrap();
        let index = component_of(&mut root, Some(second)).unwrap();
        let mut part = root.children[index].clone();
        assert!(part.get("RRULE").is_none());
        let day = |key| When::from_key(key).unwrap();
        set_time(&root, &mut part, day("20260310"), day("20260311"));
        root.children[index] = part;
        let all = ["20260302", "20260310", "20260316"];
        assert_eq!(keys(&root, "20260101", "20270101"), all);
        assert_eq!(component_of(&mut root, Some(second)), Some(index));

        assert!(leave_out(&mut root, second));
        assert!(leave_out(&mut root, day("20260316")));
        assert_eq!(keys(&root, "20260101", "20270101"), ["20260302"]);
        assert!(occurrence(&root, Some(second)).is_none());
        assert!(occurrence(&root, None).is_none());
    }

    #[test]
    fn a_repeating_task_moves_on_until_its_last_date() {
        let root = calendar("");
        let mut task = Component::new("VTODO");
        task.set("DUE", ";VALUE=DATE", "20260131");
        task.set("RRULE", "", "FREQ=DAILY;INTERVAL=2;COUNT=2");
        assert!(advance(&root, &mut task));
        assert_eq!(task.get("DUE").unwrap().value, "20260202");
        assert!(!advance(&root, &mut task));
    }

    #[test]
    fn durations() {
        assert_eq!(duration("-PT1H30M"), Some(-5400));
        assert_eq!(duration("P1W"), Some(604_800));
        assert_eq!(duration("P1DT5S"), Some(86_405));
        assert_eq!(duration("soon"), None);
    }
}
