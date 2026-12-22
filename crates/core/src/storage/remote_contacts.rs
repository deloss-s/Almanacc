//! Contacts of a server: what is synced, and local changes that wait for the server.
//!
//! The rules are those of `remote_tasks`. The difference is that a contact can be in several lists,
//! so it belongs to its account.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{
    Database,
    contacts::{CONTACT_COLUMNS, contact, settle, settle_homeless, write},
};
use crate::{
    Result,
    model::{Contact, Timestamp},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewContactList {
    pub remote_id: String,
    pub name: String,
    pub is_main: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteContactList {
    pub id: i64,
    pub remote_id: String,
    pub is_main: bool,
    /// The version of the server that is stored here.
    pub synced_to: Option<String>,
    pub compared_at: Option<Timestamp>,
}

/// A contact as the server has it. The id of `contact` is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteContact {
    pub remote_id: String,
    pub etag: String,
    pub contact: Contact,
}

/// What a report of a server is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportScope {
    Account,
    List,
}

/// What the server must learn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactChange {
    pub contact: Contact,
    pub deleted: bool,
    /// Empty if the server does not know the contact.
    pub remote_id: String,
    pub etag: String,
    /// The contact may have been created on the server, but the answer was lost.
    pub maybe_created: bool,
    /// The contact as the server knows it, if it does.
    pub base: Option<Contact>,
    /// The vCard from which a new contact was imported.
    pub source: Option<String>,
    pub attempts: u32,
    id: i64,
    version: i64,
}

