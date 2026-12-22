use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Database, calendar::DELETE_DELAY, remote_contacts};
use crate::{
    Error, Result,
    model::{Card, Contact, ContactList, Timestamp},
};

/// Columns of a `Contact` in the table alias `c`.
pub(super) const CONTACT_COLUMNS: &str = "c.id, c.account_id, c.card,
    (SELECT json_group_array(list_id ORDER BY list_id) FROM contact_members WHERE contact_id = c.id)";

/// What came of an import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Imported {
    pub added: usize,
    /// What was there already, or cannot be used.
    pub skipped: usize,
}

impl Database {
    pub fn add_contact_list(&self, account_id: i64, name: &str, is_main: bool) -> Result<i64> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO contact_lists (account_id, name, is_main) VALUES (?1, ?2, ?3)",
            params![account_id, name, is_main],
        )?;
        Ok(connection.last_insert_rowid())
    }

    pub fn contact_lists(&self) -> Result<Vec<ContactList>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, account_id, name, is_main, visible, read_only FROM contact_lists
             WHERE account_id IN (SELECT id FROM accounts WHERE contacts)
             ORDER BY account_id, is_main DESC, name COLLATE NOCASE, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ContactList {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                is_main: row.get(3)?,
                visible: row.get(4)?,
                read_only: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_contact_list_visible(&self, id: i64, visible: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE contact_lists SET visible = ?2 WHERE id = ?1",
            params![id, visible],
        )?;
        Ok(())
    }

    /// The account of a list and the server's name of it, if it is on a server.
    pub fn contact_list_place(&self, id: i64) -> Result<(i64, Option<String>)> {
        self.lock()
            .query_row(
                "SELECT account_id, remote_id FROM contact_lists WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn rename_contact_list(&self, id: i64, name: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE contact_lists SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// Deletes a list from this device. Its contacts go, too, unless the account has a main list.
    pub fn remove_contact_list(&self, id: i64) -> Result<()> {
        let (account_id, _) = self.contact_list_place(id)?;
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        transaction.execute("DELETE FROM contact_lists WHERE id = ?1", [id])?;
        settle_homeless(&transaction, account_id)?;
        transaction.commit()?;
        Ok(())
    }

    /// All contacts that are in a visible list.
    pub fn contacts(&self) -> Result<Vec<Contact>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {CONTACT_COLUMNS} FROM contacts c JOIN accounts a ON a.id = c.account_id
             WHERE a.contacts AND c.change IS NOT 'delete' AND EXISTS (
                 SELECT 1 FROM contact_members m JOIN contact_lists l ON l.id = m.list_id
                 WHERE m.contact_id = c.id AND l.visible)
             ORDER BY c.id"
        ))?;
        let rows = statement.query_map([], contact)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The contacts of an account, or only those of one of its lists, visible or not.
    pub fn cards_of(&self, account_id: i64, list_id: Option<i64>) -> Result<Vec<Card>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {CONTACT_COLUMNS} FROM contacts c
             WHERE c.account_id = ?1 AND c.change IS NOT 'delete' AND (?2 IS NULL OR EXISTS (
                 SELECT 1 FROM contact_members m WHERE m.contact_id = c.id AND m.list_id = ?2))
             ORDER BY c.id"
        ))?;
        let rows = statement.query_map(params![account_id, list_id], contact)?;
        Ok(rows
            .map(|contact| Ok(contact?.card))
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Creates or updates a contact for the user and returns its id. A contact that was deleted
    /// meanwhile is created again.
    pub fn save_contact(&self, contact: &Contact, now: Timestamp) -> Result<i64> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let mut wanted = contact.clone();
        wanted.card.tidy();
        if wanted.card.title().is_empty() {
            return Err(Error::Invalid("enter a name"));
        }
        let before = match contact.id {
            Some(id) => find(&transaction, id)?.filter(|old| old.account_id == contact.account_id),
            None => None,
        };
        wanted.id = before.as_ref().and_then(|old| old.id);
        wanted.lists = settle(&transaction, contact.account_id, &contact.lists)?;
        if let Some(old) = &before {
            check_writable(&transaction, &old.lists)?;
        }
        check_writable(&transaction, &wanted.lists)?;
        let id = write(&transaction, &wanted)?;
        if is_remote(&transaction, contact.account_id)? {
            remote_contacts::add_change(&transaction, id, "save", before.as_ref(), now)?;
        }
        transaction.commit()?;
        Ok(id)
    }

    pub fn delete_contact(&self, id: i64, now: Timestamp) -> Result<()> {
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        let contact = find(&transaction, id)?.ok_or(Error::NotFound)?;
        check_writable(&transaction, &contact.lists)?;
        if is_remote(&transaction, contact.account_id)? {
            let at = now + DELETE_DELAY;
            remote_contacts::add_change(&transaction, id, "delete", Some(&contact), at)?;
        } else {
            transaction.execute("DELETE FROM contacts WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Adds contacts from a file to a list. The text is the whole vCard of each.
    pub fn import_contacts(
        &self,
        list_id: i64,
        cards: Vec<(Card, String)>,
        now: Timestamp,
    ) -> Result<Imported> {
        let (account_id, _) = self.contact_list_place(list_id)?;
        let text = |card: &Card| serde_json::to_string(card).expect("cards are plain values");
        let known = self.cards_of(account_id, Some(list_id))?;
        let mut known: HashSet<_> = known.iter().map(text).collect();
        let mut guard = self.lock();
        let transaction = guard.transaction()?;
        check_writable(&transaction, &[list_id])?;
        let is_remote = is_remote(&transaction, account_id)?;
        let mut imported = Imported::default();
        for (mut card, source) in cards {
            card.tidy();
            if card.title().is_empty() || !known.insert(text(&card)) {
                imported.skipped += 1;
                continue;
            }
            let contact = Contact {
                id: None,
                account_id,
                lists: vec![list_id],
                card,
            };
            let id = write(&transaction, &contact)?;
            if is_remote {
                transaction.execute(
                    "UPDATE contacts SET source = ?2 WHERE id = ?1",
                    params![id, source],
                )?;
                remote_contacts::add_change(&transaction, id, "save", None, now)?;
            }
            imported.added += 1;
        }
        transaction.commit()?;
        Ok(imported)
    }
}

fn is_remote(connection: &Connection, account_id: i64) -> Result<bool> {
    Ok(connection
        .prepare_cached(
            "SELECT 1 FROM contact_lists WHERE account_id = ?1 AND remote_id IS NOT NULL",
        )?
        .exists([account_id])?)
}

fn check_writable(connection: &Connection, lists: &[i64]) -> Result<()> {
    let mut statement =
        connection.prepare_cached("SELECT 1 FROM contact_lists WHERE id = ?1 AND read_only")?;
    for list in lists {
        if statement.exists([list])? {
            return Err(Error::Invalid(
                "the contacts of this list cannot be changed",
            ));
        }
    }
    Ok(())
}

/// The lists in which a contact really is if somebody wants it to be in `wanted`.
pub(super) fn settle(connection: &Connection, account_id: i64, wanted: &[i64]) -> Result<Vec<i64>> {
    let lists: Vec<(i64, bool)> = connection
        .prepare_cached("SELECT id, is_main FROM contact_lists WHERE account_id = ?1 ORDER BY id")?
        .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let main = lists.iter().find(|(_, is_main)| *is_main);
    let mut found: Vec<_> = lists
        .iter()
        .filter(|(id, is_main)| !is_main && wanted.contains(id))
        .map(|(id, _)| *id)
        .collect();
    match main {
        Some((main, _)) if found.is_empty() => Ok(vec![*main]),
        Some(_) => Ok(found),
        None if found.is_empty() => Err(Error::Invalid("choose a list for the contact")),
        None => {
            found.truncate(1);
            Ok(found)
        }
    }
}

/// Finds a place for contacts whose last list is gone, or deletes them.
pub(super) fn settle_homeless(connection: &Connection, account_id: i64) -> Result<()> {
    connection.execute(
        "INSERT INTO contact_members (contact_id, list_id)
         SELECT c.id, l.id FROM contacts c
         JOIN contact_lists l ON l.account_id = c.account_id AND l.is_main
         WHERE c.account_id = ?1
           AND NOT EXISTS (SELECT 1 FROM contact_members WHERE contact_id = c.id)",
        [account_id],
    )?;
    connection.execute(
        "DELETE FROM contacts WHERE account_id = ?1
         AND NOT EXISTS (SELECT 1 FROM contact_members WHERE contact_id = contacts.id)",
        [account_id],
    )?;
    Ok(())
}

pub(super) fn find(connection: &Connection, id: i64) -> Result<Option<Contact>> {
    Ok(connection
        .prepare_cached(&format!(
            "SELECT {CONTACT_COLUMNS} FROM contacts c WHERE c.id = ?1"
        ))?
        .query_row([id], contact)
        .optional()?)
}

pub(super) fn write(connection: &Connection, contact: &Contact) -> Result<i64> {
    let card = serde_json::to_string(&contact.card).expect("cards are plain values");
    let id = connection
        .prepare_cached(
            "INSERT INTO contacts (id, account_id, card) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET card = excluded.card RETURNING id",
        )?
        .query_row(params![contact.id, contact.account_id, card], |row| {
            row.get(0)
        })?;
    connection
        .prepare_cached("DELETE FROM contact_members WHERE contact_id = ?1")?
        .execute([id])?;
    for list in &contact.lists {
        connection
            .prepare_cached("INSERT INTO contact_members (contact_id, list_id) VALUES (?1, ?2)")?
            .execute([id, *list])?;
    }
    Ok(id)
}

pub(super) fn contact(row: &Row<'_>) -> rusqlite::Result<Contact> {
    let (card, lists): (String, String) = (row.get(2)?, row.get(3)?);
    Ok(Contact {
        id: row.get(0)?,
        account_id: row.get(1)?,
        lists: serde_json::from_str(&lists).unwrap_or_default(),
        card: serde_json::from_str(&card).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_lists(main: bool) -> (Database, i64, Vec<i64>) {
        let database = Database::open_in_memory().unwrap();
        let account = database
            .ensure_account("demo", "Me", "me@example.com", "#000000")
            .unwrap();
        database
            .set_services(account, None, None, None, Some(true))
            .unwrap();
        let lists = ["All", "Family", "Work"].iter().enumerate();
        let lists = lists
            .map(|(index, name)| {
                let is_main = main && index == 0;
                database.add_contact_list(account, name, is_main).unwrap()
            })
            .collect();
        (database, account, lists)
    }

    fn named(account_id: i64, lists: &[i64], name: &str) -> Contact {
        Contact {
            id: None,
            account_id,
            lists: lists.into(),
            card: Card {
                given_name: name.into(),
                emails: vec![crate::model::Detail {
                    label: "home".into(),
                    value: format!("{name}@example.com"),
                }],
                ..Card::default()
            },
        }
    }

    #[test]
    fn labels_overlap_and_the_main_list_has_the_rest() {
        let (database, account, lists) = with_lists(true);
        let save = |contact: &Contact| database.save_contact(contact, 0).unwrap();
        save(&named(account, &lists, "Anna"));
        save(&named(account, &[], "Ben"));
        let found = database.contacts().unwrap();
        assert_eq!(found[0].lists, lists[1..]);
        assert_eq!(found[1].lists, lists[..1]);

        // Hidden only when all of its lists are.
        database.set_contact_list_visible(lists[1], false).unwrap();
        assert_eq!(database.contacts().unwrap().len(), 2);
        database.set_contact_list_visible(lists[2], false).unwrap();
        assert_eq!(database.contacts().unwrap().len(), 1);
        assert_eq!(database.cards_of(account, None).unwrap().len(), 2);

        database.remove_contact_list(lists[1]).unwrap();
        database.remove_contact_list(lists[2]).unwrap();
        assert_eq!(database.contacts().unwrap()[0].lists, lists[..1]);
    }

    #[test]
    fn without_a_main_list_each_contact_is_in_one() {
        let (database, account, lists) = with_lists(false);
        let nowhere = database.save_contact(&named(account, &[], "Anna"), 0);
        assert!(nowhere.is_err());
        let nameless = database.save_contact(&named(account, &lists, " "), 0);
        assert!(nameless.is_ok(), "the address is enough");
        database
            .save_contact(&named(account, &lists[1..2], "Anna"), 0)
            .unwrap();
        assert_eq!(database.contacts().unwrap()[1].lists, lists[1..2]);
        database.remove_contact_list(lists[1]).unwrap();
        assert_eq!(database.contacts().unwrap().len(), 1);
    }

    #[test]
    fn contacts_are_suggested_and_imported_once() {
        let (database, account, lists) = with_lists(false);
        let card = named(account, &lists, "Anna").card;
        let cards = vec![(card.clone(), String::new()), (card, String::new())];
        for (added, skipped) in [(1, 1), (0, 2)] {
            let imported = database.import_contacts(lists[0], cards.clone(), 0);
            assert_eq!(imported.unwrap(), Imported { added, skipped });
        }
        let found = database.recipients("ann", 5).unwrap();
        assert_eq!(found[0].address, "Anna@example.com");
        let id = database.contacts().unwrap()[0].id.unwrap();
        database.delete_contact(id, 0).unwrap();
        assert!(database.recipients("ann", 5).unwrap().is_empty());
    }
}
