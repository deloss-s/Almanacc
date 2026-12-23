//! Mail over IMAP and SMTP: iCloud and self-hosted servers.

mod session;
mod structure;

use std::{
    collections::{BTreeSet, HashMap},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use almanacc_core::{
    Error, Result, mime,
    model::{FolderChange, MailSettings, Message, NewMessage, mailbox},
    outbox::Outgoing,
    provider::{MailCapabilities, MailProvider, Place, Synced},
    query::Term,
    storage::{Database, KnownMessage, RemoteFolder},
};
use async_imap::{
    extensions::idle::IdleResponse,
    imap_proto::{NameAttribute, Response, Status},
    types::{Fetch, Flag},
};
use async_trait::async_trait;
use chrono::{Days, Local, NaiveDate};
use futures_util::TryStreamExt;
use tokio::{
    sync::{Mutex, MutexGuard},
    time::timeout,
};

use self::session::{Connection, decode_name, encode_name, is_usable, quote};
use crate::{smtp, tls::ANSWER_TIMEOUT};

/// How much of each message is downloaded at first. This is enough for almost every text.
const FIRST_BYTES: u32 = 512 * 1024;
const BATCH: usize = 25;
/// How many messages scrolling to the end or a search brings.
const PAGE: usize = 50;
const SEARCH_LIMIT: usize = 30;
/// Servers end a silent `IDLE` after 30 minutes, some routers forget a connection sooner.
const IDLE_TIME: Duration = Duration::from_secs(9 * 60);
/// After this pause, the connection is checked before it is used again.
const FRESH: Duration = Duration::from_secs(30);

pub struct ImapMail {
    settings: MailSettings,
    password: String,
    /// For everything the app asks for.
    main: Mutex<Option<Connection>>,
    /// Only listens, so that the app never waits for it.
    listener: Mutex<Option<Connection>>,
    /// Set until every folder was compared once since the start.
    first_round: AtomicBool,
}

/// Signs in to both servers without changing anything.
pub async fn check(settings: &MailSettings, password: &str) -> Result<()> {
    let mut connection = Connection::open(settings, password).await?;
    let _ = connection.session.logout().await;
    smtp::check(settings, password).await
}

impl ImapMail {
    pub fn new(settings: MailSettings, password: String) -> Self {
        Self {
            settings,
            password,
            main: Mutex::default(),
            listener: Mutex::default(),
            first_round: AtomicBool::new(true),
        }
    }

    async fn borrow(&self) -> Result<Borrowed<'_>> {
        let mut slot = self.main.lock().await;
        let mut connection = slot.take();
        if let Some(existing) = &mut connection
            && existing.used.elapsed() > FRESH
        {
            let answer = timeout(Duration::from_secs(10), existing.session.noop()).await;
            if !matches!(answer, Ok(Ok(()))) {
                connection = None;
            }
        }
        let connection = match connection {
            Some(connection) => connection,
            None => Connection::open(&self.settings, &self.password).await?,
        };
        Ok(Borrowed { slot, connection })
    }

    /// Finds out which folders exist and what they are for.
    async fn list_folders(&self, database: &Database, account_id: i64) -> Result<()> {
        let mut borrowed = self.borrow().await?;
        let result = list(&mut borrowed.connection).await;
        let found = borrowed.finish(result)?;
        database.set_remote_folders(account_id, &found)
    }

    async fn statuses(
        &self,
        folders: &[RemoteFolder],
    ) -> Result<Vec<Option<async_imap::types::Mailbox>>> {
        let mut borrowed = self.borrow().await?;
        // For the open folder, servers answer with what they have already told this connection.
        // This makes them tell the rest first.
        let refreshed = borrowed.connection.session.noop().await;
        refreshed.map_err(|error| borrowed.connection.failure(error))?;
        let mut statuses = Vec::new();
        for folder in folders {
            match borrowed.connection.status(&folder.path).await {
                Ok(status) => statuses.push(Some(status)),
                // The folder may have been deleted a moment ago.
                Err(Error::Refused(_) | Error::Provider(_)) => statuses.push(None),
                Err(error) => return Err(error),
            }
        }
        borrowed.finish(Ok(statuses))
    }

    async fn sync_folder(
        &self,
        database: &Database,
        account_id: i64,
        folder: &RemoteFolder,
        status: &async_imap::types::Mailbox,
        progress: &(dyn Fn() + Sync),
    ) -> Result<Synced> {
        let mut synced = Synced::default();
        let mut folder = folder.clone();
        if folder.uid_validity.is_some() && folder.uid_validity != status.uid_validity {
            // The server numbers its messages anew, so nothing here can be matched any more.
            database.forget_remote_folder(account_id, &folder.path)?;
            folder = RemoteFolder {
                path: folder.path,
                mailbox: folder.mailbox,
                ..RemoteFolder::default()
            };
            synced.changed = true;
        }
        let first = folder.uid_next.is_none();
        let counts = (Some(status.exists), status.uid_next, status.unseen);
        let same_counts = counts == (folder.message_count, folder.uid_next, folder.unseen);
        let same_marks = status.highest_modseq.is_some() && status.highest_modseq == folder.modseq;
        let thorough = self.first_round.load(Ordering::Relaxed);
        if same_counts && (same_marks || (!thorough && folder.mailbox != mailbox::INBOX)) {
            return Ok(synced);
        }

        let mut known = database.known_messages(account_id, &folder.path)?;
        let missing: Vec<u32> = if status.exists == 0 {
            Vec::new()
        } else {
            let criteria = match folder.uid_next {
                None => format!("SINCE {}", imap_date(self.first_day())),
                Some(next) => format!("UID {next}:*"),
            };
            let found = self.find_uids(&folder.path, &criteria).await?;
            // `n:*` always includes the last message, even when its number is smaller than n.
            let from = folder.uid_next.unwrap_or(0);
            found
                .into_iter()
                .filter(|uid| *uid >= from && !known.contains_key(uid))
                .rev()
                .collect()
        };

        if !known.is_empty() {
            let gone = if (folder.message_count, folder.uid_next)
                == (Some(status.exists), status.uid_next)
            {
                Vec::new()
            } else {
                let present = self.find_uids(&folder.path, "NOT DELETED").await?;
                known
                    .keys()
                    .copied()
                    .filter(|uid| !present.contains(uid))
                    .collect()
            };
            if !gone.is_empty() {
                database.remove_remote_messages(account_id, &folder.path, &gone)?;
                known.retain(|uid, _| !gone.contains(uid));
                synced.changed = true;
            }
            if !same_marks {
                let marks = self.changed_marks(&folder, &known).await?;
                synced.changed |= database.apply_remote_marks(&marks)? > 0;
            }
        }

        for batch in missing.chunks(BATCH) {
            let messages = self
                .fetch_messages(&folder.path, &folder.mailbox, batch)
                .await?;
            let added = database.add_remote_messages(account_id, &folder.path, messages)?;
            synced.added += added.len();
            if !added.is_empty() {
                synced.changed = true;
                progress();
            }
            if !first && folder.mailbox == mailbox::INBOX {
                synced.new.extend(added);
            }
        }

        // Saved last: after an interruption the same messages are looked at again.
        folder.uid_validity = status.uid_validity;
        folder.uid_next = status.uid_next;
        folder.modseq = status.highest_modseq;
        folder.message_count = Some(status.exists);
        folder.unseen = status.unseen;
        database.update_remote_folder(account_id, &folder)?;
        Ok(synced)
    }

    fn first_day(&self) -> NaiveDate {
        let days = match self.settings.days {
            0 => 90,
            days => days,
        };
        let today = Local::now().date_naive();
        today
            .checked_sub_days(Days::new(days.into()))
            .unwrap_or_default()
    }

    async fn find_uids(&self, path: &str, criteria: &str) -> Result<BTreeSet<u32>> {
        let mut borrowed = self.borrow().await?;
        let result = async {
            borrowed.connection.select(path).await?;
            borrowed.connection.search(criteria).await
        }
        .await;
        borrowed.finish(result)
    }

    /// Marks that differ from those stored here.
    async fn changed_marks(
        &self,
        folder: &RemoteFolder,
        known: &HashMap<u32, KnownMessage>,
    ) -> Result<Vec<KnownMessage>> {
        let Some(oldest) = known.keys().min() else {
            return Ok(Vec::new());
        };
        let mut borrowed = self.borrow().await?;
        let items = match folder.modseq {
            Some(modseq) if borrowed.connection.features.condstore => {
                format!("(UID FLAGS) (CHANGEDSINCE {modseq})")
            }
            _ => "(UID FLAGS)".into(),
        };
        let result = async {
            borrowed.connection.select(&folder.path).await?;
            borrowed
                .connection
                .fetch(&format!("{oldest}:*"), &items)
                .await
        }
        .await;
        let fetched = borrowed.finish(result)?;
        Ok(fetched
            .iter()
            .filter_map(|fetch| {
                let old = known.get(&fetch.uid?)?;
                let marks = marks(fetch);
                let new = KnownMessage {
                    unread: marks.unread,
                    starred: marks.starred,
                    ..*old
                };
                (new != *old).then_some(new)
            })
            .collect())
    }

    async fn fetch_messages(
        &self,
        path: &str,
        place: &str,
        uids: &[u32],
    ) -> Result<Vec<(u32, NewMessage)>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let mut borrowed = self.borrow().await?;
        let items = format!("(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[]<0.{FIRST_BYTES}>)");
        let result = async {
            borrowed.connection.select(path).await?;
            borrowed.connection.fetch(&joined(uids), &items).await
        }
        .await;
        let fetched = borrowed.finish(result)?;

        let mut messages = Vec::new();
        for fetch in &fetched {
            let (Some(uid), Some(raw)) = (fetch.uid, fetch.body()) else {
                continue;
            };
            let marks = marks(fetch);
            let Some(mut message) = mime::parse(raw).filter(|_| !marks.deleted) else {
                continue;
            };
            let arrived = fetch.internal_date().map(|date| date.timestamp());
            if let Some(arrived) = arrived
                && (message.received_at <= 0 || message.received_at > arrived + 86_400)
            {
                message.received_at = arrived;
            }
            message.mailbox = place.to_owned();
            message.unread = marks.unread;
            message.starred = marks.starred;
            if fetch.size.is_some_and(|size| size > FIRST_BYTES)
                && let Some(attachments) = self.attachments(path, uid, &message.body_html).await?
            {
                message.attachments = attachments;
            }
            messages.push((uid, message));
        }
        Ok(messages)
    }

    /// Lists the attachments of a message that was only downloaded in part.
    async fn attachments(
        &self,
        path: &str,
        uid: u32,
        html: &str,
    ) -> Result<Option<Vec<almanacc_core::model::Attachment>>> {
        let mut borrowed = self.borrow().await?;
        let result = async {
            borrowed.connection.select(path).await?;
            borrowed
                .connection
                .fetch(&uid.to_string(), "(UID BODYSTRUCTURE)")
                .await
        }
        .await;
        // Some servers describe odd messages in a way that cannot be read. The list is then made
        // from the downloaded part.
        let Ok(fetched) = borrowed.finish(result) else {
            return Ok(None);
        };
        Ok(fetched
            .iter()
            .find_map(Fetch::bodystructure)
            .map(|body| structure::attachments(body, html)))
    }

    /// The server's name for a mailbox. Creates a missing folder for one of the usual purposes.
    async fn path(&self, database: &Database, account_id: i64, place: &str) -> Result<String> {
        let mut folders = database.remote_folders(account_id)?;
        if folders.is_empty() {
            self.list_folders(database, account_id).await?;
            folders = database.remote_folders(account_id)?;
        }
        if let Some(folder) = folders.iter().find(|folder| folder.mailbox == place) {
            return Ok(folder.path.clone());
        }
        let name = match place {
            mailbox::ARCHIVE => "Archive",
            mailbox::SENT => "Sent",
            mailbox::DRAFTS => "Drafts",
            mailbox::SPAM => "Junk",
            mailbox::TRASH => "Trash",
            _ => return Err(Error::Refused("the folder does not exist any more".into())),
        };
        let mut borrowed = self.borrow().await?;
        let result = borrowed.connection.session.create(name).await;
        let result = match result {
            // Servers that keep everything below the inbox refuse other names.
            Err(async_imap::error::Error::No(_)) => {
                let nested = format!("INBOX.{name}");
                borrowed.connection.session.create(nested).await
            }
            result => result,
        };
        let result = result.map_err(|error| borrowed.connection.failure(error));
        borrowed.finish(result)?;
        self.list_folders(database, account_id).await?;
        database
            .remote_folders(account_id)?
            .into_iter()
            .find(|folder| folder.mailbox == place)
            .map(|folder| folder.path)
            .ok_or_else(|| Error::Refused(format!("the server has no folder “{name}”")))
    }

    /// Runs a command that changes the list of folders. No folder that it may concern is open then.
    async fn with_folders<T>(
        &self,
        action: impl AsyncFnOnce(&mut Connection) -> async_imap::error::Result<T>,
    ) -> Result<T> {
        let mut borrowed = self.borrow().await?;
        let result = async {
            borrowed.connection.select("INBOX").await?;
            let result = action(&mut borrowed.connection).await;
            result.map_err(|error| borrowed.connection.failure(error))
        }
        .await;
        borrowed.finish(result)
    }

    /// What the server puts between the levels of a name.
    async fn delimiter(&self) -> Result<Option<String>> {
        self.with_folders(async |connection| {
            let stream = connection.session.list(Some(""), Some("INBOX")).await?;
            let names: Vec<_> = stream.try_collect().await?;
            let delimiter = names.first().and_then(|name| name.delimiter());
            Ok(delimiter.map(str::to_owned))
        })
        .await
    }

    async fn create_folder(&self, name: &str) -> Result<()> {
        let delimiter = self.delimiter().await?.unwrap_or_default();
        let path = path_of(name, &delimiter)?;
        self.with_folders(async |connection| {
            let session = &mut connection.session;
            let path = match session.create(&path).await {
                // Servers that keep everything below the inbox refuse other names.
                Err(async_imap::error::Error::No(reason)) => {
                    let nested = format!("INBOX{delimiter}{path}");
                    let result = session.create(&nested).await;
                    // The first answer says more about the name that the user has entered.
                    result.map_err(|_| async_imap::error::Error::No(reason))?;
                    nested
                }
                result => {
                    result?;
                    path
                }
            };
            // Other apps may show only these. It is no harm if the server does not want it.
            let _ = session.subscribe(&path).await;
            Ok(())
        })
        .await
    }

    async fn rename_folder(
        &self,
        database: &Database,
        account_id: i64,
        folders: &[RemoteFolder],
        path: &str,
        to: &str,
    ) -> Result<()> {
        let delimiter = self.delimiter().await?.unwrap_or_default();
        let mut new = path_of(to, &delimiter)?;
        // The name on the screen leaves out that the folder is below the inbox.
        let inbox = format!("INBOX{delimiter}");
        let start = path.get(..inbox.len());
        if let Some(start) = start.filter(|start| start.eq_ignore_ascii_case(&inbox)) {
            new = format!("{start}{new}");
        }
        self.with_folders(async |connection| {
            connection.session.rename(path, &new).await?;
            let _ = connection.session.unsubscribe(path).await;
            let _ = connection.session.subscribe(&new).await;
            Ok(())
        })
        .await?;
        let renamed: Vec<_> = folders
            .iter()
            .filter_map(|folder| {
                let rest = folder.path.strip_prefix(path)?;
                let is_inside = !delimiter.is_empty() && rest.starts_with(&delimiter);
                (rest.is_empty() || is_inside).then(|| {
                    let path = format!("{new}{rest}");
                    let title = title(&decode_name(&path), Some(&delimiter));
                    let place = format!("{}{title}", mailbox::FOLDER);
                    (folder.path.clone(), path, place)
                })
            })
            .collect();
        database.rename_remote_folders(account_id, &renamed)
    }

    /// Deletes a folder after its mail was copied to the trash.
    async fn delete_folder(&self, database: &Database, account_id: i64, path: &str) -> Result<()> {
        let trash = self.path(database, account_id, mailbox::TRASH).await?;
        let all = self.find_uids(path, "ALL").await?;
        if !all.is_empty() {
            let mut borrowed = self.borrow().await?;
            let result = async {
                borrowed.connection.select(path).await?;
                let copied = borrowed.connection.session.uid_copy("1:*", &trash).await;
                copied.map_err(|error| borrowed.connection.failure(error))
            }
            .await;
            borrowed.finish(result)?;
        }
        // Mail that has come in the meantime is not in the trash.
        if self.find_uids(path, "ALL").await? != all {
            return Err(Error::Provider(
                "new mail has just arrived in this folder. Try again".into(),
            ));
        }
        self.with_folders(async |connection| {
            connection.session.delete(path).await?;
            let _ = connection.session.unsubscribe(path).await;
            Ok(())
        })
        .await
    }

    async fn find_in(&self, path: &str, message_id: &str) -> Result<Option<Place>> {
        let safe = !message_id.is_empty()
            && message_id
                .chars()
                .all(|c| c.is_ascii_graphic() && c != '"' && c != '\\');
        if !safe {
            return Ok(None);
        }
        let criteria = format!("NOT DELETED HEADER Message-ID \"{message_id}\"");
        let found = self.find_uids(path, &criteria).await?;
        Ok(found.last().map(|uid| (path.to_owned(), *uid)))
    }

    /// Downloads messages of a folder that are missing here, newest first.
    async fn fetch_missing(
        &self,
        database: &Database,
        account_id: i64,
        folder: &RemoteFolder,
        criteria: &str,
        limit: usize,
    ) -> Result<(usize, bool)> {
        let known = database.known_messages(account_id, &folder.path)?;
        let found = self.find_uids(&folder.path, criteria).await?;
        let missing: Vec<u32> = found
            .into_iter()
            .rev()
            .filter(|uid| !known.contains_key(uid))
            .collect();
        let mut added = 0;
        for batch in missing[..missing.len().min(limit)].chunks(BATCH) {
            let messages = self
                .fetch_messages(&folder.path, &folder.mailbox, batch)
                .await?;
            added += database
                .add_remote_messages(account_id, &folder.path, messages)?
                .len();
        }
        Ok((added, missing.len() <= limit))
    }
}

