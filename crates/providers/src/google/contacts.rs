//! Google Contacts through the People API.
//!
//! A contact can have several labels. Those are the lists here, and the main list holds the contacts
//! without any. What Google reports about changes can be some minutes late.

use std::{collections::HashMap, time::Duration};

use std::sync::Arc;

use almanacc_core::{
    Error, Result, contacts,
    model::{Card, Contact, Detail, PostalAddress},
    provider::{ContactProvider, Pushed},
    storage::{
        ContactChange, Database, NewContactList, RemoteContact, RemoteContactList, ReportScope,
    },
    sync::now,
};
use async_trait::async_trait;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::api::{Api, Failure, Request, list, text};

const POLL: Duration = Duration::from_secs(60);
/// After this time everything is compared again. Google forgets its versions after 7 days.
const COMPARE_AFTER: i64 = 6 * 24 * 3600;
const FIELDS: &str = "names,organizations,emailAddresses,phoneNumbers,addresses,birthdays,\
                      biographies,memberships,metadata";
/// Without it, details from the public profile of a person would mix in.
const SOURCE: &str = "READ_SOURCE_TYPE_CONTACT";
/// Google's name of the group that has every contact.
const EVERYBODY: &str = "contactGroups/myContacts";
/// What Google works out by itself.
const DERIVED: &[&str] = &["metadata", "formattedType", "canonicalForm"];

pub struct GoogleContacts {
    api: Arc<Api>,
}

/// Lists by Google's names of them.
type Lists = HashMap<String, i64>;

impl GoogleContacts {
    pub fn new(api: Arc<Api>) -> Self {
        Self { api }
    }

    fn url(&self, name: &str) -> String {
        format!("{}/{name}", self.api.endpoints.people)
    }

