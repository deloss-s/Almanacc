//! Gmail through its own API.
//!
//! A message in Gmail has labels instead of one folder. Here it appears at one place, which the
//! labels decide. Its place on the server is its identifier in Gmail.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use almanacc_core::{
    Error, Result, mime,
    model::{FolderChange, Message, NewMessage, mailbox},
    outbox::Outgoing,
    provider::{MailCapabilities, MailProvider, More, Place, Synced},
    query::Term,
    random_id,
    storage::{Database, RemoteState},
};
use async_trait::async_trait;
use base64::{
    Engine,
    alphabet::URL_SAFE,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
    prelude::BASE64_STANDARD,
};
use chrono::{Local, NaiveDate, NaiveTime, TimeZone};
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::Method;
use serde_json::{Value, json};

use super::api::{Allowance, Api, Failure, Request, list, text};

const POLL: Duration = Duration::from_secs(60);
/// Requests at the same time. Google allows a limited number per minute.
const AT_ONCE: usize = 8;
/// Messages that are stored together.
const BATCH: usize = 10;
/// After this time a sync lets other work have its turn.
const SLICE: Duration = Duration::from_secs(15);
/// What Google charges for a message, and for its labels or size only.
const WHOLE: u32 = 60;
const OUTLINE: u32 = 20;
/// How many older or found messages one request of the user brings.
const PAGE: u32 = 50;
/// Of larger messages, only the text is downloaded at first.
const LARGE: u64 = 1024 * 1024;
/// Google may replace the Message-ID. This header still tells which message it was.
const OWN_ID: &str = "X-Almanacc-ID";
/// Starts the cursor while the first sync is not complete. The rest is where the history began.
const UNFINISHED: &str = "first:";

/// Google leaves out the padding at some places and not at others.
const BASE64_URL: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// How many messages one request deletes.
const DELETE_BATCH: usize = 1000;

pub struct Gmail {
    api: Arc<Api>,
    /// How far back the first sync goes.
    days: u32,
    /// Messages sent since the start: Google's identifier and ours.
    sent: Mutex<HashMap<String, String>>,
    /// Listed messages that are not mail, so that nobody asks for them again.
    skipped: Mutex<HashSet<String>>,
}

/// The names of labels by their identifiers. The user can rename them.
type Labels = HashMap<String, String>;

impl Gmail {
    pub fn new(api: Arc<Api>, days: u32) -> Self {
        Self {
            api,
            days: if days == 0 { 90 } else { days },
            sent: Mutex::default(),
            skipped: Mutex::default(),
        }
    }

    /// The cursor after which a sync looks for messages further back than before.
    pub fn with_more_days(cursor: &str) -> String {
        match cursor.strip_prefix(UNFINISHED) {
            Some(_) => cursor.to_owned(),
            None => format!("{UNFINISHED}{cursor}"),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.api.endpoints.gmail)
    }

    async fn get(&self, path: &str) -> std::result::Result<Value, Failure> {
        self.api.call(Request::get(self.url(path))).await
    }

    async fn labels(&self) -> Result<Labels> {
        let answer = self.get("labels").await?;
        Ok(list(&answer["labels"])
            .filter(|label| label["type"] == "user")
            .map(|label| (text(&label["id"]), text(&label["name"])))
            .collect())
    }

    /// Reads the labels and makes them the folders of the account.
    async fn update_folders(&self, database: &Database, account_id: i64) -> Result<Labels> {
        let labels = self.labels().await?;
        let folder = |name: &str| format!("{}{name}", mailbox::FOLDER);
        for old in database.remote_folders(account_id)? {
            let now = labels.get(&old.path).map(|name| folder(name));
            if now.as_ref() != Some(&old.mailbox) {
                let now = now.unwrap_or_else(|| mailbox::ARCHIVE.into());
                database.rename_mailbox(account_id, &old.mailbox, &now)?;
            }
        }
        let folders: Vec<_> = labels
            .iter()
            .map(|(id, name)| (id.clone(), folder(name)))
            .collect();
        database.set_remote_folders(account_id, &folders)?;
        Ok(labels)
    }