/// The main connection, on loan. It is only given back in a known state.
struct Borrowed<'a> {
    slot: MutexGuard<'a, Option<Connection>>,
    connection: Connection,
}

impl Borrowed<'_> {
    fn finish<T>(mut self, result: Result<T>) -> Result<T> {
        if is_usable(&result) {
            self.connection.used = Instant::now();
            *self.slot = Some(self.connection);
        }
        result
    }
}

#[async_trait]
impl MailProvider for ImapMail {
    fn capabilities(&self) -> MailCapabilities {
        MailCapabilities {
            labels: false,
            server_search: true,
            older_messages: true,
        }
    }

    async fn empty_trash(&self, database: &Database, account_id: i64) -> Result<()> {
        self.list_folders(database, account_id).await?;
        let folders = database.remote_folders(account_id)?;
        let trash = folders.iter().find(|one| one.mailbox == mailbox::TRASH);
        let Some(trash) = trash else { return Ok(()) };
        if self.find_uids(&trash.path, "ALL").await?.is_empty() {
            return Ok(());
        }
        let mut borrowed = self.borrow().await?;
        let result = async {
            borrowed.connection.select(&trash.path).await?;
            borrowed.connection.delete_all().await
        }
        .await;
        borrowed.finish(result)
    }

    async fn change_folder(
        &self,
        database: &Database,
        account_id: i64,
        change: &FolderChange,
    ) -> Result<()> {
        self.list_folders(database, account_id).await?;
        let folders = database.remote_folders(account_id)?;
        let path = |name: &str| {
            let place = format!("{}{name}", mailbox::FOLDER);
            let found = folders.iter().find(|folder| folder.mailbox == place);
            found
                .map(|folder| folder.path.clone())
                .ok_or_else(|| Error::Refused("the folder does not exist any more".into()))
        };
        match change {
            FolderChange::Create { name } => self.create_folder(name).await?,
            FolderChange::Rename { name, to } => {
                self.rename_folder(database, account_id, &folders, &path(name)?, to)
                    .await?;
            }
            FolderChange::Delete { name } => {
                self.delete_folder(database, account_id, &path(name)?)
                    .await?;
            }
        }
        self.list_folders(database, account_id).await
    }

