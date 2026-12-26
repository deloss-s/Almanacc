//! A small stand-in for Google: the sign-in, Gmail, Google Calendar, Google Tasks and Google
//! Contacts, as far as the app uses them.
//! It keeps everything in memory and knows only invented data.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard},
};

use almanacc_providers::google::Endpoints;
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use reqwest::Url;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

pub const ADDRESS: &str = "me@example.com";
pub const CLIENT: &str = r#"{"installed":{"client_id":"1.apps.googleusercontent.com","client_secret":"made-up","redirect_uris":["http://localhost"]}}"#;
const MAIL: &str = "https://mail.google.com/";
const CALENDAR: &str = "https://www.googleapis.com/auth/calendar";
const TASKS: &str = "https://www.googleapis.com/auth/tasks";
const CONTACTS: &str = "https://www.googleapis.com/auth/contacts";

pub struct Google {
    pub base: String,
    pub state: Arc<Mutex<State>>,
}

#[derive(Clone)]
pub struct Letter {
    pub thread: String,
    pub labels: Vec<String>,
    pub raw: String,
    date: i64,
}

#[derive(Default)]
pub struct State {
    /// Counts everything that happens. It also makes identifiers and versions.
    clock: u64,
    pub letters: BTreeMap<String, Letter>,
    history: Vec<(u64, Value)>,
    /// The history before this is gone.
    pub history_from: u64,
    pub labels: BTreeMap<String, String>,
    pub drafts: BTreeMap<String, String>,
    /// By calendar and identifier, with the time of the last change.
    pub events: BTreeMap<(String, String), (u64, Value)>,
    /// By list and identifier.
    pub tasks: BTreeMap<(String, String), Value>,
    /// By name, with the time of the last change.
    pub people: BTreeMap<String, (u64, Value)>,
    /// Labels of contacts.
    pub groups: Vec<Value>,
    /// The user's list of calendars.
    pub calendars: Vec<Value>,
    pub task_lists: Vec<Value>,
    /// Sync tokens from before this are not accepted.
    pub tokens_from: u64,
    pub scopes: String,
    pub address: String,
    /// The access was taken back.
    pub revoked: bool,
    /// The user signed in before the app asked for the right to delete mail for good.
    pub old_sign_in: bool,
    /// Carries out the next upload or new task but does not answer.
    pub lose_answer: bool,
    /// Closes the connection of so many requests without reading them.
    pub hang_ups: usize,
    challenges: HashMap<String, String>,
    pub requests: Vec<String>,
}

struct Request {
    method: String,
    path: Vec<String>,
    query: HashMap<String, String>,
    labels: Vec<String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

type Answer = (u16, Value);

impl State {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    pub fn put_letter(&mut self, labels: &[&str], raw: &str, date: i64) -> String {
        let number = self.tick();
        let id = format!("{:016x}", 0x1900_0000_0000_0000_u64 + number);
        let letter = Letter {
            thread: id.clone(),
            labels: labels.iter().map(|label| (*label).to_owned()).collect(),
            raw: raw.to_owned(),
            date,
        };
        self.letters.insert(id.clone(), letter);
        self.note("messagesAdded", &id);
        id
    }

    fn note(&mut self, kind: &str, id: &str) {
        let at = self.tick();
        let mut entry = json!({ "message": { "id": id } });
        if kind == "labelsAdded" {
            entry["labelIds"] = json!(self.letters[id].labels);
        }
        self.history.push((at, json!({ kind: [entry] })));
    }

    pub fn relabel(&mut self, id: &str, add: &[&str], remove: &[&str]) {
        let letter = self.letters.get_mut(id).unwrap();
        letter
            .labels
            .retain(|label| !remove.contains(&label.as_str()));
        for label in add {
            if !letter.labels.iter().any(|other| other == label) {
                letter.labels.push((*label).to_owned());
            }
        }
        self.note("labelsAdded", id);
    }

    pub fn drop_letter(&mut self, id: &str) {
        self.letters.remove(id);
        self.drafts.retain(|_, letter| letter != id);
        self.note("messagesDeleted", id);
    }

    pub fn put_event(&mut self, calendar: &str, id: &str, changes: &Value) -> Value {
        let at = self.tick();
        let key = (calendar.to_owned(), id.to_owned());
        let entry = self.events.entry(key).or_insert_with(|| {
            let new = json!({
                "id": id, "status": "confirmed", "reminders": { "useDefault": true }
            });
            (at, new)
        });
        entry.0 = at;
        merge(&mut entry.1, changes);
        entry.1["etag"] = json!(format!("\"{at}\""));
        entry.1.clone()
    }