    /// Lists identifiers of messages, newest first, at most `limit` of them.
    async fn list(
        &self,
        query: &str,
        labels: &[&str],
        everywhere: bool,
        limit: usize,
    ) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.url("messages"))
                .query("maxResults", 500.min(limit - ids.len()))
                .query("includeSpamTrash", everywhere);
            if !query.is_empty() {
                request = request.query("q", query);
            }
            for label in labels {
                request = request.query("labelIds", label);
            }
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            ids.extend(list(&answer["messages"]).map(|message| text(&message["id"])));
            page = text(&answer["nextPageToken"]);
            if page.is_empty() || ids.len() >= limit {
                return Ok(ids);
            }
        }
    }

    /// Which messages of a search are large. One request tells it for all.
    async fn large(&self, query: &str, everywhere: bool) -> Result<HashSet<String>> {
        let query = format!("{query} larger:{LARGE}");
        let ids = self.list(&query, &[], everywhere, usize::MAX).await?;
        Ok(ids.into_iter().collect())
    }

    /// Downloads messages and stores them. Those that are gone meanwhile are left out. Without
    /// `large`, each message is asked for its size. In the background it stops after a while.
    async fn fetch(
        &self,
        database: &Database,
        account_id: i64,
        labels: &Labels,
        (ids, large): (&[String], Option<&HashSet<String>>),
        allowance: Allowance,
        progress: &(dyn Fn() + Sync),
    ) -> Result<(Vec<i64>, Option<More>)> {
        let start = Instant::now();
        let mut added = Vec::new();
        let cost = WHOLE + if large.is_none() { OUTLINE } else { 0 };
        for (index, batch) in ids.chunks(BATCH).enumerate() {
            let units = cost * u32::try_from(batch.len()).unwrap_or(0);
            // Every turn brings at least something.
            if index > 0 && matches!(allowance, Allowance::Background) {
                let wait = self.api.wait_for(units, allowance);
                if !wait.is_zero() || start.elapsed() > SLICE {
                    let messages = ids.len() - index * BATCH;
                    return Ok((added, Some(More { wait, messages })));
                }
            }
            self.api.spend(units, allowance).await;
            let mut requests = Vec::new();
            for id in batch {
                let is_large = large.map(|large| large.contains(id));
                requests.push(self.fetch_one(id, labels, is_large));
            }
            let messages: Vec<_> = stream::iter(requests)
                .buffer_unordered(AT_ONCE)
                .try_collect()
                .await?;
            let messages = messages.into_iter().flatten().collect();
            added.extend(database.add_placed_messages(account_id, messages)?);
            progress();
        }
        Ok((added, None))
    }

    async fn fetch_one(
        &self,
        id: &str,
        labels: &Labels,
        is_large: Option<bool>,
    ) -> Result<Option<(Place, NewMessage)>> {
        let is_large = if let Some(is_large) = is_large {
            is_large
        } else {
            let outline = Request::get(self.url(&format!("messages/{id}")))
                .query("format", "minimal")
                .query("fields", "sizeEstimate");
            let Some(outline) = existing(self.api.call(outline).await)? else {
                return Ok(None);
            };
            outline["sizeEstimate"].as_u64().unwrap_or(0) > LARGE
        };
        let format = if is_large { "full" } else { "raw" };
        let request = Request::get(self.url(&format!("messages/{id}"))).query("format", format);
        let Some(answer) = existing(self.api.call(request).await)? else {
            return Ok(None);
        };
        let marks = Marks::of(&answer, labels);
        if marks.is_chat {
            let mut skipped = self.skipped.lock().unwrap_or_else(PoisonError::into_inner);
            skipped.insert(id.to_owned());
            return Ok(None);
        }
        let mut message = if is_large {
            parse_outline(&answer["payload"])
        } else {
            decode(&answer["raw"]).and_then(|raw| mime::parse(&raw))
        }
        .unwrap_or_default();
        if let Some(own) = self.own_id(id) {
            message.own_message_id = own;
        }
        message.thread_id = text(&answer["threadId"]);
        message.mailbox = marks.mailboxes.first().cloned().unwrap_or_default();
        message.unread = marks.unread;
        message.starred = marks.starred;
        if let Ok(milliseconds) = text(&answer["internalDate"]).parse::<i64>() {
            message.received_at = milliseconds / 1000;
        }
        Ok(Some((place(id), message)))
    }

    async fn labels_of(&self, id: &str) -> std::result::Result<Value, Failure> {
        let request = Request::get(self.url(&format!("messages/{id}")))
            .query("format", "minimal")
            .query("fields", "labelIds");
        self.api.call(request).await
    }

    /// Compares marks and labels of known messages and removes those that are gone.
    async fn compare(
        &self,
        database: &Database,
        account_id: i64,
        labels: &Labels,
        known: &[(String, i64)],
    ) -> Result<bool> {
        let mut changed = false;
        for batch in known.chunks(BATCH) {
            let units = OUTLINE * u32::try_from(batch.len()).unwrap_or(0);
            self.api.spend(units, Allowance::Background).await;
            let mut requests = Vec::new();
            for (remote, id) in batch {
                requests.push(async move {
                    let answer = existing(self.labels_of(remote).await)?;
                    Ok::<_, Error>((remote, *id, answer))
                });
            }
            let answers: Vec<_> = stream::iter(requests)
                .buffer_unordered(AT_ONCE)
                .try_collect()
                .await?;
            let mut states = Vec::new();
            for (remote, id, answer) in answers {
                let Some(answer) = answer else {
                    database.remove_remote_messages(account_id, remote, &[1])?;
                    changed = true;
                    continue;
                };
                let marks = Marks::of(&answer, labels);
                states.push(RemoteState {
                    id,
                    unread: marks.unread,
                    starred: marks.starred,
                    mailboxes: marks.mailboxes,
                });
            }
            changed |= database.apply_remote_states(&states)? > 0;
        }
        Ok(changed)
    }

    /// Compares everything. The first time, or when Google no longer knows what has changed since
    /// the last sync.
    async fn sync_all(
        &self,
        database: &Database,
        account_id: i64,
        cursor: Option<&str>,
        progress: &(dyn Fn() + Sync),
    ) -> Result<Synced> {
        // What happens from here on is in the history, so an interrupted first sync can go on.
        let unfinished = cursor.and_then(|cursor| cursor.strip_prefix(UNFINISHED));
        let start = match unfinished {
            Some(start) => start.to_owned(),
            None => text(&self.get("profile").await?["historyId"]),
        };
        let is_first = cursor.is_none() || unfinished.is_some();
        if cursor.is_none() {
            database.set_mail_cursor(account_id, &format!("{UNFINISHED}{start}"))?;
        }
        let labels = self.update_folders(database, account_id).await?;
        let query = format!("newer_than:{}d", self.days);
        // The inbox comes first, spam and trash last.
        let mut listed = self.list(&query, &["INBOX"], false, usize::MAX).await?;
        listed.extend(self.list(&query, &[], false, usize::MAX).await?);
        listed.extend(self.list(&query, &[], true, usize::MAX).await?);
        let mut seen = HashSet::new();
        listed.retain(|id| seen.insert(id.clone()));
        let large = self.large(&query, true).await?;
        let known = database.placed_messages(account_id)?;
        if !is_first {
            let known: Vec<_> = known.clone().into_iter().collect();
            self.compare(database, account_id, &labels, &known).await?;
            // From here on it goes on like a first sync.
            database.set_mail_cursor(account_id, &format!("{UNFINISHED}{start}"))?;
            progress();
        }
        let missing: Vec<_> = {
            let skipped = self.skipped.lock().unwrap_or_else(PoisonError::into_inner);
            listed
                .into_iter()
                .filter(|id| !known.contains_key(id) && !skipped.contains(id))
                .collect()
        };
        // Started again too early. Waiting here would hold up what the user does meanwhile.
        if is_first && !missing.is_empty() {
            let units = WHOLE * u32::try_from(missing.len().min(BATCH)).unwrap_or(0);
            let wait = self.api.wait_for(units, Allowance::Background);
            if !wait.is_zero() {
                let messages = missing.len();
                return Ok(Synced {
                    more: Some(More { wait, messages }),
                    ..Synced::default()
                });
            }
        }
        let (added, more) = self
            .fetch(
                database,
                account_id,
                &labels,
                (&missing, Some(&large)),
                Allowance::Background,
                progress,
            )
            .await?;
        if more.is_none() {
            database.set_mail_cursor(account_id, &start)?;
        }
        Ok(Synced {
            // Nothing that is found this way is news.
            new: Vec::new(),
            added: added.len(),
            changed: true,
            more,
        })
    }

    /// Follows the history since `cursor`. Returns `None` when Google no longer has it.
    async fn sync_changes(
        &self,
        database: &Database,
        account_id: i64,
        cursor: &str,
        progress: &(dyn Fn() + Sync),
    ) -> Result<Option<Synced>> {
        let mut changes = Changes::default();
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.url("history"))
                .query("startHistoryId", cursor)
                .query("maxResults", 500);
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = match self.api.call(request).await {
                Err(Failure { status: 404, .. }) => return Ok(None),
                answer => answer?,
            };
            changes.read(&answer);
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                break;
            }
        }
        let next = changes.cursor.clone();
        let folders = database.remote_folders(account_id)?;
        let mut synced = Synced::default();
        // Labels have no history of their own.
        let labels = self.update_folders(database, account_id).await?;
        synced.changed = folders != database.remote_folders(account_id)?;

        let known = database.placed_messages(account_id)?;
        for id in &changes.deleted {
            if known.contains_key(id) {
                database.remove_remote_messages(account_id, id, &[1])?;
                synced.changed = true;
            }
        }
        let touched: Vec<_> = changes
            .touched
            .iter()
            .filter_map(|id| Some((id.clone(), *known.get(id)?)))
            .collect();
        synced.changed |= self
            .compare(database, account_id, &labels, &touched)
            .await?;
        let missing: Vec<_> = changes
            .wanted
            .into_iter()
            .filter(|id| !known.contains_key(id))
            .collect();
        (synced.new, synced.more) = self
            .fetch(
                database,
                account_id,
                &labels,
                (&missing, None),
                Allowance::Background,
                progress,
            )
            .await?;
        synced.added = synced.new.len();
        synced.changed |= !missing.is_empty();
        // If something is left, the same history is read again next time.
        if !next.is_empty() && synced.more.is_none() {
            database.set_mail_cursor(account_id, &next)?;
        }
        Ok(Some(synced))
    }

    async fn modify(&self, id: &str, add: &[String], remove: &[String]) -> Result<()> {
        if add.is_empty() && remove.is_empty() {
            return Ok(());
        }
        let request = Request::new(Method::POST, self.url(&format!("messages/{id}/modify")))
            .json(&json!({ "addLabelIds": add, "removeLabelIds": remove }));
        self.api.call(request).await?;
        Ok(())
    }

    /// Uploads a message, as a new message to send or as a draft.
    async fn upload(&self, path: &str, content: &[u8], thread: &str, draft: bool) -> UploadResult {
        // Only conversations that Google has named look like this.
        let is_known = !thread.is_empty() && thread.bytes().all(|byte| byte.is_ascii_hexdigit());
        let mut message = if is_known {
            json!({ "threadId": thread })
        } else {
            json!({})
        };
        if draft {
            message = json!({ "message": message });
        }
        let boundary = random_id();
        let mut body = format!(
            "--{boundary}\r\nContent-Type: application/json\r\n\r\n{message}\r\n\
             --{boundary}\r\nContent-Type: message/rfc822\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
        let url = format!("{}/{path}", self.api.endpoints.gmail_upload);
        let request = Request::new(Method::POST, url)
            .query("uploadType", "multipart")
            .body(format!("multipart/related; boundary={boundary}"), body)
            .once();
        match self.api.call(request).await {
            // The conversation was deleted, so the message starts a new one.
            Err(Failure { status: 404, .. }) if is_known => {
                Box::pin(self.upload(path, content, "", draft)).await
            }
            result => result,
        }
    }

    fn own_id(&self, id: &str) -> Option<String> {
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.get(id).cloned()
    }

    /// The headers of a message that tell which one it is.
    async fn identify(&self, id: &str) -> Result<Option<Value>> {
        let request = Request::get(self.url(&format!("messages/{id}")))
            .query("format", "metadata")
            .query("metadataHeaders", "Message-ID")
            .query("metadataHeaders", OWN_ID);
        existing(self.api.call(request).await)
    }

    /// Stores what a search has found and is not here yet.
    async fn bring(
        &self,
        database: &Database,
        account_id: i64,
        ids: Vec<String>,
        large: HashSet<String>,
    ) -> Result<usize> {
        let known = database.placed_messages(account_id)?;
        let missing: Vec<_> = ids
            .into_iter()
            .filter(|id| !known.contains_key(id))
            .collect();
        if missing.is_empty() {
            return Ok(0);
        }
        let labels = self.labels().await?;
        let (added, _) = self
            .fetch(
                database,
                account_id,
                &labels,
                (&missing, Some(&large)),
                Allowance::User,
                &|| {},
            )
            .await?;
        Ok(added.len())
    }
}

