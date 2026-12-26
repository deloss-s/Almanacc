//! Whole series. The file of a series is changed in place, and its rest becomes a file of its own.

use almanacc_core::{Error, Result, model::Event, storage::SeriesChange};

use super::{ATTEMPTS, CalDav, events::KIND, ics, ics::Component, ics::When, path_of, too_busy};
use crate::series::{change_all, dates_before, device_zone, end_before, new_series, rest};

/// Marks a file with the last change of its series, so that a repeated attempt does nothing twice.
const MARK: &str = "X-ALMANACC-CHANGE";

fn mark(content: &mut Component, id: &str) {
    for child in &mut content.children {
        if child.name == KIND && child.get("RECURRENCE-ID").is_none() {
            child.set(MARK, "", id);
        }
    }
}

/// The value of the rule by which a file repeats, or `None` if it does not.
pub(super) fn repeat(content: &Component) -> Option<String> {
    let series = content
        .children
        .iter()
        .find(|child| ics::is_series(child))?;
    Some(
        series
            .get("RRULE")
            .map_or_else(String::new, |rule| rule.value.to_owned()),
    )
}

impl CalDav {
    pub(super) async fn change_series(&self, change: &SeriesChange) -> Result<()> {
        let file = |name: &str| path_of(&change.calendar, name);
        let (before, event) = match (&change.before, &change.event) {
            (Some(before), event) => (before, event.as_ref()),
            (None, Some(event)) => {
                let content = new_series(&change.new_id, event, device_zone())?;
                // If it is there already, an earlier attempt did it.
                self.dav.put(&file(&change.new_id), None, &content).await?;
                return Ok(());
            }
            (None, None) => return Ok(()),
        };
        let old = path_of(&change.base_calendar, &change.series);
        let new = file(&change.series);
        for _ in 0..ATTEMPTS {
            let mut source = &old;
            let mut current = self.dav.get(source).await?;
            if current.is_none() && old != new {
                // An earlier attempt may have moved it, but its answer was lost.
                source = &new;
                current = self.dav.get(source).await?;
            }
            let Some((etag, mut content)) = current else {
                return match event {
                    Some(_) => Err(Error::Refused(
                        "it was deleted somewhere else in the meantime".into(),
                    )),
                    None => Ok(()),
                };
            };
            if content
                .children
                .iter()
                .any(|child| child.text(MARK) == change.new_id)
            {
                return Ok(());
            }
            let when = When::from_key(&change.planned).filter(|_| change.following);
            let gone = match when {
                Some(when) => dates_before(&content, when)?,
                None => 0,
            };
            let done = match (when.filter(|_| gone > 0), event) {
                (Some(when), event) => {
                    if let Some(event) = event {
                        self.add_rest(change, &content, when, gone, (before, event))
                            .await?;
                    }
                    end_before(&mut content, when)?;
                    mark(&mut content, &change.new_id);
                    self.dav.put(source, Some(&etag), &content).await?
                }
                (None, Some(event)) => {
                    change_all(&mut content, before, event, change.new_rule)?;
                    mark(&mut content, &change.new_id);
                    if source == &new {
                        self.dav.put(source, Some(&etag), &content).await?
                    } else {
                        let there = self.dav.get(&new).await?;
                        let there = there.as_ref().map(|(etag, _)| etag.as_str());
                        self.dav.put(&new, there, &content).await?
                            && self.dav.delete(&old, &etag).await?
                    }
                }
                (None, None) => self.dav.delete(source, &etag).await?,
            };
            if done {
                return Ok(());
            }
        }
        Err(too_busy())
    }

    async fn add_rest(
        &self,
        change: &SeriesChange,
        content: &Component,
        when: When,
        gone: usize,
        events: (&Event, &Event),
    ) -> Result<()> {
        let id = &change.new_id;
        let rest = rest(content, id, when, gone, events, change.new_rule)?;
        // If it is there already, an earlier attempt did it.
        let path = path_of(&change.calendar, id);
        self.dav.put(&path, None, &rest).await?;
        Ok(())
    }
}