    fn show_event(&mut self, calendar: &str, id: &str) -> Answer {
        let key = (calendar.to_owned(), id.to_owned());
        (200, self.events[&key].1.clone())
    }

    /// Makes the dates of a series from its rules. Those that were changed or cancelled stay, unless
    /// the series no longer has them.
    fn expand(&mut self, calendar: &str, id: &str) {
        let (_, master) = self.show_event(calendar, id);
        let zone: chrono_tz::Tz = master["start"]["timeZone"]
            .as_str()
            .map_or(chrono_tz::UTC, |zone| zone.parse().unwrap());
        let mut wanted = std::collections::BTreeMap::new();
        if master["status"] != "cancelled" && !master["recurrence"].is_null() {
            let local = |name: &str| {
                let text = master[name]["dateTime"].as_str().unwrap();
                let at = chrono::DateTime::parse_from_rfc3339(text).unwrap();
                at.with_timezone(&zone).naive_local()
            };
            let (start, length) = (local("start"), local("end") - local("start"));
            let lines = master["recurrence"].as_array().unwrap().iter();
            let lines: Vec<_> = lines.map(|line| line.as_str().unwrap()).collect();
            let start = start.format("%Y%m%dT%H%M%S");
            let text = format!("DTSTART;TZID={zone}:{start}\n{}", lines.join("\n"));
            let set: rrule::RRuleSet = text.parse().unwrap();
            for at in set.all(1000).dates {
                let time = |at: chrono::DateTime<rrule::Tz>| json!({ "dateTime": at.to_rfc3339(), "timeZone": zone.name() });
                let name = at.naive_utc().format("%Y%m%dT%H%M%SZ");
                let part = json!({ "recurringEventId": id, "originalStartTime": time(at),
                                   "start": time(at), "end": time(at + length) });
                wanted.insert(format!("{id}_{name}"), part);
            }
        }
        let known = self.events.iter().filter(|((of, _), (_, item))| {
            of == calendar && item["recurringEventId"] == id && item["status"] != "cancelled"
        });
        let known: Vec<_> = known.map(|((_, id), _)| id.clone()).collect();
        for old in known.iter().filter(|old| !wanted.contains_key(*old)) {
            self.put_event(
                calendar,
                old,
                &json!({ "status": "cancelled", "byRule": true }),
            );
        }
        for (name, mut part) in wanted {
            for field in [
                "summary",
                "description",
                "location",
                "attendees",
                "reminders",
            ] {
                part[field] = master[field].clone();
            }
            let known = self.events.get(&(calendar.to_owned(), name.clone()));
            if known.is_none_or(|(_, item)| item["byRule"] == true) {
                part["status"] = json!("confirmed");
                part["byRule"] = Value::Null;
                self.put_event(calendar, &name, &part);
            }
        }
    }

    /// Letters with a header or text, for looking at what has arrived.
    pub fn find(&self, text: &str) -> Vec<Letter> {
        let found = self.letters.values().filter(|l| l.raw.contains(text));
        found.cloned().collect()
    }

    fn token(&mut self, form: &HashMap<String, String>) -> Answer {
        if form["client_secret"] != "made-up" {
            return (401, json!({ "error": "invalid_client" }));
        }
        if form["grant_type"] == "refresh_token" {
            return if self.revoked {
                (400, json!({ "error": "invalid_grant" }))
            } else {
                (200, json!({ "access_token": "access", "expires_in": 3600 }))
            };
        }
        let digest =
            aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, form["code_verifier"].as_bytes());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(digest);
        if self.challenges.remove(&form["code"]) != Some(challenge) {
            return (400, json!({ "error": "invalid_grant" }));
        }
        self.revoked = false;
        let claims = json!({ "email": self.address, "name": "Mia Example" }).to_string();
        let claims = BASE64_URL_SAFE_NO_PAD.encode(claims);
        let answer = json!({
            "access_token": "access",
            "expires_in": 3600,
            "refresh_token": "refresh",
            "scope": self.scopes,
            "id_token": format!("e30.{claims}.x"),
        });
        (200, answer)
    }