    async fn sync(
        &self,
        database: &Database,
        account_id: i64,
        progress: &(dyn Fn() + Sync),
    ) -> Result<Synced> {
        self.list_folders(database, account_id).await?;
        progress();
        let folders = database.remote_folders(account_id)?;
        let statuses = self.statuses(&folders).await?;
        let mut total = Synced::default();
        for (folder, status) in folders.iter().zip(statuses) {
            let Some(status) = status else { continue };
            let synced = self
                .sync_folder(database, account_id, folder, &status, progress)
                .await?;
            total.added += synced.added;
            total.changed |= synced.changed;
            total.new.extend(synced.new);
        }
        self.first_round.store(false, Ordering::Relaxed);
        Ok(total)
    }

    fn poll_interval(&self) -> Option<Duration> {
        Some(Duration::from_secs(3 * 60))
    }

    async fn wait(&self) -> Result<()> {
        let mut slot = self.listener.lock().await;
        loop {
            let mut connection = match slot.take() {
                Some(connection) => connection,
                None => Connection::open(&self.settings, &self.password).await?,
            };
            if !connection.features.idle {
                // Only regular checks can find new mail here.
                std::future::pending::<()>().await;
            }
            connection.select("INBOX").await?;
            let (features, host) = (connection.features, connection.host().to_owned());
            let failure = |error| session::failure(&host, error);
            let mut session = connection.session;
            session
                .get_mut()
                .as_mut()
                .set_read_timeout_pinned(Some(IDLE_TIME + ANSWER_TIMEOUT));
            let mut idle = session.idle();
            idle.init().await.map_err(failure)?;
            let started = Instant::now();
            let mut news = false;
            while !news && started.elapsed() < IDLE_TIME {
                let (answer, _stop) = idle.wait_with_timeout(IDLE_TIME - started.elapsed());
                match answer.await.map_err(failure)? {
                    // Some servers say now and then that they are still there.
                    IdleResponse::NewData(data) => {
                        news = !matches!(
                            data.parsed(),
                            Response::Data {
                                status: Status::Ok,
                                ..
                            }
                        );
                    }
                    IdleResponse::Timeout => break,
                    // Nothing here interrupts it, so this means that the server hung up.
                    IdleResponse::ManualInterrupt => return Err(Error::Offline(host)),
                }
            }
            let mut session = timeout(ANSWER_TIMEOUT, idle.done())
                .await
                .map_err(|_| Error::Offline(host.clone()))?
                .map_err(failure)?;
            session
                .get_mut()
                .as_mut()
                .set_read_timeout_pinned(Some(ANSWER_TIMEOUT));
            let mut connection = Connection::from_session(session, features, host.clone());
            connection.mark_selected("INBOX");
            *slot = Some(connection);
            if news {
                return Ok(());
            }
        }
    }