    async fn labels(&self) -> Result<Vec<NewContactList>> {
        let mut found = vec![NewContactList {
            remote_id: EVERYBODY.into(),
            name: "No label".into(),
            is_main: true,
            read_only: false,
        }];
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.url("contactGroups"))
                .query("pageSize", 1000)
                .query("groupFields", "name,groupType");
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            let own = list(&answer["contactGroups"])
                .filter(|group| group["groupType"] == "USER_CONTACT_GROUP");
            found.extend(own.map(label));
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok(found);
            }
        }
    }

    /// All contacts, or those that have changed since `version`, and the new version.
    async fn people(
        &self,
        version: Option<&str>,
    ) -> std::result::Result<(Vec<Value>, String), Failure> {
        let mut found = Vec::new();
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.url("people/me/connections"))
                .query("pageSize", 1000)
                .query("personFields", FIELDS)
                .query("sources", SOURCE)
                .query("requestSyncToken", true);
            if let Some(version) = version {
                request = request.query("syncToken", version);
            }
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            found.extend(list(&answer["connections"]).cloned());
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok((found, text(&answer["nextSyncToken"])));
            }
        }
    }

    async fn sync_people(
        &self,
        database: &Database,
        account_id: i64,
        mut main: RemoteContactList,
        lists: &Lists,
    ) -> Result<bool> {
        let now = now();
        let is_recent = main.compared_at.is_some_and(|at| now - at < COMPARE_AFTER);
        let known = main.synced_to.clone().filter(|_| is_recent);
        let (people, version, complete) = match self.people(known.as_deref()).await {
            Ok((people, version)) => (people, version, known.is_none()),
            // The version is too old.
            Err(failure) if known.is_some() && matches!(failure.status, 400 | 410) => {
                let (people, version) = self.people(None).await?;
                (people, version, true)
            }
            Err(failure) => return Err(failure.into()),
        };
        let mut found = Vec::new();
        let mut removed = Vec::new();
        for person in &people {
            // Contacts that were merged into this one.
            removed.extend(list(&person["metadata"]["previousResourceNames"]).map(text));
            match read(person, account_id, lists) {
                Some(contact) => found.push(contact),
                None => removed.push(text(&person["resourceName"])),
            }
        }
        main.synced_to = Some(version).filter(|version| !version.is_empty());
        if complete {
            main.compared_at = Some(now);
        }
        database.apply_remote_contacts(&main, ReportScope::Account, &found, &removed, complete)
    }

    async fn fetch(&self, name: &str) -> Result<Option<Value>> {
        let request = Request::get(self.url(name))
            .query("personFields", FIELDS)
            .query("sources", SOURCE);
        match self.api.call(request).await {
            Ok(person) if person["metadata"]["deleted"] == true => Ok(None),
            Ok(person) => Ok(Some(person)),
            Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(None),
            Err(failure) => Err(failure.error),
        }
    }

    /// Looks for the contact that an earlier attempt has created without learning of it.
    async fn find_created(
        &self,
        database: &Database,
        change: &ContactChange,
        lists: &Lists,
    ) -> Result<Option<RemoteContact>> {
        if !change.maybe_created {
            return Ok(None);
        }
        let account_id = change.contact.account_id;
        for person in self.people(None).await?.0 {
            if let Some(found) = read(&person, account_id, lists)
                && found.contact.card == change.contact.card
                && !database.knows_contact(account_id, &found.remote_id)?
            {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn create(
        &self,
        database: &Database,
        change: &ContactChange,
        lists: &Lists,
    ) -> Result<Pushed<RemoteContact>> {
        if let Some(created) = self.find_created(database, change, lists).await? {
            return Ok(Pushed::Saved(created));
        }
        let nobody = Contact {
            id: None,
            account_id: change.contact.account_id,
            lists: Vec::new(),
            card: Card::default(),
        };
        let mut body = differences(&nobody, &change.contact, &Value::Null, lists);
        body.entry("memberships")
            .or_insert_with(|| json!([membership(EVERYBODY)]));
        let request = Request::new(Method::POST, self.url("people:createContact"))
            .query("personFields", FIELDS)
            .query("sources", SOURCE)
            .json(&Value::Object(body))
            .once();
        self.api.pace().await;
        match self.api.call(request).await {
            Ok(person) => Ok(saved(&person, change, lists)),
            // The next attempt looks for it.
            Err(Failure {
                error: Error::Unconfirmed,
                ..
            }) => Err(Error::Provider("Google did not confirm the contact".into())),
            Err(failure) => Err(failure.error),
        }
    }

    async fn update(
        &self,
        change: &ContactChange,
        base: &Contact,
        lists: &Lists,
    ) -> Result<Pushed<RemoteContact>> {
        let mut is_first = true;
        loop {
            let Some(person) = self.fetch(&change.remote_id).await? else {
                return Ok(Pushed::Conflict(None));
            };
            let Some(theirs) = read(&person, base.account_id, lists) else {
                return Ok(Pushed::Conflict(None));
            };
            if contacts::clash(&base.card, &change.contact.card, &theirs.contact.card) {
                return Ok(Pushed::Conflict(Some(theirs)));
            }
            let mut body = differences(base, &change.contact, &person, lists);
            if body.is_empty() {
                return Ok(Pushed::Saved(theirs));
            }
            let fields = body.keys().cloned().collect::<Vec<_>>().join(",");
            // Google refuses the change if somebody else was faster.
            let sources: Vec<_> = list(&person["metadata"]["sources"])
                .filter(|source| source["type"] == "CONTACT")
                .collect();
            body.insert("metadata".into(), json!({ "sources": sources }));
            body.insert("etag".into(), person["etag"].clone());
            let url = self.url(&format!("{}:updateContact", change.remote_id));
            let request = Request::new(Method::PATCH, url)
                .query("updatePersonFields", fields)
                .query("personFields", FIELDS)
                .query("sources", SOURCE)
                .json(&Value::Object(body));
            self.api.pace().await;
            match self.api.call(request).await {
                Ok(person) => return Ok(saved(&person, change, lists)),
                Err(failure) if failure.status == 400 && is_first => is_first = false,
                Err(failure) => return Err(failure.error),
            }
        }
    }

    async fn delete(
        &self,
        database: &Database,
        change: &ContactChange,
        lists: &Lists,
    ) -> Result<Pushed<RemoteContact>> {
        let name = match &change.base {
            Some(base) => {
                let Some(person) = self.fetch(&change.remote_id).await? else {
                    return Ok(Pushed::Deleted);
                };
                if let Some(theirs) = read(&person, base.account_id, lists)
                    && theirs.contact.card != base.card
                {
                    return Ok(Pushed::Conflict(Some(theirs)));
                }
                change.remote_id.clone()
            }
            None => match self.find_created(database, change, lists).await? {
                Some(created) => created.remote_id,
                None => return Ok(Pushed::Deleted),
            },
        };
        self.api.pace().await;
        let url = self.url(&format!("{name}:deleteContact"));
        self.remove(Request::new(Method::DELETE, url)).await?;
        Ok(Pushed::Deleted)
    }

    async fn remove(&self, request: Request<'_>) -> Result<()> {
        match self.api.call(request).await {
            Ok(_)
            | Err(Failure {
                error: Error::NotFound,
                ..
            }) => Ok(()),
            Err(failure) => Err(failure.error),
        }
    }
}

fn lists_of(database: &Database, account_id: i64) -> Result<Lists> {
    let lists = database.remote_contact_lists(account_id)?;
    Ok(lists
        .into_iter()
        .map(|list| (list.remote_id, list.id))
        .collect())
}

#[async_trait]
impl ContactProvider for GoogleContacts {
    async fn sync(&self, database: &Database, account_id: i64) -> Result<bool> {
        let labels = self.labels().await?;
        let changed = database.set_remote_contact_lists(account_id, &labels)?;
        let lists = lists_of(database, account_id)?;
        let main = database
            .remote_contact_lists(account_id)?
            .into_iter()
            .find(|list| list.is_main)
            .ok_or(Error::NotFound)?;
        Ok(self.sync_people(database, account_id, main, &lists).await? || changed)
    }

    async fn push(
        &self,
        database: &Database,
        change: &ContactChange,
    ) -> Result<Pushed<RemoteContact>> {
        let lists = lists_of(database, change.contact.account_id)?;
        match &change.base {
            _ if change.deleted => self.delete(database, change, &lists).await,
            Some(base) => self.update(change, base, &lists).await,
            None => self.create(database, change, &lists).await,
        }
    }

    async fn create_list(&self, name: &str) -> Result<NewContactList> {
        let request = Request::new(Method::POST, self.url("contactGroups"))
            .json(&json!({ "contactGroup": { "name": name }, "readGroupFields": "name,groupType" }))
            .once();
        match self.api.call(request).await {
            Err(Failure {
                error: Error::Unconfirmed,
                ..
            }) => Err(Error::Provider("Google did not confirm the label".into())),
            group => Ok(label(&group?)),
        }
    }

    async fn rename_list(&self, remote_id: &str, name: &str) -> Result<()> {
        if remote_id == EVERYBODY {
            return Err(Error::Invalid("this list belongs to Google"));
        }
        let group = self.api.call(Request::get(self.url(remote_id))).await?;
        let body = json!({
            "contactGroup": { "name": name, "etag": group["etag"] },
            "updateGroupFields": "name",
        });
        let request = Request::new(Method::PUT, self.url(remote_id)).json(&body);
        self.api.call(request).await?;
        Ok(())
    }

    async fn delete_list(&self, remote_id: &str) -> Result<()> {
        if remote_id == EVERYBODY {
            return Err(Error::Invalid("this list belongs to Google"));
        }
        let request =
            Request::new(Method::DELETE, self.url(remote_id)).query("deleteContacts", false);
        self.remove(request).await
    }

    fn poll_interval(&self) -> Duration {
        POLL
    }
}

fn label(group: &Value) -> NewContactList {
    NewContactList {
        remote_id: text(&group["resourceName"]),
        name: text(&group["name"]),
        is_main: false,
        read_only: false,
    }
}

fn saved(person: &Value, change: &ContactChange, lists: &Lists) -> Pushed<RemoteContact> {
    let read = read(person, change.contact.account_id, lists);
    read.map_or(Pushed::Conflict(None), Pushed::Saved)
}

fn groups(person: &Value) -> impl Iterator<Item = &str> {
    list(&person["memberships"])
        .filter_map(|item| item["contactGroupMembership"]["contactGroupResourceName"].as_str())
}

fn membership(group: &str) -> Value {
    json!({ "contactGroupMembership": { "contactGroupResourceName": group } })
}

/// Returns `None` for a deleted contact.
fn read(person: &Value, account_id: i64, lists: &Lists) -> Option<RemoteContact> {
    if person["metadata"]["deleted"] == true {
        return None;
    }
    // Google promises no order, but it says which one is the first.
    let details = |name: &str| {
        let mut items: Vec<_> = list(&person[name]).collect();
        items.sort_by_key(|item| item["metadata"]["primary"] != true);
        items.into_iter().map(detail).collect()
    };
    let name = &person["names"][0];
    let company = &person["organizations"][0];
    let date = &person["birthdays"][0]["date"];
    let birthday = match (
        date["year"].as_i64().unwrap_or(0),
        date["month"].as_i64().unwrap_or(0),
        date["day"].as_i64().unwrap_or(0),
    ) {
        (_, 0, _) | (_, _, 0) => None,
        (0, month, day) => Some(format!("--{month:02}-{day:02}")),
        (year, month, day) => Some(format!("{year:04}-{month:02}-{day:02}")),
    };
    let mut card = Card {
        given_name: text(&name["givenName"]),
        middle_name: text(&name["middleName"]),
        family_name: text(&name["familyName"]),
        company: text(&company["name"]),
        job_title: text(&company["title"]),
        emails: details("emailAddresses"),
        phones: details("phoneNumbers"),
        addresses: list(&person["addresses"]).map(address).collect(),
        birthday,
        notes: text(&person["biographies"][0]["value"]),
    };
    card.tidy();
    Some(RemoteContact {
        remote_id: text(&person["resourceName"]),
        etag: text(&person["etag"]),
        contact: Contact {
            id: None,
            account_id,
            lists: groups(person)
                .filter_map(|group| lists.get(group).copied())
                .collect(),
            card,
        },
    })
}

fn detail(item: &Value) -> Detail {
    Detail {
        label: text(&item["type"]).trim().to_owned(),
        value: text(&item["value"]).trim().to_owned(),
    }
}

fn address(item: &Value) -> PostalAddress {
    let part = |name: &str| text(&item[name]).trim().to_owned();
    let mut address = PostalAddress {
        label: part("type"),
        street: part("streetAddress"),
        city: part("city"),
        region: part("region"),
        postal_code: part("postalCode"),
        country: part("country"),
    };
    let is_plain = PostalAddress {
        label: address.label.clone(),
        ..PostalAddress::default()
    } == address;
    if is_plain {
        // Google was not able to take it apart.
        address.street = part("formattedValue");
    }
    address
}

/// An item as Google has it, without what Google works out by itself.
fn cleaned(item: &Value) -> Map<String, Value> {
    let mut item = item.as_object().cloned().unwrap_or_default();
    item.retain(|name, _| !DERIVED.contains(&name.as_str()));
    item
}

/// Replaces the details of one kind. Those that stay keep everything that Google knows about them.
fn details<T: PartialEq>(
    old: &Value,
    wanted: &[T],
    read: impl Fn(&Value) -> T,
    label: impl Fn(&T) -> &str,
    write: impl Fn(&T, &mut Map<String, Value>),
) -> Value {
    let mut left: Vec<_> = list(old).collect();
    let mut new: Vec<Option<Value>> = wanted
        .iter()
        .map(|item| {
            let same = left.iter().position(|old| read(old) == *item)?;
            Some(Value::Object(cleaned(left.remove(same))))
        })
        .collect();
    for (place, item) in new.iter_mut().zip(wanted) {
        if place.is_some() {
            continue;
        }
        let similar = left.iter().position(|old| label(&read(old)) == label(item));
        let mut value = similar.map_or_else(Map::new, |index| cleaned(left.remove(index)));
        if !label(item).is_empty() {
            value.insert("type".into(), json!(label(item)));
        }
        write(item, &mut value);
        *place = Some(Value::Object(value));
    }
    json!(new)
}

/// The fields of Google that turn `from` into `to`. `person` is what Google has now.
fn differences(from: &Contact, to: &Contact, person: &Value, lists: &Lists) -> Map<String, Value> {
    let mut body = Map::new();
    let mut set = |name: &str, value: Value| {
        body.insert(name.into(), value);
    };
    let (old, new) = (&from.card, &to.card);
    let first = |name: &str| cleaned(&person[name][0]);
    if (&old.given_name, &old.middle_name, &old.family_name)
        != (&new.given_name, &new.middle_name, &new.family_name)
    {
        let mut name = first("names");
        for derived in ["displayName", "displayNameLastFirst", "unstructuredName"] {
            name.remove(derived);
        }
        name.insert("givenName".into(), json!(new.given_name));
        name.insert("middleName".into(), json!(new.middle_name));
        name.insert("familyName".into(), json!(new.family_name));
        name.retain(|_, value| value != "");
        set(
            "names",
            if name.is_empty() {
                json!([])
            } else {
                json!([name])
            },
        );
    }
    if (&old.company, &old.job_title) != (&new.company, &new.job_title) {
        let mut company = first("organizations");
        company.insert("name".into(), json!(new.company));
        company.insert("title".into(), json!(new.job_title));
        company.retain(|_, value| value != "");
        let others = list(&person["organizations"]).skip(1);
        let all: Vec<_> = Some(company)
            .into_iter()
            .chain(others.map(cleaned))
            .filter(|company| !company.is_empty())
            .collect();
        set("organizations", json!(all));
    }
    let plain = |item: &Detail, value: &mut Map<String, Value>| {
        value.insert("value".into(), json!(item.value));
    };
    for (name, old, new) in [
        ("emailAddresses", &old.emails, &new.emails),
        ("phoneNumbers", &old.phones, &new.phones),
    ] {
        if old != new {
            let mut value = details(&person[name], new, detail, |item| &item.label, plain);
            if new.len() > 1 {
                value[0]["metadata"] = json!({ "sourcePrimary": true });
            }
            set(name, value);
        }
    }
    if old.addresses != new.addresses {
        let write = |item: &PostalAddress, value: &mut Map<String, Value>| {
            for derived in ["formattedValue", "countryCode"] {
                value.remove(derived);
            }
            for (name, text) in [
                ("streetAddress", &item.street),
                ("city", &item.city),
                ("region", &item.region),
                ("postalCode", &item.postal_code),
                ("country", &item.country),
            ] {
                value.insert(name.into(), json!(text));
            }
            value.retain(|_, text| text != "");
        };
        let old = &person["addresses"];
        let value = details(old, &new.addresses, address, |item| &item.label, write);
        set("addresses", value);
    }
    if old.birthday != new.birthday {
        let date = new.birthday.as_deref().and_then(|day| {
            let (year, rest) = match day.strip_prefix("--") {
                Some(rest) => (0, rest),
                None => (day.get(..4)?.parse::<i32>().ok()?, day.get(5..)?),
            };
            let (month, day) = rest.split_once('-')?;
            let (month, day): (u32, u32) = (month.parse().ok()?, day.parse().ok()?);
            Some(json!({ "year": year, "month": month, "day": day }))
        });
        let days: Vec<_> = date
            .map(|date| json!({ "date": date }))
            .into_iter()
            .collect();
        set("birthdays", json!(days));
    }
    if old.notes != new.notes {
        let notes = json!({ "value": new.notes, "contentType": "TEXT_PLAIN" });
        let notes = if new.notes.is_empty() {
            json!([])
        } else {
            json!([notes])
        };
        set("biographies", notes);
    }
    if from.lists != to.lists {
        let is_in = |contact: &Contact, group: &str| {
            let list = lists.get(group);
            list.is_some_and(|list| contact.lists.contains(list))
        };
        let mut all: Vec<_> = groups(person)
            .filter(|group| *group == EVERYBODY || !is_in(from, group) || is_in(to, group))
            .collect();
        for group in lists.keys() {
            if is_in(to, group) && !all.contains(&group.as_str()) {
                all.push(group);
            }
        }
        // A contact without this one is not shown among the contacts at all.
        if !all.contains(&EVERYBODY) {
            all.push(EVERYBODY);
        }
        let all: Vec<_> = all.into_iter().map(membership).collect();
        set("memberships", json!(all));
    }
    body
}