    fn gmail(&mut self, request: &Request) -> Answer {
        let path: Vec<_> = request.path.iter().map(String::as_str).collect();
        match (request.method.as_str(), path.as_slice()) {
            ("GET", ["profile"]) => (200, json!({ "historyId": self.clock.to_string() })),
            ("GET", ["labels"]) => {
                let mut labels = vec![json!({ "id": "INBOX", "name": "INBOX", "type": "system" })];
                for (id, name) in &self.labels {
                    labels.push(json!({ "id": id, "name": name, "type": "user" }));
                }
                (200, json!({ "labels": labels }))
            }
            ("POST", ["labels"]) | ("PATCH", ["labels", _]) => {
                let body: Value = serde_json::from_slice(&request.body).unwrap();
                let name = body["name"].as_str().unwrap().to_owned();
                if self.labels.values().any(|other| *other == name) {
                    let error = json!({ "message": "Label name exists or conflicts" });
                    return (409, json!({ "error": error }));
                }
                let new = || format!("Label_new_{name}");
                let id = path.get(1).map_or_else(new, |id| (*id).to_owned());
                self.labels.insert(id.clone(), name);
                (200, json!({ "id": id }))
            }
            ("DELETE", ["labels", id]) => {
                self.labels.remove(*id);
                for letter in self.letters.values_mut() {
                    letter.labels.retain(|label| label != id);
                }
                (204, Value::Null)
            }
            ("GET", ["messages"]) => self.list(request),
            ("GET", ["messages", id]) => match self.letters.get(*id) {
                Some(letter) => (200, show(id, letter, &request.query["format"])),
                None => (404, json!({})),
            },
            ("POST", ["messages", "batchDelete"]) => {
                if self.old_sign_in {
                    let details = json!([{ "reason": "ACCESS_TOKEN_SCOPE_INSUFFICIENT" }]);
                    let error = json!({ "message": "insufficient scopes", "details": details });
                    return (403, json!({ "error": error }));
                }
                let body: Value = serde_json::from_slice(&request.body).unwrap();
                for id in body["ids"].as_array().unwrap() {
                    self.drop_letter(id.as_str().unwrap());
                }
                (204, Value::Null)
            }
            ("POST", ["messages", id, "modify"]) => {
                let body: Value = serde_json::from_slice(&request.body).unwrap();
                if !self.letters.contains_key(*id) {
                    return (404, json!({}));
                }
                let names = |list: &Value| -> Vec<String> {
                    let list = list.as_array().unwrap();
                    list.iter().map(|v| v.as_str().unwrap().into()).collect()
                };
                let (add, remove) = (names(&body["addLabelIds"]), names(&body["removeLabelIds"]));
                let borrowed = |list: &[String]| -> Vec<&'static str> {
                    // Tests are short, so leaking a few names does no harm.
                    list.iter().map(|name| &*name.clone().leak()).collect()
                };
                self.relabel(id, &borrowed(&add), &borrowed(&remove));
                (200, json!({}))
            }
            ("GET", ["history"]) => {
                let from: u64 = request.query["startHistoryId"].parse().unwrap();
                if from < self.history_from {
                    return (404, json!({}));
                }
                let news = self.history.iter().filter(|(at, _)| *at > from);
                let news: Vec<_> = news.map(|(_, entry)| entry).collect();
                let answer = json!({ "history": news, "historyId": self.clock.to_string() });
                (200, answer)
            }
            ("GET", ["drafts"]) => {
                let drafts: Vec<_> = self
                    .drafts
                    .iter()
                    .map(|(id, letter)| json!({ "id": id, "message": { "id": letter } }))
                    .collect();
                (200, json!({ "drafts": drafts }))
            }
            ("DELETE", ["drafts", id]) => match self.drafts.remove(*id) {
                Some(letter) => {
                    self.drop_letter(&letter);
                    (204, Value::Null)
                }
                None => (404, json!({})),
            },
            _ => panic!("{} {path:?}", request.method),
        }
    }

    fn list(&self, request: &Request) -> Answer {
        let query = request.query.get("q").cloned().unwrap_or_default();
        let everywhere = request.query["includeSpamTrash"] == "true";
        let fits = |letter: &Letter| {
            let has = |label: &str| letter.labels.iter().any(|other| other == label);
            query.split(' ').all(|term| match term.split_once(':') {
                Some(("before", at)) => letter.date < at.parse().unwrap(),
                Some(("newer_than", _)) => {
                    letter.date > chrono::Utc::now().timestamp() - 90 * 86_400
                }
                Some(("larger", size)) => letter.raw.len() > size.parse().unwrap(),
                Some(("in", place)) => has(&place.to_uppercase()),
                Some(("rfc822msgid", id)) => {
                    letter.raw.contains(&format!("\r\nMessage-ID: <{id}>"))
                }
                _ => letter.raw.contains(term.trim_matches('"')),
            }) && request.labels.iter().all(|label| has(label))
                && (everywhere || !has("TRASH") && !has("SPAM"))
        };
        let mut found: Vec<_> = self.letters.iter().filter(|(_, l)| fits(l)).collect();
        found.sort_by_key(|(_, letter)| -letter.date);
        let limit = request.query["maxResults"].parse().unwrap();
        let found: Vec<_> = found
            .iter()
            .take(limit)
            .map(|(id, _)| json!({ "id": id }))
            .collect();
        (200, json!({ "messages": found }))
    }

    fn upload(&mut self, request: &Request) -> Answer {
        let body = String::from_utf8(request.body.clone()).unwrap();
        let boundary = body.lines().next().unwrap().to_owned();
        let parts: Vec<_> = body.split(&boundary).collect();
        let content = |part: &str| part.split_once("\r\n\r\n").unwrap().1.trim_end().to_owned();
        let (meta, raw) = (content(parts[1]), content(parts[2]));
        let meta: Value = serde_json::from_str(&meta).unwrap();
        let is_draft = request.path[0] == "drafts";
        let meta = if is_draft { &meta["message"] } else { &meta };
        let now = chrono::Utc::now().timestamp();
        // Google gives a sent message an identifier of its own. The worst case is tested here.
        let raw = if is_draft {
            raw
        } else {
            let number = self.tick();
            let lines = raw.split("\r\n").map(|line| {
                if line.starts_with("Message-ID:") {
                    format!("Message-ID: <real{number}@mail.example>")
                } else {
                    line.to_owned()
                }
            });
            lines.collect::<Vec<_>>().join("\r\n")
        };
        let id = self.put_letter(&[if is_draft { "DRAFT" } else { "SENT" }], &raw, now);
        if let Some(thread) = meta["threadId"].as_str() {
            assert!(self.letters.values().any(|letter| letter.thread == thread));
            self.letters.get_mut(&id).unwrap().thread = thread.to_owned();
        }
        let message = json!({ "id": id, "threadId": self.letters[&id].thread });
        if is_draft {
            let draft = format!("r{}", self.tick());
            self.drafts.insert(draft.clone(), id);
            return (200, json!({ "id": draft, "message": message }));
        }
        (200, message)
    }

    fn calendar(&mut self, request: &Request) -> Answer {
        let path: Vec<_> = request.path.iter().map(String::as_str).collect();
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        if path == ["users", "me", "calendarList"] {
            return (200, json!({ "items": self.calendars }));
        }
        if let ["users", "me", "calendarList", id] | ["calendars", id] = path.as_slice() {
            let Some(index) = self.calendars.iter().position(|entry| entry["id"] == *id) else {
                return (404, json!({}));
            };
            // The calendar itself is only for its owner.
            if path[0] == "calendars" && self.calendars[index]["accessRole"] != "owner" {
                return (403, json!({}));
            }
            match request.method.as_str() {
                "DELETE" => {
                    self.calendars.remove(index);
                    return (204, Value::Null);
                }
                "PATCH" => {
                    for (name, value) in body.as_object().unwrap() {
                        self.calendars[index][name] = value.clone();
                    }
                }
                _ => {}
            }
            return (200, self.calendars[index].clone());
        }
        if path == ["calendars"] {
            let id = format!("made{}@group.calendar.google.com", self.tick());
            let entry = json!({ "id": id, "summary": body["summary"], "accessRole": "owner",
                                "backgroundColor": "#8430ce", "selected": true });
            self.calendars.push(entry.clone());
            return (200, entry);
        }
        let ["calendars", calendar, "events", rest @ ..] = path.as_slice() else {
            panic!("{path:?}");
        };
        let calendar = (*calendar).to_owned();
        if let ("GET", []) = (request.method.as_str(), rest) {
            if request.query["singleEvents"] == "false" {
                let items = self.events.iter().filter(|((of, _), (_, item))| {
                    *of == calendar
                        && (item["status"] != "cancelled"
                            || item["recurringEventId"] != Value::Null)
                });
                let items: Vec<_> = items.map(|(_, (_, item))| item.clone()).collect();
                return (200, json!({ "items": items }));
            }
            let from: u64 = match request.query.get("syncToken") {
                Some(token) => token.parse().unwrap(),
                None => 0,
            };
            if from > 0 && from < self.tokens_from {
                return (410, json!({}));
            }
            let items = self.events.iter().filter(|((of, _), (at, item))| {
                *of == calendar
                    && *at > from
                    && item["recurrence"].is_null()
                    && (from > 0 || item["status"] != "cancelled")
            });
            let items: Vec<_> = items.map(|(_, (_, item))| item.clone()).collect();
            let token = self.clock.to_string();
            return (200, json!({ "items": items, "nextSyncToken": token }));
        }
        if rest == ["import"] {
            let id = format!("i{}", self.tick());
            assert!(body["start"]["timeZone"].is_string() || body["start"]["date"].is_string());
            let created = self.put_event(&calendar, &id, &body);
            for rule in body["recurrence"].as_array().into_iter().flatten() {
                // Enough for the tests: each day at the same time in winter.
                let Some(count) = rule
                    .as_str()
                    .unwrap()
                    .strip_prefix("RRULE:FREQ=DAILY;COUNT=")
                else {
                    continue;
                };
                let time = |name: &str, day: i64| {
                    let at = body[name]["dateTime"].as_str().unwrap();
                    let at = chrono::DateTime::parse_from_rfc3339(at).unwrap();
                    let at = at + chrono::TimeDelta::days(day);
                    json!({ "dateTime": at.to_rfc3339() })
                };
                for day in 0..count.parse().unwrap() {
                    let part = json!({ "recurringEventId": id, "summary": body["summary"],
                        "originalStartTime": time("start", day),
                        "start": time("start", day), "end": time("end", day) });
                    self.put_event(&calendar, &format!("{id}_{day}"), &part);
                }
            }
            return (200, created);
        }
        if let [series, "instances"] = rest {
            let items = self.events.values().map(|(_, item)| item);
            let items: Vec<_> = items
                .filter(|item| item["recurringEventId"] == **series)
                .collect();
            return (200, json!({ "items": items }));
        }
        if rest.is_empty() {
            let id = body["id"].as_str().unwrap().to_owned();
            if self.events.contains_key(&(calendar.clone(), id.clone())) {
                return (409, json!({}));
            }
            self.put_event(&calendar, &id, &body);
            self.expand(&calendar, &id);
            return self.show_event(&calendar, &id);
        }
        let key = (calendar.clone(), rest[0].to_owned());
        let Some((_, item)) = self.events.get(&key).cloned() else {
            return (404, json!({}));
        };
        if let Some(etag) = request.headers.get("if-match")
            && item["etag"] != **etag
        {
            return (412, json!({}));
        }
        let gone = json!({ "status": "cancelled" });
        match (request.method.as_str(), rest) {
            ("GET", [_]) => (200, item),
            _ if item["status"] == "cancelled" => (410, json!({})),
            ("PATCH", [id]) if body["summary"] != "refuse" => {
                self.put_event(&calendar, id, &body);
                if body.get("recurrence").is_some() {
                    self.expand(&calendar, id);
                }
                self.show_event(&calendar, id)
            }
            ("PATCH", _) => (400, json!({ "error": { "message": "no such title" } })),
            ("DELETE", [id]) => {
                self.put_event(&calendar, id, &gone);
                self.expand(&calendar, id);
                (204, Value::Null)
            }
            ("POST", [id, "move"]) => {
                self.put_event(&calendar, id, &gone);
                let target = request.query["destination"].clone();
                (200, self.put_event(&target, id, &item))
            }
            other => panic!("{other:?}"),
        }
    }
}