    async fn set_marks(&self, place: &Place, message: &Message) -> Result<()> {
        let mut borrowed = self.borrow().await?;
        let result = async {
            let connection = &mut borrowed.connection;
            connection.select(&place.0).await?;
            for (flag, on) in [("\\Seen", !message.unread), ("\\Flagged", message.starred)] {
                let sign = if on { '+' } else { '-' };
                connection
                    .store(place.1, &format!("{sign}FLAGS.SILENT ({flag})"))
                    .await?;
            }
            Ok(())
        }
        .await;
        borrowed.finish(result)
    }

    async fn move_message(
        &self,
        database: &Database,
        message: &Message,
        place: &Place,
        message_id: &str,
    ) -> Result<Option<Place>> {
        let target = self
            .path(database, message.account_id, &message.mailbox)
            .await?;
        if target == place.0 {
            return Ok(Some(place.clone()));
        }
        let mut borrowed = self.borrow().await?;
        let result = async {
            let connection = &mut borrowed.connection;
            connection.select(&place.0).await?;
            let uid = place.1.to_string();
            if connection.search(&format!("UID {uid}")).await?.is_empty() {
                return Err(Error::NotFound);
            }
            if connection.features.move_messages {
                let result = connection.session.uid_mv(&uid, &target).await;
                result.map_err(|error| connection.failure(error))
            } else {
                let result = connection.session.uid_copy(&uid, &target).await;
                result.map_err(|error| connection.failure(error))?;
                connection.delete(place.1).await
            }
        }
        .await;
        borrowed.finish(result)?;
        // The move is done. If its new number stays unknown, the next sync finds it.
        Ok(self.find_in(&target, message_id).await.unwrap_or(None))
    }

