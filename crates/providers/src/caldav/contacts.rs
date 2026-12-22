//! Contacts. Each is a vCard of its own, and its address on the server identifies it.

use std::{collections::HashSet, time::Duration};

use almanacc_core::{
    Error, Result, contacts,
    model::{Card, Contact},
    provider::{ContactProvider, Pushed},
    random_id,
    storage::{
        ContactChange, Database, NewContactList, RemoteContact, RemoteContactList, ReportScope,
    },
    sync::now,
};
use async_trait::async_trait;

use super::{
    ATTEMPTS, CalDav, Collection,
    dav::{CARD, Changes},
    ics::{self, Component},
    is_due, path_of, too_busy, vcard,
};

const POLL: Duration = Duration::from_secs(60);
/// After this time everything is compared again.
const COMPARE_AFTER: i64 = 24 * 3600;

/// A contact in the only list that it can be in.
fn remote(path: &str, etag: String, card: Card, account_id: i64, list: i64) -> RemoteContact {
    RemoteContact {
        remote_id: path.to_owned(),
        etag,
        contact: Contact {
            id: None,
            account_id,
            lists: vec![list],
            card,
        },
    }
}

fn list_of(contact: &Contact) -> Result<i64> {
    contact.lists.first().copied().ok_or(Error::NotFound)
}

fn list_path(database: &Database, contact: &Contact) -> Result<String> {
    let (_, path) = database.contact_list_place(list_of(contact)?)?;
    path.ok_or(Error::NotFound)
}

impl CalDav {
    async fn sync_contacts(
        &self,
        database: &Database,
        account_id: i64,
        mut list: RemoteContactList,
        book: &Collection,
    ) -> Result<bool> {
        let now = now();
        let known = list.synced_to.as_deref();
        if !is_due(book, known, list.compared_at, now, COMPARE_AFTER) {
            return Ok(false);
        }
        let is_recent = list.compared_at.is_some_and(|at| now - at < COMPARE_AFTER);
        let known = known.filter(|_| is_recent);
        let Changes {
            found,
            gone,
            complete,
            version,
        } = self.dav.changes(book, known, CARD).await?;
        let path = |id: &str| path_of(&book.path, id);
        let mut contacts = Vec::new();
        let mut removed: Vec<_> = gone.iter().map(|id| path(id)).collect();
        for file in found {
            match vcard::read(&file.content) {
                Some(card) => {
                    let path = path(&file.id);
                    contacts.push(remote(&path, file.etag, card, account_id, list.id));
                }
                None => removed.push(path(&file.id)),
            }
        }
        let present: HashSet<_> = contacts.iter().map(|c| c.remote_id.as_str()).collect();
        removed.retain(|path| !present.contains(path.as_str()));
        list.synced_to = version;
        if complete {
            list.compared_at = Some(now);
        }
        database.apply_remote_contacts(&list, ReportScope::List, &contacts, &removed, complete)
    }

    async fn saved_contact(
        &self,
        path: &str,
        change: &ContactChange,
    ) -> Result<Pushed<RemoteContact>> {
        let Some((etag, content)) = self.dav.get(path).await? else {
            return Ok(Pushed::Conflict(None));
        };
        let list = list_of(&change.contact)?;
        let card = vcard::read(&content);
        Ok(card.map_or(Pushed::Conflict(None), |card| {
            Pushed::Saved(remote(path, etag, card, change.contact.account_id, list))
        }))
    }

    async fn create_contact(
        &self,
        database: &Database,
        change: &ContactChange,
    ) -> Result<Pushed<RemoteContact>> {
        let wanted = &change.contact.card;
        let folder = list_path(database, &change.contact)?;
        let mut path = change.remote_id.clone();
        if !path.is_empty() && !path.starts_with(&folder) {
            // An earlier attempt was for another list.
            self.dav.delete(&path, "").await?;
            path.clear();
        }
        if path.is_empty() {
            path = format!("{folder}{}.vcf", random_id());
            database.name_new_contact(change, &path)?;
        }
        let id = path[folder.len()..].trim_end_matches(".vcf").to_owned();
        let source = change.source.as_deref().and_then(Component::parse);
        let mut content = match source {
            // The file may have more than the app knows, such as a photo.
            Some(mut content) => {
                vcard::set_id(&mut content, &id);
                if let Some(base) = vcard::read(&content) {
                    vcard::edit(&mut content, &base, wanted);
                }
                content
            }
            None => vcard::create(&id, wanted),
        };
        mark(&mut content);
        if self.dav.put(&path, None, &content).await? {
            return self.saved_contact(&path, change).await;
        }
        // An earlier attempt did it, but its answer was lost.
        for _ in 0..ATTEMPTS {
            let Some((etag, mut content)) = self.dav.get(&path).await? else {
                return Ok(Pushed::Conflict(None));
            };
            let base = vcard::read(&content).unwrap_or_default();
            vcard::edit(&mut content, &base, wanted);
            if self.dav.put(&path, Some(&etag), &content).await? {
                return self.saved_contact(&path, change).await;
            }
        }
        Err(too_busy())
    }

