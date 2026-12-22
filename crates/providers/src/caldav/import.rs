//! Reads an iCalendar file, to put its events into a calendar.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
};

use almanacc_core::{Error, Result, model::Event, storage::Imported};

use super::{
    events::{KIND, read},
    export,
    ics::{self, Component, split},
};

/// One event, or a series with its exceptions, as a file of its own.
pub struct Part {
    pub uid: String,
    pub file: Component,
}

/// A short name that is always the same for a text.
pub fn name_of(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Takes a file apart. Everything but events is left out.
pub fn parts(text: &str) -> Result<Vec<Part>> {
    let text = text.trim_start_matches('\u{feff}');
    let mut order: Vec<String> = Vec::new();
    let mut found: HashMap<String, Vec<Component>> = HashMap::new();
    // A file can have several calendars.
    for (start, _) in text.match_indices("BEGIN:VCALENDAR") {
        let Some(root) = Component::parse(&text[start..]) else {
            continue;
        };
        let (zones, rest): (Vec<_>, Vec<_>) = root
            .children
            .into_iter()
            .partition(|child| child.name == "VTIMEZONE");
        for mut event in rest.into_iter().filter(|child| child.name == KIND) {
            let mut uid = event.text("UID");
            if uid.trim().is_empty() {
                uid = name_of(&event.write());
                event.set("UID", "", &uid);
            }
            let parts = found.entry(uid.clone()).or_insert_with(|| {
                order.push(uid);
                Vec::new()
            });
            let used: HashSet<_> = event
                .lines()
                .iter()
                .filter_map(|line| split(line).1.param("TZID"))
                .collect();
            let zones = zones.iter().filter(|zone| {
                let id = zone.get("TZID").map_or("", |id| id.value);
                used.contains(id)
            });
            parts.extend(zones.cloned());
            parts.push(event);
        }
    }
    if order.is_empty() {
        return Err(Error::Invalid("there are no events in this file"));
    }
    let part = |uid: String| {
        let file = export::file("", found.remove(&uid)?);
        Some(Part {
            file: Component::parse(&file)?,
            uid,
        })
    };
    Ok(order.into_iter().filter_map(part).collect())
}

/// The events of a part for a calendar that knows no series.
pub fn events(part: &Part, calendar_id: i64, from: i64, to: i64) -> Vec<Event> {
    let is_series = part.file.children.iter().any(ics::is_series);
    let (from, to) = if is_series {
        (from, to)
    } else {
        (i64::MIN / 4096, i64::MAX / 4096)
    };
    ics::occurrences(&part.file, from, to)
        .into_iter()
        .filter_map(|occurrence| read(&part.file, occurrence, calendar_id))
        .collect()
}

/// Counts what has become of the events. A refused one does not stop the others.
#[derive(Default)]
pub struct Tally {
    imported: Imported,
    refused: Option<Error>,
}

impl Tally {
    /// `result` says whether the event is new.
    pub fn note(&mut self, result: Result<bool>) -> Result<()> {
        match result {
            Ok(true) => self.imported.added += 1,
            Ok(false) => self.imported.skipped += 1,
            Err(error @ (Error::Refused(_) | Error::Invalid(_))) => {
                self.imported.skipped += 1;
                self.refused.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    pub fn finish(self) -> Result<Imported> {
        match self.refused {
            Some(error) if self.imported.added == 0 => Err(error),
            _ => Ok(self.imported),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_taken_apart_by_event() {
        let zone = |id: &str| {
            format!(
                "BEGIN:VTIMEZONE\nTZID:{id}\nBEGIN:STANDARD\nDTSTART:19700101T000000\n\
                 TZOFFSETFROM:+0100\nTZOFFSETTO:+0100\nEND:STANDARD\nEND:VTIMEZONE\n"
            )
        };
        let text = format!(
            "\u{feff}BEGIN:VCALENDAR\nMETHOD:PUBLISH\n{}{}\
             BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Mine:20260301T120000\nRRULE:FREQ=DAILY\nEND:VEVENT\n\
             BEGIN:VEVENT\nSUMMARY:No name\nDTSTART;VALUE=DATE:20260301\nEND:VEVENT\n\
             BEGIN:VEVENT\nUID:a\nRECURRENCE-ID;TZID=Mine:20260302T120000\n\
             DTSTART;TZID=Mine:20260302T130000\nEND:VEVENT\n\
             BEGIN:VTODO\nUID:t\nEND:VTODO\nEND:VCALENDAR\n\
             BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:b\nDTSTART;TZID=Europe/Berlin:20260301T120000\n\
             END:VEVENT\nEND:VCALENDAR\n",
            zone("Mine"),
            zone("Other"),
        );
        let found = parts(&text).unwrap();
        assert_eq!(found.len(), 3);
        let first = found[0].file.write();
        assert_eq!(first.matches("BEGIN:VEVENT").count(), 2);
        assert!(first.contains("TZID:Mine") && !first.contains("TZID:Other"));
        assert!(!first.contains("METHOD") && !first.contains("X-WR"));
        assert_eq!(found[1].uid, parts(&text).unwrap()[1].uid);
        assert!(found[2].file.write().contains("BEGIN:VTIMEZONE"));
        assert_eq!(events(&found[0], 1, 1_772_000_000, 1_772_600_000).len(), 3);
        assert!(parts("hello").is_err());
    }
}