impl State {
    pub fn put_task(&mut self, list: &str, id: &str, changes: &Value) -> Value {
        let at = self.tick();
        let key = (list.to_owned(), id.to_owned());
        let entry = self.tasks.entry(key).or_insert_with(|| {
            // Google leaves out what is empty.
            json!({ "id": id, "status": "needsAction" })
        });
        merge(entry, changes);
        entry["etag"] = json!(format!("\"{at}\""));
        entry["updated"] = json!(task_time(at));
        entry.clone()
    }

    fn tasks(&mut self, request: &Request) -> Answer {
        let path: Vec<_> = request.path.iter().map(String::as_str).collect();
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        if path == ["users", "@me", "lists"] {
            if request.method == "POST" {
                let list = json!({ "id": format!("list{}", self.tick()), "title": body["title"] });
                self.task_lists.push(list.clone());
                return (200, list);
            }
            return (200, json!({ "items": self.task_lists }));
        }
        if let ["users", "@me", "lists", id] = path.as_slice() {
            let id = if *id == "@default" { "list1" } else { *id };
            let Some(index) = self.task_lists.iter().position(|list| list["id"] == id) else {
                return (404, json!({}));
            };
            match request.method.as_str() {
                "DELETE" => {
                    self.task_lists.remove(index);
                    return (204, Value::Null);
                }
                "PATCH" => self.task_lists[index]["title"] = body["title"].clone(),
                _ => {}
            }
            return (200, self.task_lists[index].clone());
        }
        let ["lists", list, "tasks", rest @ ..] = path.as_slice() else {
            panic!("{path:?}");
        };
        let list = (*list).to_owned();
        match (request.method.as_str(), rest) {
            ("GET", []) => {
                let query = &request.query;
                let since = query.get("updatedMin").cloned().unwrap_or_default();
                let with_deleted = query.get("showDeleted").is_some_and(|v| v == "true");
                let items = self.tasks.iter().filter(|((of, _), item)| {
                    *of == list
                        && *item["updated"].as_str().unwrap() >= *since
                        && (with_deleted || item["deleted"] != true)
                });
                let items: Vec<_> = items.map(|(_, item)| item.clone()).collect();
                return (200, json!({ "items": items }));
            }
            ("POST", []) => {
                let id = format!("task{}", self.tick());
                return (200, self.put_task(&list, &id, &body));
            }
            _ => {}
        }
        let id = rest[0].to_owned();
        let Some(item) = self.tasks.get(&(list.clone(), id.clone())).cloned() else {
            return (404, json!({}));
        };
        match (request.method.as_str(), rest) {
            ("GET", [_]) => (200, item),
            _ if item["deleted"] == true => (404, json!({})),
            ("PATCH", [_]) if body["title"] != "refuse" => (200, self.put_task(&list, &id, &body)),
            ("PATCH", _) => (400, json!({ "error": { "message": "no such title" } })),
            ("DELETE", [_]) => {
                self.put_task(&list, &id, &json!({ "deleted": true }));
                (204, Value::Null)
            }
            ("POST", [_, "move"]) => {
                self.put_task(&list, &id, &json!({ "deleted": true }));
                let target = request.query["destinationTasklist"].clone();
                (200, self.put_task(&target, &id, &item))
            }
            other => panic!("{other:?}"),
        }
    }
}