    async fn update_contact(
        &self,
        database: &Database,
        change: &ContactChange,
        base: &Contact,
    ) -> Result<Pushed<RemoteContact>> {
        let old = &change.remote_id;
        let is_moving = base.lists != change.contact.lists;
        let new = if is_moving {
            let name = old.rsplit('/').next().unwrap_or_default();
            format!("{}{name}", list_path(database, &change.contact)?)
        } else {
            old.clone()
        };
        for _ in 0..ATTEMPTS {
            let mut source = old;
            let mut current = self.dav.get(source).await?;
            if current.is_none() && is_moving {
                // An earlier attempt may have moved it, but its answer was lost.
                source = &new;
                current = self.dav.get(source).await?;
            }
            let Some((etag, mut content)) = current else {
                return Ok(Pushed::Conflict(None));
            };
            let Some(theirs) = vcard::read(&content) else {
                return Ok(Pushed::Conflict(None));
            };
            if contacts::clash(&base.card, &change.contact.card, &theirs) {
                let list = if source == old { base } else { &change.contact };
                let list = list_of(list)?;
                let theirs = remote(source, etag, theirs, base.account_id, list);
                return Ok(Pushed::Conflict(Some(theirs)));
            }
            vcard::edit(&mut content, &base.card, &change.contact.card);
            mark(&mut content);
            let done = if is_moving && source == old {
                // It may be there already.
                let there = self.dav.get(&new).await?;
                let there = there.as_ref().map(|(etag, _)| etag.as_str());
                self.dav.put(&new, there, &content).await? && self.dav.delete(old, &etag).await?
            } else {
                self.dav.put(source, Some(&etag), &content).await?
            };
            if done {
                return self.saved_contact(&new, change).await;
            }
        }
        Err(too_busy())
    }

    async fn delete_contact(&self, change: &ContactChange) -> Result<Pushed<RemoteContact>> {
        let path = &change.remote_id;
        let Some(base) = &change.base else {
            if !path.is_empty() {
                // It was never confirmed, but it may be there.
                self.dav.delete(path, "").await?;
            }
            return Ok(Pushed::Deleted);
        };
        for _ in 0..ATTEMPTS {
            let Some((etag, content)) = self.dav.get(path).await? else {
                return Ok(Pushed::Deleted);
            };
            if let Some(theirs) = vcard::read(&content)
                && theirs != base.card
            {
                let theirs = remote(path, etag, theirs, base.account_id, list_of(base)?);
                return Ok(Pushed::Conflict(Some(theirs)));
            }
            if self.dav.delete(path, &etag).await? {
                return Ok(Pushed::Deleted);
            }
        }
        Err(too_busy())
    }
}

/// Notes the time of the change.
fn mark(card: &mut Component) {
    card.set("REV", "", &ics::utc_text(now()));
}

#[async_trait]
impl ContactProvider for CalDav {
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool> {
        let books = match self.dav.books().await {
            // Not every calendar server has contacts, and that is no problem.
            Err(Error::NotFound) if database.remote_contact_lists(account_id)?.is_empty() => {
                return Ok(false);
            }
            books => books?,
        };
        let lists: Vec<_> = books
            .iter()
            .map(|book| NewContactList {
                remote_id: book.path.clone(),
                name: book.name.clone(),
                is_main: false,
                read_only: book.read_only,
            })
            .collect();
        let mut changed = database.set_remote_contact_lists(account_id, &lists)?;
        let mut first_error = None;
        for list in database.remote_contact_lists(account_id)? {
            let Some(book) = books.iter().find(|book| book.path == list.remote_id) else {
                continue;
            };
            match self.sync_contacts(database, account_id, list, book).await {
                Ok(any) => changed |= any,
                // It was deleted a moment ago.
                Err(Error::NotFound) => {}
                // One list that cannot be read must not hide the others.
                Err(error @ Error::Refused(_)) => {
                    first_error.get_or_insert(error);
                }
                Err(error) => return Err(error),
            }
        }
        first_error.map_or(Ok(changed), Err)
    }

    async fn push(
        &self,
        database: &Database,
        change: &ContactChange,
    ) -> Result<Pushed<RemoteContact>> {
        match &change.base {
            _ if change.deleted => self.delete_contact(change).await,
            Some(base) => self.update_contact(database, change, base).await,
            None => self.create_contact(database, change).await,
        }
    }

    async fn create_list(&self, name: &str) -> Result<NewContactList> {
        Ok(NewContactList {
            remote_id: self.dav.create_book(name).await?,
            name: name.into(),
            is_main: false,
            read_only: false,
        })
    }

    async fn rename_list(&self, remote_id: &str, name: &str) -> Result<()> {
        self.dav.rename(remote_id, name).await
    }

    async fn delete_list(&self, remote_id: &str) -> Result<()> {
        self.dav.delete(remote_id, "").await.map(|_| ())
    }

    async fn export(&self, remote_ids: &[String]) -> Result<Option<String>> {
        let mut text = String::new();
        for path in remote_ids {
            for file in self.dav.everything(path, CARD).await? {
                text.push_str(&file.content.write());
            }
        }
        Ok(Some(text))
    }

    fn poll_interval(&self) -> Duration {
        POLL
    }
}