type UploadResult = std::result::Result<Value, Failure>;

#[async_trait]
impl MailProvider for Gmail {
    fn capabilities(&self) -> MailCapabilities {
        MailCapabilities {
            labels: true,
            server_search: true,
            older_messages: true,
        }
    }

    async fn sync(
        &self,
        database: &Database,
        account_id: i64,
        progress: &(dyn Fn() + Sync),
    ) -> Result<Synced> {
        let cursor = database.mail_cursor(account_id)?;
        if let Some(cursor) = cursor.as_deref()
            && !cursor.starts_with(UNFINISHED)
            && let Some(synced) = self
                .sync_changes(database, account_id, cursor, progress)
                .await?
        {
            return Ok(synced);
        }
        self.sync_all(database, account_id, cursor.as_deref(), progress)
            .await
    }

    fn poll_interval(&self) -> Option<Duration> {
        Some(POLL)
    }

    async fn set_marks(&self, (id, _): &Place, message: &Message) -> Result<()> {
        let (mut add, mut remove) = (Vec::new(), Vec::new());
        for (label, on) in [("UNREAD", message.unread), ("STARRED", message.starred)] {
            let list = if on { &mut add } else { &mut remove };
            list.push(label.to_owned());
        }
        self.modify(id, &add, &remove).await
    }