impl State {
    pub fn put_person(&mut self, name: &str, changes: &Value) -> Value {
        let at = self.tick();
        let new = || {
            (
                at,
                json!({ "resourceName": name, "memberships": [group("myContacts")] }),
            )
        };
        let (changed_at, person) = self.people.entry(name.to_owned()).or_insert_with(new);
        *changed_at = at;
        for (field, value) in changes.as_object().unwrap() {
            // The real one replaces whole fields, too.
            person[field] = value.clone();
            // Google shows the first one by this mark and not by the order.
            for item in person[field].as_array_mut().into_iter().flatten() {
                if item["metadata"]["sourcePrimary"] == true {
                    item["metadata"]["primary"] = json!(true);
                }
            }
        }
        person["etag"] = json!(format!("%{at}"));
        person["metadata"]["sources"] =
            json!([{ "type": "CONTACT", "id": name, "etag": format!("#{at}") }]);
        person.clone()
    }

    fn people(&mut self, request: &Request) -> Answer {
        let path: Vec<_> = request.path.iter().map(String::as_str).collect();
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        let checked = |body: &Value| {
            let groups = body["memberships"].as_array();
            assert!(groups.is_none_or(|groups| !groups.is_empty()));
            for field in ["names", "biographies", "birthdays"] {
                assert!(body[field].as_array().is_none_or(|items| items.len() < 2));
            }
        };
        match (request.method.as_str(), path.as_slice()) {
            ("GET", ["contactGroups"]) => {
                let mut all = vec![json!({ "resourceName": "contactGroups/myContacts",
                    "name": "myContacts", "groupType": "SYSTEM_CONTACT_GROUP" })];
                all.extend(self.groups.clone());
                (200, json!({ "contactGroups": all }))
            }
            ("POST", ["contactGroups"]) => {
                let name = &body["contactGroup"]["name"];
                if self.groups.iter().any(|group| group["name"] == *name) {
                    let error = json!({ "message": "Contact group name already exists." });
                    return (409, json!({ "error": error }));
                }
                let new = json!({ "resourceName": format!("contactGroups/g{}", self.tick()),
                    "etag": "e", "name": name, "groupType": "USER_CONTACT_GROUP" });
                self.groups.push(new.clone());
                (200, new)
            }
            (method, ["contactGroups", id]) => {
                let name = format!("contactGroups/{id}");
                let index = self.groups.iter().position(|g| g["resourceName"] == name);
                let Some(index) = index else {
                    return (404, json!({}));
                };
                match method {
                    "PUT" => {
                        assert_eq!(body["contactGroup"]["etag"], "e");
                        self.groups[index]["name"] = body["contactGroup"]["name"].clone();
                    }
                    "DELETE" => {
                        assert_eq!(request.query["deleteContacts"], "false");
                        self.groups.remove(index);
                        for (_, person) in self.people.values_mut() {
                            let groups = person["memberships"].as_array_mut().unwrap();
                            groups.retain(|item| *item != group(id));
                        }
                        return (200, json!({}));
                    }
                    _ => {}
                }
                (200, self.groups[index].clone())
            }
            ("GET", ["people", "me", "connections"]) => {
                assert_eq!(request.query["requestSyncToken"], "true");
                let from = request.query.get("syncToken");
                let from: u64 = from.map_or(0, |token| token.parse().unwrap());
                if from > 0 && from < self.tokens_from {
                    let error = json!({ "message": "Sync token is expired.",
                        "details": [{ "reason": "EXPIRED_SYNC_TOKEN" }] });
                    return (400, json!({ "error": error }));
                }
                let found = self.people.values().filter(|(at, person)| {
                    *at > from && (from > 0 || person["metadata"]["deleted"] != true)
                });
                let found: Vec<_> = found.map(|(_, person)| person.clone()).collect();
                let token = self.clock.to_string();
                (200, json!({ "connections": found, "nextSyncToken": token }))
            }
            ("POST", ["people:createContact"]) => {
                checked(&body);
                let name = format!("people/c{}", self.tick());
                (200, self.put_person(&name, &body))
            }
            (method, ["people", id]) => {
                let (id, action) = id.split_once(':').unwrap_or((id, ""));
                let name = format!("people/{id}");
                let person = self.people.get(&name).map(|(_, person)| person.clone());
                let Some(person) = person.filter(|p| p["metadata"]["deleted"] != true) else {
                    return (404, json!({}));
                };
                match (method, action) {
                    ("GET", "") => (200, person),
                    ("DELETE", "deleteContact") => {
                        self.put_person(&name, &json!({ "metadata": { "deleted": true } }));
                        (200, json!({}))
                    }
                    ("PATCH", "updateContact") => {
                        checked(&body);
                        let source = &body["metadata"]["sources"][0];
                        if source["etag"] != person["metadata"]["sources"][0]["etag"] {
                            let error = json!({ "message": "failedPrecondition" });
                            return (400, json!({ "error": error }));
                        }
                        let mut changes = json!({});
                        for field in request.query["updatePersonFields"].split(',') {
                            changes[field] = body[field].clone();
                        }
                        (200, self.put_person(&name, &changes))
                    }
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
    }
}

pub fn group(id: &str) -> Value {
    json!({ "contactGroupMembership": {
        "contactGroupResourceName": format!("contactGroups/{id}") } })
}

fn task_time(at: u64) -> String {
    let time = chrono::DateTime::from_timestamp(1_790_000_000 + i64::try_from(at).unwrap(), 0);
    let time = time.unwrap();
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Like Google's PATCH: `null` removes a field, objects are merged, everything else is replaced.
fn merge(target: &mut Value, changes: &Value) {
    let (Some(target), Some(changes)) = (target.as_object_mut(), changes.as_object()) else {
        return;
    };
    for (name, value) in changes {
        if value.is_null() {
            target.remove(name);
        } else if value.is_object() {
            let inner = target.entry(name.clone()).or_insert_with(|| json!({}));
            merge(inner, value);
        } else {
            target.insert(name.clone(), value.clone());
        }
    }
}

fn show(id: &str, letter: &Letter, format: &str) -> Value {
    let headers: Vec<_> = letter
        .raw
        .split("\r\n")
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    let mut answer = json!({
        "id": id,
        "threadId": letter.thread,
        "labelIds": letter.labels,
        "internalDate": (letter.date * 1000).to_string(),
        "sizeEstimate": letter.raw.len(),
        "payload": { "headers": headers },
    });
    if format == "raw" {
        answer["raw"] = json!(BASE64_URL_SAFE_NO_PAD.encode(&letter.raw));
    }
    answer
}

impl Google {
    /// `port` can be 0 for any that is free.
    pub async fn start(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State {
            scopes: format!("openid email profile {MAIL} {CALENDAR} {TASKS} {CONTACTS}"),
            address: ADDRESS.into(),
            calendars: vec![
                json!({ "id": "holidays@example.com", "summary": "Holidays", "accessRole": "reader",
                        "backgroundColor": "#8430ce", "selected": true }),
                json!({ "id": ADDRESS, "summary": "Mia", "accessRole": "owner", "primary": true,
                        "backgroundColor": "#188038", "selected": true,
                        "defaultReminders": [{ "method": "popup", "minutes": 30 }] }),
                json!({ "id": "work@example.com", "summary": "Work", "accessRole": "writer",
                        "backgroundColor": "#e37400", "selected": true }),
            ],
            groups: vec![
                json!({ "resourceName": "contactGroups/family", "etag": "e", "name": "Family",
                        "groupType": "USER_CONTACT_GROUP" }),
                json!({ "resourceName": "contactGroups/work", "etag": "e", "name": "Work",
                        "groupType": "USER_CONTACT_GROUP" }),
            ],
            task_lists: vec![
                json!({ "id": "list1", "title": "My Tasks" }),
                json!({ "id": "list2", "title": "Shopping" }),
            ],
            ..State::default()
        }));
        let shared = Arc::clone(&state);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, Arc::clone(&shared)));
            }
        });
        Self { base, state }
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints::on(&self.base)
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

