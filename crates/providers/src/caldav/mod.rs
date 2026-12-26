//! Calendars, tasks and contacts of CalDAV and CardDAV servers such as Radicale.
//!
//! A collection can hold events and tasks at the same time. It is a calendar and a list here then.
//! Files are read again before each change, and only what the user has changed is replaced.

mod contacts;
mod dav;
pub(crate) mod events;
pub(crate) mod export;
pub(crate) mod ics;
pub(crate) mod import;
mod series;
mod tasks;
pub(crate) mod vcard;

use almanacc_core::{Error, Result, model::MailSettings};
use dav::{Collection, Dav, path_of};
use ics::Component;

pub const KIND: &str = "caldav";
const COLOR: &str = "#0b57d0";
/// How often a change starts anew because somebody else was faster.
const ATTEMPTS: u32 = 4;
/// Without versions of collections everything has to be compared. That is done less often.
const COMPARE_BLINDLY: i64 = 15 * 60;

pub struct CalDav {
    dav: Dav,
}

impl CalDav {
    pub fn new(settings: &MailSettings, password: String) -> Result<Self> {
        Ok(Self {
            dav: Dav::new(settings, password)?,
        })
    }

    /// Signs in and looks for calendars.
    pub async fn check(&self) -> Result<()> {
        self.dav.collections().await.map(|_| ())
    }

    async fn collections(&self, wanted: fn(&Collection) -> bool) -> Result<Vec<Collection>> {
        let mut found = self.dav.collections().await?;
        found.retain(wanted);
        Ok(found)
    }

    /// Deletes a file as `edit` has left it, or writes it. False if somebody was faster.
    async fn replace(
        &self,
        path: &str,
        etag: &str,
        content: &Component,
        kind: &str,
    ) -> Result<bool> {
        if content.children.iter().any(|child| child.name == kind) {
            self.dav.put(path, Some(etag), content).await
        } else {
            self.dav.delete(path, etag).await
        }
    }
}

/// The name that an account has if the user gives it none, such as `me@dav.example.com`.
pub fn address(settings: &MailSettings) -> String {
    let address = settings.url.trim();
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = host.split('/').next().unwrap_or(host);
    format!("{}@{host}", settings.login.trim())
}

/// Whether something is due: the version is another one, or the last comparison is too long ago.
fn is_due(
    collection: &Collection,
    known: Option<&str>,
    compared_at: Option<i64>,
    now: i64,
    compare_after: i64,
) -> bool {
    let age = compared_at.map_or(i64::MAX, |at| now - at);
    match &collection.version {
        Some(version) => age >= compare_after || known != Some(version),
        None => age >= COMPARE_BLINDLY,
    }
}

/// A new file with one event or task.
pub(crate) fn new_file(id: &str, kind: &str) -> Component {
    let mut root = Component::new("VCALENDAR");
    root.add("VERSION", "", "2.0");
    root.add("PRODID", "", "-//Almanacc//EN");
    let mut item = Component::new(kind);
    item.add("UID", "", id);
    root.children.push(item);
    root
}

/// Notes in a component that it was changed just now.
fn stamp(component: &mut Component, now: i64) {
    let now = ics::utc_text(now);
    component.set("DTSTAMP", "", &now);
    component.set("LAST-MODIFIED", "", &now);
}

/// Whether two people have changed the same thing differently. Each function compares one field.
fn clash<T>(base: &T, mine: &T, theirs: &T, fields: &[fn(&T, &T) -> bool]) -> bool {
    fields
        .iter()
        .any(|same| !same(base, mine) && !same(base, theirs) && !same(mine, theirs))
}

fn too_busy() -> Error {
    Error::Provider("somebody else is changing the same item".into())
}