    async fn delete_message(&self, place: &Place) -> Result<()> {
        let mut borrowed = self.borrow().await?;
        let result = async {
            borrowed.connection.select(&place.0).await?;
            borrowed.connection.delete(place.1).await
        }
        .await;
        borrowed.finish(result)
    }

    async fn send(&self, message: &Outgoing) -> Result<()> {
        smtp::send(&self.settings, &self.password, message).await
    }

    async fn find(
        &self,
        database: &Database,
        account_id: i64,
        mailbox: &str,
        message_id: &str,
    ) -> Result<Option<Place>> {
        let path = self.path(database, account_id, mailbox).await?;
        self.find_in(&path, message_id).await
    }

    async fn store(
        &self,
        database: &Database,
        account_id: i64,
        mailbox: &str,
        message: &Outgoing,
        message_id: &str,
    ) -> Result<Option<Place>> {
        let path = self.path(database, account_id, mailbox).await?;
        let flags = match mailbox {
            mailbox::DRAFTS => "(\\Seen \\Draft)",
            _ => "(\\Seen)",
        };
        let mut borrowed = self.borrow().await?;
        let result = borrowed
            .connection
            .session
            .append(&path, Some(flags), None, &message.own_copy)
            .await;
        let result = result.map_err(|error| borrowed.connection.failure(error));
        borrowed.finish(result)?;
        Ok(self.find_in(&path, message_id).await.unwrap_or(None))
    }