async fn serve(mut stream: TcpStream, state: Arc<Mutex<State>>) {
    let mut data = Vec::new();
    let mut buffer = [0; 16 * 1024];
    let (head, length) = loop {
        let count = stream.read(&mut buffer).await.unwrap_or(0);
        if count == 0 {
            return;
        }
        data.extend_from_slice(&buffer[..count]);
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8(data[..end].to_vec()).unwrap();
            data.drain(..end + 4);
            let length = head.lines().find_map(|line| {
                line.to_lowercase()
                    .strip_prefix("content-length: ")?
                    .parse()
                    .ok()
            });
            break (head, length.unwrap_or(0));
        }
    };
    {
        let mut state = state.lock().unwrap();
        if state.hang_ups > 0 {
            state.hang_ups -= 1;
            return;
        }
    }
    while data.len() < length {
        let count = stream.read(&mut buffer).await.unwrap_or(0);
        data.extend_from_slice(&buffer[..count]);
    }
    let mut lines = head.lines();
    let mut first = lines.next().unwrap().split(' ');
    let (method, target) = (first.next().unwrap(), first.next().unwrap());
    let url = Url::parse("http://localhost")
        .unwrap()
        .join(target)
        .unwrap();
    let decoded = |text: &str| {
        let fake = Url::parse(&format!("http://localhost/?x={}", text.replace('+', "%2B")));
        let fake = fake.unwrap();
        fake.query_pairs()
            .next()
            .map_or(String::new(), |(_, value)| value.into_owned())
    };
    let mut path: Vec<_> = url.path_segments().unwrap().map(decoded).collect();
    let service = path.remove(0);
    let request = Request {
        method: method.to_owned(),
        path,
        query: url.query_pairs().into_owned().collect(),
        labels: url
            .query_pairs()
            .filter(|(name, _)| name == "labelIds")
            .map(|(_, value)| value.into_owned())
            .collect(),
        headers: lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
            .collect(),
        body: data,
    };
    let (answer, location) = {
        let mut state = state.lock().unwrap();
        state.requests.push(format!("{method} {target}"));
        let has_access = !state.revoked
            && request
                .headers
                .get("authorization")
                .is_some_and(|a| a == "Bearer access");
        let mut location = None;
        let answer = match service.as_str() {
            "auth" => {
                let query = &request.query;
                assert_eq!(query["code_challenge_method"], "S256");
                let code = format!("code{}", state.tick());
                state
                    .challenges
                    .insert(code.clone(), query["code_challenge"].clone());
                location = Some(format!(
                    "{}/?state={}&code={code}",
                    query["redirect_uri"], query["state"]
                ));
                (302, Value::Null)
            }
            "token" => {
                let form = String::from_utf8(request.body.clone()).unwrap();
                let form = Url::parse(&format!("http://localhost/?{form}")).unwrap();
                state.token(&form.query_pairs().into_owned().collect())
            }
            _ if !has_access => (401, json!({})),
            "gmail" => state.gmail(&request),
            "calendar" => state.calendar(&request),
            "people" => {
                let answer = state.people(&request);
                if method == "POST" && std::mem::take(&mut state.lose_answer) {
                    return;
                }
                answer
            }
            "tasks" => {
                let answer = state.tasks(&request);
                if method == "POST" && std::mem::take(&mut state.lose_answer) {
                    return;
                }
                answer
            }
            "upload" => {
                let answer = state.upload(&request);
                if std::mem::take(&mut state.lose_answer) {
                    return;
                }
                answer
            }
            other => panic!("{other}"),
        };
        (answer, location)
    };
    let (status, body) = answer;
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let location = location.map_or(String::new(), |to| format!("Location: {to}\r\n"));
    let response = format!(
        "HTTP/1.1 {status} X\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}