    async fn move_message(
        &self,
        database: &Database,
        message: &Message,
        place: &Place,
        _message_id: &str,
    ) -> Result<Option<Place>> {
        let id = &place.0;
        let answer = self.labels_of(id).await?;
        let labels: Vec<_> = list(&answer["labelIds"]).map(text).collect();
        let folders = database.remote_folders(message.account_id)?;
        let target = match message.mailbox.as_str() {
            mailbox::INBOX => Some("INBOX".to_owned()),
            mailbox::SPAM => Some("SPAM".to_owned()),
            mailbox::TRASH => Some("TRASH".to_owned()),
            // Google has no label for these: it is what remains without the others.
            mailbox::ARCHIVE | mailbox::SENT => None,
            other => Some(
                folders
                    .iter()
                    .find(|folder| folder.mailbox == other)
                    .map(|folder| folder.path.clone())
                    .ok_or_else(|| {
                        Error::Refused("the folder does not exist any more".to_owned())
                    })?,
            ),
        };
        let main: Vec<_> = labels
            .iter()
            .filter(|label| ["INBOX", "SPAM", "TRASH"].contains(&label.as_str()))
            .cloned()
            .collect();
        // Other labels of the user stay, unless the message is taken out of just that folder.
        let mut remove = if main.is_empty() && target.as_deref() != Some("TRASH") {
            let is_own = |label: &&String| folders.iter().any(|folder| folder.path == **label);
            labels.iter().filter(is_own).cloned().collect()
        } else {
            main
        };
        remove.retain(|label| Some(label) != target.as_ref());
        let add: Vec<_> = target
            .into_iter()
            .filter(|label| !labels.contains(label))
            .collect();
        self.modify(id, &add, &remove).await?;
        Ok(Some(place.clone()))
    }