    async fn download(&self, place: &Place) -> Result<Vec<u8>> {
        let mut borrowed = self.borrow().await?;
        let result = async {
            borrowed.connection.select(&place.0).await?;
            borrowed
                .connection
                .fetch(&place.1.to_string(), "(UID BODY.PEEK[])")
                .await
        }
        .await;
        borrowed
            .finish(result)?
            .iter()
            .find_map(|fetch| fetch.body().map(<[u8]>::to_vec))
            .ok_or(Error::NotFound)
    }

    async fn load_older(
        &self,
        database: &Database,
        account_id: i64,
        mailbox: &str,
    ) -> Result<usize> {
        let mut total = 0;
        for mut folder in database.remote_folders(account_id)? {
            // Before the first sync is done, it brings the messages itself.
            let ready = folder.uid_next.is_some() && !folder.complete;
            if folder.mailbox != mailbox || !ready {
                continue;
            }
            let (added, all) = self
                .fetch_missing(database, account_id, &folder, "NOT DELETED", PAGE)
                .await?;
            total += added;
            if all {
                folder.complete = true;
                database.update_remote_folder(account_id, &folder)?;
            }
        }
        Ok(total)
    }

    async fn search(&self, database: &Database, account_id: i64, terms: &[Term]) -> Result<usize> {
        let Some(criteria) = criteria(terms) else {
            return Ok(0);
        };
        let place = terms.iter().find_map(|term| match term {
            Term::In(place) if place != mailbox::STARRED => Some(place.as_str()),
            _ => None,
        });
        let mut total = 0;
        for folder in database.remote_folders(account_id)? {
            let name = folder.mailbox.strip_prefix(mailbox::FOLDER);
            let name = name.unwrap_or(&folder.mailbox).to_lowercase();
            let wanted = match place {
                Some(place) => name == place,
                None => ![mailbox::SPAM, mailbox::TRASH].contains(&folder.mailbox.as_str()),
            };
            if wanted && !folder.complete {
                let (added, _) = self
                    .fetch_missing(database, account_id, &folder, &criteria, SEARCH_LIMIT)
                    .await?;
                total += added;
            }
        }
        Ok(total)
    }
}