impl Database {
    /// Replaces the lists. Returns whether anything is different now.
    pub fn set_remote_contact_lists(
        &self,
        account_id: i64,
        found: &[NewContactList],
    ) -> Result<bool> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let known: Vec<(i64, String)> = transaction
            .prepare(
                "SELECT id, remote_id FROM contact_lists
                 WHERE account_id = ?1 AND remote_id IS NOT NULL",
            )?
            .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut changed = 0;
        for list in found {
            changed += add_list(&transaction, account_id, list)?;
        }
        let mut removed = 0;
        for (id, remote_id) in known {
            if found.iter().all(|list| list.remote_id != remote_id) {
                removed += transaction.execute("DELETE FROM contact_lists WHERE id = ?1", [id])?;
            }
        }
        if removed > 0 {
            settle_homeless(&transaction, account_id)?;
        }
        transaction.commit()?;
        Ok(changed + removed > 0)
    }

    /// Adds a list that was created on the server just now.
    pub fn add_remote_contact_list(&self, account_id: i64, list: &NewContactList) -> Result<()> {
        add_list(&self.lock(), account_id, list)?;
        Ok(())
    }

    pub fn remote_contact_lists(&self, account_id: i64) -> Result<Vec<RemoteContactList>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, remote_id, is_main, synced_to, compared_at FROM contact_lists
             WHERE account_id = ?1 AND remote_id IS NOT NULL ORDER BY id",
        )?;
        let rows = statement.query_map([account_id], |row| {
            Ok(RemoteContactList {
                id: row.get(0)?,
                remote_id: row.get(1)?,
                is_main: row.get(2)?,
                synced_to: row.get(3)?,
                compared_at: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores what the server has reported and how far `list` is synced now. If the report is
    /// `complete`, contacts of its scope that are not in it are gone. Returns whether anything is
    /// different.
    pub fn apply_remote_contacts(
        &self,
        list: &RemoteContactList,
        scope: ReportScope,
        contacts: &[RemoteContact],
        removed: &[String],
        complete: bool,
    ) -> Result<bool> {
        let (account_id, _) = self.contact_list_place(list.id)?;
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut changed = false;
        if complete {
            let present: Vec<_> = contacts.iter().map(|contact| &contact.remote_id).collect();
            let present = serde_json::to_string(&present).expect("a list of texts");
            changed |= transaction.execute(
                "DELETE FROM contacts WHERE account_id = ?1 AND change IS NULL
                 AND remote_id NOT IN (SELECT value FROM json_each(?2))
                 AND (?3 IS NULL
                      OR id IN (SELECT contact_id FROM contact_members WHERE list_id = ?3))",
                params![
                    account_id,
                    present,
                    (scope == ReportScope::List).then_some(list.id)
                ],
            )? > 0;
        }
        for remote_id in removed {
            changed |= transaction
                .prepare_cached(
                    "DELETE FROM contacts
                     WHERE account_id = ?1 AND remote_id = ?2 AND change IS NULL",
                )?
                .execute(params![account_id, remote_id])?
                > 0;
        }
        for remote in contacts {
            changed |= apply(&transaction, account_id, remote)?;
        }
        transaction.execute(
            "UPDATE contact_lists SET synced_to = ?2, compared_at = ?3 WHERE id = ?1",
            params![list.id, list.synced_to, list.compared_at],
        )?;
        transaction.commit()?;
        Ok(changed)
    }

    /// Whether a contact of the server is already stored here.
    pub fn knows_contact(&self, account_id: i64, remote_id: &str) -> Result<bool> {
        Ok(self
            .lock()
            .prepare("SELECT 1 FROM contacts WHERE account_id = ?1 AND remote_id = ?2")?
            .exists(params![account_id, remote_id])?)
    }

    /// The next change that is due.
    pub fn next_contact_change(
        &self,
        account_id: i64,
        now: Timestamp,
    ) -> Result<Option<ContactChange>> {
        Ok(self
            .lock()
            .query_row(
                &format!(
                    "SELECT {CONTACT_COLUMNS}, c.change = 'delete', c.remote_id, c.etag, c.base,
                            c.source, c.attempts, c.change_version
                     FROM contacts c
                     WHERE c.account_id = ?1 AND c.change IS NOT NULL AND c.next_at <= ?2
                     ORDER BY c.next_at, c.id LIMIT 1"
                ),
                params![account_id, now],
                change,
            )
            .optional()?)
    }

    pub fn next_contact_change_at(&self, account_id: i64) -> Result<Option<Timestamp>> {
        Ok(self.lock().query_row(
            "SELECT min(next_at) FROM contacts WHERE account_id = ?1 AND change IS NOT NULL",
            [account_id],
            |row| row.get(0),
        )?)
    }

    /// The server can be reached again, so what waited for that is due now.
    pub fn hurry_contact_changes(&self, account_id: i64) -> Result<()> {
        self.lock().execute(
            "UPDATE contacts SET next_at = 0
             WHERE account_id = ?1 AND change IS NOT NULL AND attempts > 0",
            [account_id],
        )?;
        Ok(())
    }

    /// Remembers that the contact is about to be created on the server.
    pub fn note_contact_creation(&self, change: &ContactChange) -> Result<()> {
        self.lock().execute(
            "UPDATE contacts SET remote_id = '' WHERE id = ?1 AND remote_id IS NULL",
            [change.id],
        )?;
        Ok(())
    }

    /// Remembers the identifier under which a contact is about to be created, for servers that let
    /// the app choose it.
    pub fn name_new_contact(&self, change: &ContactChange, remote_id: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE contacts SET remote_id = ?2 WHERE id = ?1",
            params![change.id, remote_id],
        )?;
        Ok(())
    }

    /// The server has the change, and now has the contact as in `result`, or no longer has it. A
    /// contact that was changed again meanwhile keeps its new state and waits once more.
    pub fn finish_contact_change(
        &self,
        change: &ContactChange,
        result: Option<&RemoteContact>,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let is_last = transaction
            .prepare("SELECT 1 FROM contacts WHERE id = ?1 AND change_version = ?2")?
            .exists(params![change.id, change.version])?;
        match (result, is_last) {
            (None, true) => {
                transaction.execute("DELETE FROM contacts WHERE id = ?1", [change.id])?;
            }
            // Deleted there and changed here since then, so it is created again.
            (None, false) => {
                transaction.execute(
                    "UPDATE contacts SET base = NULL, remote_id = NULL, etag = '', attempts = 0
                     WHERE id = ?1",
                    [change.id],
                )?;
            }
            (Some(remote), true) => write_remote(&transaction, change.id, remote)?,
            (Some(remote), false) => {
                transaction.execute(
                    "UPDATE contacts SET base = ?2, remote_id = ?3, etag = ?4, source = NULL,
                            attempts = 0 WHERE id = ?1",
                    params![
                        change.id,
                        to_json(&remote.contact),
                        remote.remote_id,
                        remote.etag
                    ],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Tries again at `next_at`.
    pub fn postpone_contact_change(
        &self,
        change: &ContactChange,
        next_at: Timestamp,
    ) -> Result<()> {
        self.lock().execute(
            "UPDATE contacts SET attempts = attempts + 1, next_at = ?2 WHERE id = ?1",
            params![change.id, next_at],
        )?;
        Ok(())
    }

    /// The change is not possible. The contact returns to `server`, and the user learns why.
    pub fn reject_contact_change(
        &self,
        change: &ContactChange,
        server: Option<&RemoteContact>,
        notice: &str,
    ) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        match server {
            Some(remote) => write_remote(&transaction, change.id, remote)?,
            None => {
                transaction.execute("DELETE FROM contacts WHERE id = ?1", [change.id])?;
            }
        }
        transaction.execute(
            "INSERT INTO notices (account_id, text) VALUES (?1, ?2)",
            params![change.contact.account_id, notice],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

impl ContactChange {
    /// The contact before the change, as the server knows it.
    pub fn before(&self) -> Option<RemoteContact> {
        self.base.as_ref().map(|contact| RemoteContact {
            remote_id: self.remote_id.clone(),
            etag: self.etag.clone(),
            contact: contact.clone(),
        })
    }
}

fn add_list(connection: &Connection, account_id: i64, list: &NewContactList) -> Result<usize> {
    Ok(connection.execute(
        "INSERT INTO contact_lists (account_id, remote_id, name, is_main, read_only)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (account_id, remote_id) DO UPDATE SET
             name = excluded.name, read_only = excluded.read_only
         WHERE name <> excluded.name OR read_only <> excluded.read_only",
        params![
            account_id,
            list.remote_id,
            list.name,
            list.is_main,
            list.read_only
        ],
    )?)
}

/// Notes that the user has saved or deleted a contact of a server. `before` is the state until now,
/// `None` for a new contact.
pub(super) fn add_change(
    connection: &Connection,
    id: i64,
    kind: &str,
    before: Option<&Contact>,
    next_at: Timestamp,
) -> Result<()> {
    connection.execute(
        "UPDATE contacts SET base = CASE WHEN change IS NULL THEN ?3 ELSE base END,
                change = ?2, change_version = change_version + 1, attempts = 0, next_at = ?4
         WHERE id = ?1",
        params![id, kind, before.map(to_json), next_at],
    )?;
    Ok(())
}

fn apply(connection: &Connection, account_id: i64, remote: &RemoteContact) -> Result<bool> {
    let known = connection
        .prepare_cached(&format!(
            "SELECT {CONTACT_COLUMNS}, c.etag, c.change IS NOT NULL FROM contacts c
             WHERE c.account_id = ?1 AND c.remote_id = ?2"
        ))?
        .query_row(params![account_id, remote.remote_id], |row| {
            Ok((contact(row)?, row.get::<_, String>(4)?, row.get(5)?))
        })
        .optional()?;
    let id = match known {
        Some((_, _, true)) => return Ok(false),
        Some((old, etag, _)) => {
            let lists = settle(connection, account_id, &remote.contact.lists)?;
            let id = old.id.expect("it was read from the database");
            if old.lists == lists && old.card == remote.contact.card {
                if etag != remote.etag {
                    write_remote(connection, id, remote)?;
                }
                return Ok(false);
            }
            id
        }
        None => {
            // Probably the contact that is waiting to learn whether it was created.
            let card = serde_json::to_string(&remote.contact.card).expect("cards are plain values");
            let is_own = connection
                .prepare_cached(
                    "SELECT 1 FROM contacts
                     WHERE account_id = ?1 AND remote_id = '' AND card = ?2",
                )?
                .exists(params![account_id, card])?;
            if is_own {
                return Ok(false);
            }
            write(
                connection,
                &Contact {
                    id: None,
                    account_id,
                    lists: Vec::new(),
                    card: remote.contact.card.clone(),
                },
            )?
        }
    };
    write_remote(connection, id, remote)?;
    Ok(true)
}

fn write_remote(connection: &Connection, id: i64, remote: &RemoteContact) -> Result<()> {
    let Contact {
        account_id,
        lists,
        card,
        ..
    } = &remote.contact;
    write(
        connection,
        &Contact {
            id: Some(id),
            account_id: *account_id,
            lists: settle(connection, *account_id, lists)?,
            card: card.clone(),
        },
    )?;
    connection
        .prepare_cached(
            "UPDATE contacts SET remote_id = ?2, etag = ?3, change = NULL, base = NULL,
                    source = NULL, attempts = 0, next_at = 0 WHERE id = ?1",
        )?
        .execute(params![id, remote.remote_id, remote.etag])?;
    Ok(())
}

fn change(row: &Row<'_>) -> rusqlite::Result<ContactChange> {
    let remote_id: Option<String> = row.get(5)?;
    let base: Option<String> = row.get(7)?;
    Ok(ContactChange {
        contact: contact(row)?,
        id: row.get(0)?,
        deleted: row.get(4)?,
        maybe_created: remote_id.as_deref() == Some(""),
        remote_id: remote_id.unwrap_or_default(),
        etag: row.get(6)?,
        base: base.and_then(|json| serde_json::from_str(&json).ok()),
        source: row.get(8)?,
        attempts: row.get(9)?,
        version: row.get(10)?,
    })
}

fn to_json(contact: &Contact) -> String {
    serde_json::to_string(contact).expect("contacts are plain values")
}