    async fn empty_trash(&self, _database: &Database, _account_id: i64) -> Result<()> {
        let ids = self.list("", &["TRASH"], true, usize::MAX).await?;
        for some in ids.chunks(DELETE_BATCH) {
            let request = Request::new(Method::POST, self.url("messages/batchDelete"))
                .json(&json!({ "ids": some }));
            self.api.call(request).await?;
        }
        Ok(())
    }

    async fn change_folder(
        &self,
        database: &Database,
        account_id: i64,
        change: &FolderChange,
    ) -> Result<()> {
        let labels = self.labels().await?;
        let named = |wanted: &str| {
            let mut found = labels.iter().filter(|(_, name)| *name == wanted);
            let id = found.next().map(|(id, _)| id.clone());
            id.ok_or_else(|| Error::Refused("the folder does not exist any more".to_owned()))
        };
        match change {
            FolderChange::Create { name } => {
                let label = json!({
                    "name": name,
                    "labelListVisibility": "labelShow",
                    "messageListVisibility": "show",
                });
                let request = Request::new(Method::POST, self.url("labels")).json(&label);
                self.api.call(request).await?;
            }
            FolderChange::Rename { name, to } => {
                // For the interface of Google, labels inside others are only names with a slash.
                let mut renamed = vec![(named(name)?, to.clone())];
                renamed.extend(labels.iter().filter_map(|(id, other)| {
                    let rest = other.strip_prefix(name.as_str())?;
                    rest.starts_with('/')
                        .then(|| (id.clone(), format!("{to}{rest}")))
                }));
                for (id, name) in renamed {
                    let request = Request::new(Method::PATCH, self.url(&format!("labels/{id}")))
                        .json(&json!({ "name": name }));
                    self.api.call(request).await?;
                }
            }
            FolderChange::Delete { name } => {
                let url = self.url(&format!("labels/{}", named(name)?));
                existing(self.api.call(Request::new(Method::DELETE, url)).await)?;
            }
        }
        self.update_folders(database, account_id).await?;
        Ok(())
    }

    /// Only drafts are deleted one by one. Other messages go to the trash, see `empty_trash`.
    async fn delete_message(&self, (id, _): &Place) -> Result<()> {
        let mut page = String::new();
        loop {
            let mut request = Request::get(self.url("drafts")).query("maxResults", 500);
            if !page.is_empty() {
                request = request.query("pageToken", &page);
            }
            let answer = self.api.call(request).await?;
            let draft = list(&answer["drafts"]).find(|draft| draft["message"]["id"] == **id);
            if let Some(draft) = draft {
                let url = self.url(&format!("drafts/{}", text(&draft["id"])));
                existing(self.api.call(Request::new(Method::DELETE, url)).await)?;
                return Ok(());
            }
            page = text(&answer["nextPageToken"]);
            if page.is_empty() {
                return Ok(());
            }
        }
    }

    async fn send(&self, message: &Outgoing) -> Result<()> {
        // Google reads the hidden recipients from the message and removes them from it.
        let own_id = mime::parse(&message.own_copy).map_or(String::new(), |own| own.message_id);
        let mut content = format!("{OWN_ID}: <{own_id}>\r\n").into_bytes();
        content.extend_from_slice(&message.own_copy);
        let answer = self
            .upload("messages/send", &content, &message.thread_id, false)
            .await
            .map_err(|failure| match failure.error {
                Error::NotFound => Error::Refused("Google did not take the message".into()),
                error => error,
            })?;
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.insert(text(&answer["id"]), own_id);
        Ok(())
    }