/// The server's name for a folder that the user has named, with `/` between its levels.
fn path_of(name: &str, delimiter: &str) -> Result<String> {
    if delimiter != "/" {
        if !delimiter.is_empty() && name.contains(delimiter) {
            return Err(Error::Refused(format!(
                "folder names on this server cannot contain “{delimiter}”"
            )));
        }
        if delimiter.is_empty() && name.contains('/') {
            return Err(Error::Invalid("this server has no folders inside folders"));
        }
    }
    Ok(encode_name(&name.replace('/', delimiter)))
}

struct Marks {
    unread: bool,
    starred: bool,
    deleted: bool,
}

fn marks(fetch: &Fetch) -> Marks {
    let has = |flag: Flag<'_>| fetch.flags().any(|other| other == flag);
    Marks {
        unread: !has(Flag::Seen),
        starred: has(Flag::Flagged),
        deleted: has(Flag::Deleted),
    }
}

fn joined(uids: &[u32]) -> String {
    let uids: Vec<_> = uids.iter().map(u32::to_string).collect();
    uids.join(",")
}

fn imap_date(date: NaiveDate) -> String {
    date.format("%-d-%b-%Y").to_string()
}

/// Translates a search for the server, or returns `None` if there is nothing to look for.
fn criteria(terms: &[Term]) -> Option<String> {
    let mut keys = vec!["NOT DELETED".to_owned()];
    let date = |text: &str| {
        NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .ok()
            .map(imap_date)
    };
    for term in terms {
        match term {
            Term::Words(words) => {
                keys.extend(words.iter().map(|word| format!("TEXT {}", quote(word))));
            }
            Term::From(text) => keys.push(format!("FROM {}", quote(text))),
            Term::To(text) => keys.push(format!("TO {}", quote(text))),
            Term::Subject(text) => keys.push(format!("SUBJECT {}", quote(text))),
            Term::HasAttachment => {
                keys.push("HEADER Content-Type \"multipart/mixed\"".into());
            }
            Term::Unread(true) => keys.push("UNSEEN".into()),
            Term::Unread(false) => keys.push("SEEN".into()),
            Term::Starred => keys.push("FLAGGED".into()),
            Term::In(place) if place == mailbox::STARRED => keys.push("FLAGGED".into()),
            Term::In(_) => {}
            Term::Before(day) => keys.push(format!("BEFORE {}", date(day)?)),
            Term::After(day) => keys.push(format!("SINCE {}", date(day)?)),
        }
    }
    let criteria = (keys.len() > 1).then(|| keys.join(" "))?;
    Some(if criteria.is_ascii() {
        criteria
    } else {
        format!("CHARSET UTF-8 {criteria}")
    })
}

/// Pairs of a path and the mailbox that shows it.
async fn list(connection: &mut Connection) -> Result<Vec<(String, String)>> {
    let names: std::result::Result<Vec<_>, _> = async {
        let stream = connection.session.list(Some(""), Some("*")).await?;
        stream.try_collect().await
    }
    .await;
    let names = names.map_err(|error| connection.failure(error))?;
    // Dovecot goes on listing a deleted folder for as long as there are folders inside it.
    let mut ghosts = Vec::new();
    for name in &names {
        let has_inner = name.attributes().iter().any(|attribute| {
            matches!(attribute, NameAttribute::Extension(other)
                if other.eq_ignore_ascii_case("\\HasChildren"))
        });
        if !has_inner || name.attributes().contains(&NameAttribute::NoSelect) {
            continue;
        }
        match connection.status(name.name()).await {
            Err(Error::Provider(reason) | Error::Refused(reason))
                if reason.contains("NONEXISTENT") =>
            {
                ghosts.push(name.name());
            }
            Err(error @ Error::Offline(_)) => return Err(error),
            _ => {}
        }
    }
    let folders: Vec<_> = names
        .iter()
        .filter(|name| !ghosts.contains(&name.name()))
        .filter(|name| {
            !name.attributes().iter().any(|attribute| {
                // `All` repeats the messages of the other folders.
                matches!(attribute, NameAttribute::NoSelect | NameAttribute::All)
                    || matches!(attribute, NameAttribute::Extension(other)
                        if other.eq_ignore_ascii_case("\\NonExistent"))
            })
        })
        .map(|name| Found {
            path: name.name().to_owned(),
            title: title(&decode_name(name.name()), name.delimiter()),
            purpose: name.attributes().iter().find_map(purpose),
        })
        .collect();
    Ok(assign(&folders))
}