    async fn find(
        &self,
        database: &Database,
        account_id: i64,
        _mailbox: &str,
        message_id: &str,
    ) -> Result<Option<Place>> {
        let recent = {
            let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.iter()
                .find(|(_, own)| *own == message_id)
                .map(|(id, _)| id.clone())
        };
        let candidates = match recent {
            Some(id) => vec![id],
            None => {
                let query = format!("rfc822msgid:{message_id}");
                let mut ids = self.list(&query, &["SENT"], false, 1).await?;
                ids.extend(self.list("newer_than:3d", &["SENT"], false, 30).await?);
                ids
            }
        };
        for id in candidates {
            let Some(answer) = self.identify(&id).await? else {
                continue;
            };
            let header = |name: &str| {
                list(&answer["payload"]["headers"])
                    .find(|header| text(&header["name"]).eq_ignore_ascii_case(name))
                    .map(|header| text(&header["value"]))
                    .map_or(String::new(), |value| {
                        value.trim().trim_matches(['<', '>']).to_owned()
                    })
            };
            let real = header("Message-ID");
            if header(OWN_ID) == message_id || real == message_id {
                let named = NewMessage {
                    own_message_id: message_id.to_owned(),
                    message_id: real,
                    thread_id: text(&answer["threadId"]),
                    ..NewMessage::default()
                };
                database.adopt_message(account_id, &named)?;
                return Ok(Some(place(&id)));
            }
        }
        Ok(None)
    }

    async fn store(
        &self,
        _database: &Database,
        _account_id: i64,
        mailbox: &str,
        message: &Outgoing,
        _message_id: &str,
    ) -> Result<Option<Place>> {
        if mailbox != mailbox::DRAFTS {
            // Google keeps sent messages by itself. Another copy would only be a second one.
            return Err(Error::Provider(
                "the message is not among the sent ones yet".into(),
            ));
        }
        let answer = self
            .upload("drafts", &message.own_copy, &message.thread_id, true)
            .await
            .map_err(|failure| match failure.error {
                Error::Unconfirmed => Error::Offline("Google".into()),
                error => error,
            })?;
        Ok(Some(place(&text(&answer["message"]["id"]))))
    }

    async fn download(&self, (id, _): &Place) -> Result<Vec<u8>> {
        let request = Request::get(self.url(&format!("messages/{id}"))).query("format", "raw");
        let answer = self.api.call(request).await?;
        decode(&answer["raw"]).ok_or(Error::NotFound)
    }

    async fn load_older(
        &self,
        database: &Database,
        account_id: i64,
        mailbox: &str,
    ) -> Result<usize> {
        // Before the first sync is done, it brings the messages itself.
        let ready = database
            .mail_cursor(account_id)?
            .is_some_and(|cursor| !cursor.starts_with(UNFINISHED));
        let Some(filter) = in_mailbox(mailbox).filter(|_| ready) else {
            return Ok(0);
        };
        let before = match database.oldest_message_at(account_id, mailbox)? {
            Some(oldest) => format!(" before:{}", oldest + 1),
            None => String::new(),
        };
        let everywhere = [mailbox::SPAM, mailbox::TRASH].contains(&mailbox);
        let query = format!("{filter}{before}");
        let ids = self.list(&query, &[], everywhere, PAGE as usize).await?;
        let large = self.large(&query, everywhere).await?;
        self.bring(database, account_id, ids, large).await
    }

    async fn search(&self, database: &Database, account_id: i64, terms: &[Term]) -> Result<usize> {
        let query = search_query(terms);
        if query.is_empty() {
            return Ok(0);
        }
        let ids = self.list(&query, &[], false, PAGE as usize).await?;
        let large = self.large(&query, false).await?;
        self.bring(database, account_id, ids, large).await
    }
}

/// What the history says about messages.
#[derive(Default)]
struct Changes {
    cursor: String,
    deleted: HashSet<String>,
    touched: HashSet<String>,
    /// Messages to download if they are not here. In the order in which they arrived.
    wanted: Vec<String>,
}

impl Changes {
    fn read(&mut self, answer: &Value) {
        self.cursor = text(&answer["historyId"]);
        for record in list(&answer["history"]) {
            for entry in list(&record["messagesAdded"]) {
                self.want(&text(&entry["message"]["id"]));
            }
            for kind in ["labelsAdded", "labelsRemoved"] {
                for entry in list(&record[kind]) {
                    let id = text(&entry["message"]["id"]);
                    // An old message that comes back is worth a download. Marks of old ones are not.
                    if kind == "labelsAdded" && list(&entry["labelIds"]).any(|l| l == "INBOX") {
                        self.want(&id);
                    }
                    self.touched.insert(id);
                }
            }
            for entry in list(&record["messagesDeleted"]) {
                let id = text(&entry["message"]["id"]);
                self.touched.remove(&id);
                self.wanted.retain(|other| *other != id);
                self.deleted.insert(id);
            }
        }
    }

    fn want(&mut self, id: &str) {
        if !self.wanted.iter().any(|other| other == id) {
            self.wanted.push(id.to_owned());
        }
    }
}

/// What the labels of a message mean here.
struct Marks {
    mailboxes: Vec<String>,
    unread: bool,
    starred: bool,
    is_chat: bool,
}

impl Marks {
    fn of(message: &Value, names: &Labels) -> Self {
        let labels: Vec<_> = list(&message["labelIds"])
            .filter_map(Value::as_str)
            .collect();
        let has = |label: &str| labels.contains(&label);
        let single = [
            ("TRASH", mailbox::TRASH),
            ("SPAM", mailbox::SPAM),
            ("DRAFT", mailbox::DRAFTS),
            ("INBOX", mailbox::INBOX),
        ];
        let mailboxes = match single.iter().find(|(label, _)| has(label)) {
            Some((_, place)) => vec![(*place).to_owned()],
            None => {
                let mut places = Vec::new();
                if has("SENT") {
                    places.push(mailbox::SENT.to_owned());
                }
                let folders = labels.iter().filter_map(|label| names.get(*label));
                places.extend(folders.map(|name| format!("{}{name}", mailbox::FOLDER)));
                if places.is_empty() {
                    places.push(mailbox::ARCHIVE.into());
                }
                places
            }
        };
        Self {
            mailboxes,
            unread: has("UNREAD"),
            starred: has("STARRED"),
            is_chat: has("CHAT"),
        }
    }
}

fn place(id: &str) -> Place {
    (id.to_owned(), 1)
}

fn existing(result: std::result::Result<Value, Failure>) -> Result<Option<Value>> {
    match result {
        Ok(answer) => Ok(Some(answer)),
        Err(Failure {
            error: Error::NotFound,
            ..
        }) => Ok(None),
        Err(failure) => Err(failure.error),
    }
}

fn decode(value: &Value) -> Option<Vec<u8>> {
    BASE64_URL.decode(value.as_str()?).ok()
}

/// Google's search for a mailbox of the app.
fn in_mailbox(place: &str) -> Option<String> {
    Some(match place {
        mailbox::INBOX => "in:inbox".into(),
        mailbox::DRAFTS => "in:drafts".into(),
        mailbox::SENT => "in:sent".into(),
        mailbox::SPAM => "in:spam".into(),
        mailbox::TRASH => "in:trash".into(),
        mailbox::STARRED => "is:starred".into(),
        mailbox::ARCHIVE => "-in:inbox -in:sent -in:drafts has:nouserlabels".into(),
        other => format!("label:{}", quoted(other.strip_prefix(mailbox::FOLDER)?)),
    })
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('"', " "))
}

fn search_query(terms: &[Term]) -> String {
    // Google reads plain dates in its own time zone, but understands seconds as well.
    let seconds = |date: &str| {
        let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
        let start = Local.from_local_datetime(&day.and_time(NaiveTime::MIN));
        Some(start.earliest()?.timestamp())
    };
    let parts: Vec<String> = terms
        .iter()
        .filter_map(|term| {
            Some(match term {
                Term::Words(words) => words
                    .iter()
                    .map(|word| quoted(word))
                    .collect::<Vec<_>>()
                    .join(" "),
                Term::From(value) => format!("from:{}", quoted(value)),
                Term::To(value) => format!("to:{}", quoted(value)),
                Term::Subject(value) => format!("subject:{}", quoted(value)),
                Term::HasAttachment => "has:attachment".into(),
                Term::Unread(true) => "is:unread".into(),
                Term::Unread(false) => "is:read".into(),
                Term::Starred => "is:starred".into(),
                Term::In(place) => {
                    in_mailbox(place).unwrap_or_else(|| format!("label:{}", quoted(place)))
                }
                Term::Before(date) => format!("before:{}", seconds(date)?),
                Term::After(date) => format!("after:{}", seconds(date)?),
            })
        })
        .collect();
    parts.join(" ")
}

/// Reads a large message of which Google has listed the parts, without the content of attachments.
fn parse_outline(payload: &Value) -> Option<NewMessage> {
    let mut raw = Vec::new();
    let mut files = Vec::new();
    write_part(payload, &mut raw, &mut files);
    let mut message = mime::parse(&raw)?;
    for attachment in &mut message.attachments {
        let found = files.iter().position(|(name, _)| *name == attachment.name);
        if let Some(index) = found {
            attachment.size = files.remove(index).1;
        }
    }
    Some(message)
}