struct Found {
    path: String,
    title: String,
    /// What the server says the folder is for.
    purpose: Option<&'static str>,
}

fn purpose(attribute: &NameAttribute<'_>) -> Option<&'static str> {
    match attribute {
        NameAttribute::Archive => Some(mailbox::ARCHIVE),
        NameAttribute::Drafts => Some(mailbox::DRAFTS),
        NameAttribute::Junk => Some(mailbox::SPAM),
        NameAttribute::Sent => Some(mailbox::SENT),
        NameAttribute::Trash => Some(mailbox::TRASH),
        _ => None,
    }
}

/// The folder's name as people see it, with `/` between its levels.
fn title(name: &str, delimiter: Option<&str>) -> String {
    let Some(delimiter) = delimiter.filter(|delimiter| !delimiter.is_empty()) else {
        return name.to_owned();
    };
    let mut levels: Vec<_> = name.split(delimiter).collect();
    if levels.len() > 1 && levels[0].eq_ignore_ascii_case("inbox") {
        levels.remove(0);
    }
    levels.join("/")
}

/// Names that servers and mail apps commonly use, for servers that do not say what is what.
const USUAL_NAMES: &[(&str, &[&str])] = &[
    (mailbox::ARCHIVE, &["archive", "archives", "архив"]),
    (mailbox::DRAFTS, &["drafts", "draft", "черновики"]),
    (
        mailbox::SENT,
        &[
            "sent messages",
            "sent",
            "sent items",
            "sent mail",
            "отправленные",
        ],
    ),
    (
        mailbox::SPAM,
        &[
            "junk",
            "spam",
            "junk e-mail",
            "junk email",
            "bulk mail",
            "спам",
        ],
    ),
    (
        mailbox::TRASH,
        &[
            "deleted messages",
            "trash",
            "deleted items",
            "deleted",
            "bin",
            "корзина",
        ],
    ),
];

fn assign(folders: &[Found]) -> Vec<(String, String)> {
    let mut taken: HashMap<&str, &str> = HashMap::new();
    for folder in folders {
        if let Some(purpose) = folder.purpose {
            taken.entry(purpose).or_insert(&folder.path);
        }
    }
    for (purpose, names) in USUAL_NAMES {
        let by_name = || {
            names.iter().find_map(|name| {
                folders
                    .iter()
                    .find(|folder| folder.title.to_lowercase() == *name)
            })
        };
        if !taken.contains_key(purpose)
            && let Some(folder) = by_name()
        {
            taken.insert(purpose, &folder.path);
        }
    }
    folders
        .iter()
        .map(|folder| {
            let place = if folder.path.eq_ignore_ascii_case("inbox") {
                mailbox::INBOX.to_owned()
            } else {
                taken
                    .iter()
                    .find(|(_, path)| **path == folder.path)
                    .map_or_else(
                        || format!("{}{}", mailbox::FOLDER, folder.title),
                        |(purpose, _)| (*purpose).to_owned(),
                    )
            };
            (folder.path.clone(), place)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, purpose: Option<&'static str>) -> Found {
        Found {
            path: path.into(),
            title: title(path, Some("/")),
            purpose,
        }
    }

    #[test]
    fn folders_get_their_purpose_from_the_server_or_their_name() {
        // The folders of iCloud, and one that only looks like an archive.
        let folders = [
            found("INBOX", None),
            found("Archive", None),
            found("Deleted Messages", None),
            found("Drafts", None),
            found("Junk", None),
            found("Sent Messages", None),
            found("Work/Archive", None),
        ];
        let places: Vec<_> = assign(&folders)
            .into_iter()
            .map(|(_, place)| place)
            .collect();
        assert_eq!(
            places,
            [
                "inbox",
                "archive",
                "trash",
                "drafts",
                "spam",
                "sent",
                "folder:Work/Archive"
            ]
        );

        let folders = [
            found("INBOX/Sent", None),
            found("INBOX/Out", Some(mailbox::SENT)),
        ];
        let places: Vec<_> = assign(&folders)
            .into_iter()
            .map(|(_, place)| place)
            .collect();
        assert_eq!(places, ["folder:Sent", "sent"]);
    }

    #[test]
    fn a_search_is_translated_for_the_server() {
        let terms = almanacc_core::query::parse("from:a is:unread after:2026-01-05 in:sent счёт");
        assert_eq!(
            criteria(&terms).unwrap(),
            "CHARSET UTF-8 NOT DELETED FROM \"a\" UNSEEN SINCE 5-Jan-2026 TEXT \"счёт\""
        );
        assert_eq!(criteria(&almanacc_core::query::parse("in:sent")), None);
    }
}