/// Writes a part in the format of a message. Files are noted with their name and size, but stay
/// empty.
fn write_part(part: &Value, raw: &mut Vec<u8>, files: &mut Vec<(String, u64)>) {
    let kind = text(&part["mimeType"]);
    let is_group = kind.starts_with("multipart/");
    let content = decode(&part["body"]["data"]);
    let name = text(&part["filename"]);
    let is_utf8 = content
        .as_ref()
        .is_some_and(|content| std::str::from_utf8(content).is_ok());
    let is_text = kind.starts_with("text/") && name.is_empty() && is_utf8;
    for header in list(&part["headers"]) {
        let (title, value) = (text(&header["name"]), text(&header["value"]));
        let lower = title.to_ascii_lowercase();
        let replaced = lower == "content-transfer-encoding"
            || (lower == "content-type" && (is_group || is_text));
        if !replaced && title.is_ascii() {
            let value = value.replace(['\r', '\n'], " ");
            raw.extend_from_slice(format!("{title}: {value}\r\n").as_bytes());
        }
    }
    if is_group {
        let boundary = random_id();
        let header = format!("Content-Type: {kind}; boundary=\"{boundary}\"\r\n\r\n");
        raw.extend_from_slice(header.as_bytes());
        for child in list(&part["parts"]) {
            raw.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            write_part(child, raw, files);
            raw.extend_from_slice(b"\r\n");
        }
        raw.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        return;
    }
    if !name.is_empty() {
        files.push((name, part["body"]["size"].as_u64().unwrap_or(0)));
    }
    if is_text {
        // Google has converted the text already.
        let header = format!("Content-Type: {kind}; charset=utf-8\r\n");
        raw.extend_from_slice(header.as_bytes());
    }
    raw.extend_from_slice(b"Content-Transfer-Encoding: base64\r\n\r\n");
    let content = content.unwrap_or_default();
    raw.extend_from_slice(BASE64_STANDARD.encode(content).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> Labels {
        HashMap::from([
            ("Label_1".into(), "Bills".into()),
            ("Label_2".into(), "Travel".into()),
        ])
    }

    #[test]
    fn labels_decide_where_a_message_appears() {
        let places = |ids: &[&str]| Marks::of(&json!({ "labelIds": ids }), &labels()).mailboxes;
        assert_eq!(places(&["UNREAD", "INBOX", "Label_1"]), ["inbox"]);
        assert_eq!(places(&["INBOX", "TRASH"]), ["trash"]);
        assert_eq!(places(&["SENT"]), ["sent"]);
        assert_eq!(
            places(&["Label_1", "Label_2", "IMPORTANT"]),
            ["folder:Bills", "folder:Travel"]
        );
        assert_eq!(places(&["CATEGORY_UPDATES"]), ["archive"]);
    }

    #[test]
    fn a_search_is_translated() {
        let query = |text: &str| search_query(&almanacc_core::query::parse(text));
        assert_eq!(
            query("from:anna in:bills is:read summer \"next week\""),
            "from:\"anna\" label:\"bills\" is:read \"summer\" \"next week\""
        );
        let day = query("after:2026-05-01");
        assert!(day.strip_prefix("after:").unwrap().parse::<i64>().unwrap() > 1_770_000_000);
    }

    #[test]
    fn a_large_message_shows_its_text_and_the_sizes_of_its_files() {
        let html = "<p>Привет</p>";
        let payload = json!({
            "mimeType": "multipart/mixed",
            "headers": [
                { "name": "From", "value": "Anna <anna@example.com>" },
                { "name": "Subject", "value": "Фото" },
                { "name": "Message-ID", "value": "<1@example.com>" },
                { "name": "Content-Type", "value": "multipart/mixed; boundary=old" },
            ],
            "parts": [
                {
                    "mimeType": "text/html",
                    "filename": "",
                    "headers": [
                        { "name": "Content-Type", "value": "text/html; charset=koi8-r" },
                        { "name": "Content-Transfer-Encoding", "value": "quoted-printable" },
                    ],
                    "body": { "size": html.len(), "data": BASE64_URL.encode(html) },
                },
                {
                    "mimeType": "image/jpeg",
                    "filename": "sea.jpg",
                    "headers": [
                        { "name": "Content-Type", "value": "image/jpeg; name=\"sea.jpg\"" },
                        { "name": "Content-Disposition", "value": "attachment; filename=\"sea.jpg\"" },
                    ],
                    "body": { "size": 5_000_000, "attachmentId": "a" },
                },
            ],
        });
        let message = parse_outline(&payload).unwrap();
        assert_eq!(message.subject, "Фото");
        assert_eq!(message.message_id, "1@example.com");
        assert_eq!(message.body_html, html);
        assert_eq!(message.attachments.len(), 1);
        assert_eq!(message.attachments[0].name, "sea.jpg");
        assert_eq!(message.attachments[0].size, 5_000_000);
    }
}
