//! Keeps all accounts in touch with their servers and answers requests that need a server.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use almanacc_core::{
    Error, Result, mime,
    model::{Account, AttachmentSource, MailSettings, SyncTrigger},
    outbox,
    provider::MailProvider,
    query,
    storage::{Operation, OperationKind},
    sync::now,
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, Semaphore, watch},
    task::JoinHandle,
    time::{Instant, sleep_until, timeout},
};

use crate::{
    demo, imap,
    profile::{Profile, Store},
    secrets::Secrets,
};

/// Pauses after a failure, in seconds. They grow up to the longest one.
const FIRST_PAUSE: u64 = 10;
const LONGEST_PAUSE: u64 = 300;
/// Pause after a refused sign-in. More attempts could lock the account.
const SIGN_IN_PAUSE: Duration = Duration::from_secs(1800);
/// Mail that is older than this is not news.
const NEWS_AGE: i64 = 12 * 3600;

/// What the UI needs to know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Event {
    /// Messages, folders or counts are different now.
    MailChanged,
    /// Accounts or their problems are different now.
    AccountsChanged,
    /// There are notices to show.
    Notices,
    Syncing {
        active: bool,
    },
    /// Unread messages have just arrived.
    NewMail {
        messages: Vec<i64>,
    },
}

type Listener = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Hub {
    profile: Arc<Profile>,
    secrets: Arc<dyn Secrets>,
    listener: Listener,
    workers: Mutex<HashMap<i64, Worker>>,
}

struct Worker {
    context: Arc<Context>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// An account as the user entered it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    /// Set when an existing account is changed.
    pub id: Option<i64>,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub color: String,
    pub notify: bool,
    pub settings: MailSettings,
    /// `None` keeps the stored password.
    pub password: Option<String>,
}

impl Hub {
    pub fn new(profile: Arc<Profile>, secrets: Arc<dyn Secrets>, listener: Listener) -> Self {
        Self {
            profile,
            secrets,
            listener,
            workers: Mutex::default(),
        }
    }

    pub fn accounts_supported(&self) -> bool {
        self.secrets.available()
    }

    /// Starts working for all accounts of the active profile and stops everything else. Must be
    /// called inside the async runtime.
    pub fn restart(&self) -> Result<()> {
        self.workers().clear();
        let store = self.profile.active()?;
        // Files of drafts that were deleted some time ago.
        store.files.clean_drafts(&store.database.draft_files()?)?;
        for account in store.database.accounts()? {
            self.start(store, &account);
        }
        Ok(())
    }

    fn start(&self, store: &Arc<Store>, account: &Account) {
        let context = Arc::new(Context {
            account_id: account.id,
            provider: provider(store, account, self.secrets.as_ref()),
            store: Arc::clone(store),
            listener: Arc::clone(&self.listener),
            wake: Notify::new(),
            connected: Notify::new(),
            stuck: AtomicBool::new(false),
            sync_wanted: AtomicBool::new(account.kind != demo::KIND),
            rounds: watch::Sender::new(0),
        });
        let tasks = vec![
            tokio::spawn(Arc::clone(&context).work()),
            tokio::spawn(Arc::clone(&context).listen()),
        ];
        self.workers().insert(account.id, Worker { context, tasks });
    }

    /// Local changes are waiting to be sent.
    pub fn push(&self) {
        for worker in self.workers().values() {
            worker.context.wake.notify_one();
        }
    }

    /// Syncs all accounts and returns when that is done, or when it takes too long to wait for.
    ///
    /// If the user did not ask for it, accounts that need the user's help are left alone: more
    /// attempts with a wrong password could lock them.
    pub async fn sync_now(&self, by_user: bool) {
        let rounds: Vec<_> = self
            .workers()
            .values()
            .filter(|worker| by_user || !worker.context.stuck.load(Ordering::Relaxed))
            .map(|worker| {
                let rounds = worker.context.rounds.subscribe();
                worker.context.sync_wanted.store(true, Ordering::Relaxed);
                worker.context.wake.notify_one();
                rounds
            })
            .collect();
        let all = async {
            for mut rounds in rounds {
                let _ = rounds.changed().await;
            }
        };
        let _ = timeout(Duration::from_secs(30), all).await;
    }

    /// One round without workers, for a background run of the system.
    pub async fn sync_once(&self, trigger: SyncTrigger, ui_started: bool) -> Result<i64> {
        let store = self.profile.active()?;
        let mut providers = Vec::new();
        for account in store.database.accounts()? {
            if let Ok(provider) = provider(store, &account, self.secrets.as_ref()) {
                providers.push((account.id, provider));
            }
        }
        almanacc_core::sync::sync_once(
            &store.database,
            &store.files,
            &providers,
            trigger,
            ui_started,
        )
        .await
    }

    /// Checks an account with its servers and saves it. Returns its id.
    pub async fn save_account(&self, input: AccountInput) -> Result<i64> {
        if self.profile.demo_mode()? {
            return Err(Error::Invalid("turn off demo mode to add an account"));
        }
        let store = Arc::clone(self.profile.active()?);
        let database = &store.database;
        let password = match (&input.password, input.id) {
            (Some(password), _) => password.clone(),
            (None, Some(id)) => self.secrets.get(id)?.unwrap_or_default(),
            (None, None) => String::new(),
        };
        if password.is_empty() {
            return Err(Error::Invalid("enter the password"));
        }
        let known = input.id.map(|id| database.mail_settings(id)).transpose()?;
        let same_server = known.is_some_and(|known| {
            MailSettings {
                days: input.settings.days,
                ..known
            } == input.settings
        });
        if !same_server || input.password.is_some() {
            imap::check(&input.settings, &password).await?;
        }

        let is_new = input.id.is_none();
        if is_new
            && database.accounts()?.iter().any(|account| {
                account.kind != demo::KIND && account.address.eq_ignore_ascii_case(&input.address)
            })
        {
            return Err(Error::Invalid("this account already exists"));
        }
        let id = match input.id {
            Some(id) => id,
            None => {
                database.ensure_account(&input.kind, &input.name, &input.address, &input.color)?
            }
        };
        let saved = self
            .secrets
            .set(id, &password)
            .and_then(|()| database.set_mail_settings(id, &input.settings))
            .and_then(|()| database.update_account(id, &input.name, &input.color, input.notify));
        if let Err(error) = saved {
            if is_new {
                database.remove_account(id)?;
            }
            return Err(error);
        }
        database.set_account_problem(id, None)?;
        self.workers().remove(&id);
        if let Some(account) = database.accounts()?.iter().find(|other| other.id == id) {
            self.start(&store, account);
        }
        (self.listener)(Event::AccountsChanged);
        Ok(id)
    }

    /// Deletes an account with its local data and password. The server keeps its mail.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.workers().remove(&id);
        let store = self.profile.active()?;
        if !self.profile.demo_mode()? {
            self.secrets.delete(id)?;
        }
        for message in store.database.message_ids(id)? {
            store.files.forget(message);
        }
        store.database.remove_account(id)?;
        (self.listener)(Event::AccountsChanged);
        Ok(())
    }

    /// Loads older messages of a mailbox. Returns how many came.
    pub async fn load_older(&self, account_id: Option<i64>, mailbox: &str) -> Result<usize> {
        let mut total = 0;
        for (context, provider) in self.providers(account_id) {
            total += provider
                .load_older(&context.store.database, context.account_id, mailbox)
                .await?;
        }
        Ok(total)
    }

    /// Looks for messages on the servers. Returns how many came that were not here.
    pub async fn search(&self, text: &str) -> Result<usize> {
        let terms = query::parse(text);
        let mut total = 0;
        let mut first_error = None;
        for (context, provider) in self.providers(None) {
            let database = &context.store.database;
            match provider.search(database, context.account_id, &terms).await {
                Ok(added) => total += added,
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        first_error.map_or(Ok(total), Err)
    }

    /// The whole message as it was received. Downloads it if necessary.
    pub async fn raw(&self, message_id: i64) -> Result<Vec<u8>> {
        let store = self.profile.active()?;
        if let Some(raw) = store.files.cached(message_id) {
            return Ok(raw);
        }
        let account_id = store.database.message(message_id)?.account_id;
        let (context, provider) = self
            .providers(Some(account_id))
            .pop()
            .ok_or(Error::Invalid("this account is not connected"))?;
        context.raw(provider.as_ref(), message_id).await
    }

    /// The content of an attachment of a received message.
    pub async fn attachment(&self, message_id: i64, index: usize) -> Result<mime::File> {
        let store = self.profile.active()?;
        let message = store.database.message(message_id)?;
        let attachment = message.attachments.get(index).ok_or(Error::NotFound)?;
        if let Some(file) = &attachment.file {
            return Ok(mime::File {
                name: attachment.name.clone(),
                kind: String::new(),
                content: store.files.draft_file(file)?,
            });
        }
        if self.profile.demo_mode()? {
            return Err(Error::Invalid("demo attachments have no content"));
        }
        let raw = self.raw(message_id).await?;
        mime::attachment_content(&raw, attachment, index).ok_or(Error::NotFound)
    }

    fn providers(&self, account_id: Option<i64>) -> Vec<(Arc<Context>, Arc<dyn MailProvider>)> {
        self.workers()
            .iter()
            .filter(|(id, _)| account_id.is_none_or(|wanted| wanted == **id))
            .filter_map(|(_, worker)| {
                let provider = worker.context.provider.as_ref().ok()?;
                Some((Arc::clone(&worker.context), Arc::clone(provider)))
            })
            .collect()
    }

    fn workers(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Worker>> {
        self.workers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Creates the provider for an account.
fn provider(
    store: &Store,
    account: &Account,
    secrets: &dyn Secrets,
) -> Result<Arc<dyn MailProvider>> {
    if account.kind == demo::KIND {
        return Ok(Arc::new(demo::DemoMail::new(&account.address)));
    }
    let settings = store.database.mail_settings(account.id)?;
    let password = secrets
        .get(account.id)?
        .ok_or_else(|| Error::SignIn("the password is missing".into()))?;
    Ok(Arc::new(imap::ImapMail::new(settings, password)))
}

/// Everything that the tasks of one account share.
struct Context {
    account_id: i64,
    /// Or why there is none.
    provider: Result<Arc<dyn MailProvider>>,
    store: Arc<Store>,
    listener: Listener,
    wake: Notify,
    /// The server can be reached again.
    connected: Notify,
    /// Only the user can solve the problem of this account.
    stuck: AtomicBool,
    sync_wanted: AtomicBool,
    /// Counts finished syncs.
    rounds: watch::Sender<u64>,
}

/// Syncing many accounts at once would only make each of them slower.
static AT_ONCE: Semaphore = Semaphore::const_new(4);

impl Context {
    fn tell(&self, event: Event) {
        (self.listener)(event);
    }

    /// Sends local changes and syncs, as often as necessary.
    async fn work(self: Arc<Self>) {
        let database = &self.store.database;
        let provider = match &self.provider {
            Ok(provider) => Arc::clone(provider),
            Err(error) => {
                self.note(Some(error));
                loop {
                    self.wake.notified().await;
                    self.rounds.send_modify(|rounds| *rounds += 1);
                }
            }
        };
        let _ = database.release_operations(self.account_id);
        let mut failures = 0;
        let mut next_sync = Instant::now();
        loop {
            let mut result = self.push(provider.as_ref()).await;
            let wanted = self.sync_wanted.swap(false, Ordering::Relaxed);
            if wanted && result.is_ok() {
                result = self.sync(provider.as_ref()).await;
                let interval = provider.poll_interval();
                // A century is as good as never.
                next_sync =
                    Instant::now() + interval.unwrap_or(Duration::from_secs(100 * 365 * 24 * 3600));
            }
            if wanted {
                self.rounds.send_modify(|rounds| *rounds += 1);
            }
            let mut wake_at = next_sync;
            match &result {
                Ok(()) => {
                    if failures > 0 {
                        failures = 0;
                        self.connected.notify_one();
                        let _ = database.hurry_operations(self.account_id);
                    }
                    if wanted {
                        self.note(None);
                    }
                    if let Ok(Some(due)) = database.next_operation_at(self.account_id) {
                        let seconds = u64::try_from(due - now()).unwrap_or(0);
                        wake_at = wake_at.min(Instant::now() + Duration::from_secs(seconds));
                    }
                }
                Err(error) => {
                    self.note(Some(error));
                    let pause = pause(error, failures);
                    failures += 1;
                    self.sync_wanted.store(true, Ordering::Relaxed);
                    wake_at = Instant::now() + pause;
                }
            }
            tokio::select! {
                () = self.wake.notified() => {}
                () = sleep_until(wake_at) => {
                    if wake_at >= next_sync {
                        self.sync_wanted.store(true, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    /// Waits for the server to announce changes.
    async fn listen(self: Arc<Self>) {
        let Ok(provider) = &self.provider else { return };
        let mut failures = 0;
        loop {
            let started = Instant::now();
            match provider.wait().await {
                Ok(()) => failures = 0,
                Err(error) => {
                    // It worked for a while, so this is a new problem.
                    if started.elapsed() > Duration::from_secs(1) {
                        failures = 0;
                    }
                    let _ = timeout(pause(&error, failures), self.connected.notified()).await;
                    failures += 1;
                }
            }
            // After an error, something may have been missed.
            self.sync_wanted.store(true, Ordering::Relaxed);
            self.wake.notify_one();
        }
    }

    async fn push(&self, provider: &dyn MailProvider) -> Result<()> {
        let database = &self.store.database;
        let mut any = false;
        let mut result = Ok(());
        while let Some(operation) = database.take_operation(self.account_id, now())? {
            any = true;
            result = match self.fetch_attachments(provider, &operation).await {
                Ok(()) => {
                    let (files, id) = (&self.store.files, self.account_id);
                    outbox::perform(database, files, provider, id, &operation, now()).await
                }
                Err(error) => {
                    let pause = 60 << operation.attempts.min(5);
                    database.postpone_operation(&operation, now() + pause)?;
                    Err(error)
                }
            };
            if result.is_err() {
                break;
            }
        }
        if any {
            self.tell(Event::MailChanged);
            self.tell(Event::Notices);
        }
        result
    }

    async fn sync(&self, provider: &dyn MailProvider) -> Result<()> {
        let _turn = AT_ONCE.acquire().await;
        let database = &self.store.database;
        let run = database.start_sync_run(SyncTrigger::App, true, now())?;
        self.tell(Event::Syncing { active: true });
        let progress = || self.tell(Event::MailChanged);
        let result = provider.sync(database, self.account_id, &progress).await;
        self.tell(Event::Syncing { active: false });
        let added = result.as_ref().map_or(0, |synced| synced.added as i64);
        let error = result.as_ref().err().map(ToString::to_string);
        database.finish_sync_run(run, now(), added, error.as_deref())?;
        let synced = result?;
        if synced.changed {
            self.tell(Event::MailChanged);
        }
        let messages = database.worth_a_notification(&synced.new, now() - NEWS_AGE)?;
        if !messages.is_empty() {
            self.tell(Event::NewMail { messages });
        }
        Ok(())
    }

    /// Makes local files of attachments that are still parts of other messages.
    async fn fetch_attachments(
        &self,
        provider: &dyn MailProvider,
        operation: &Operation,
    ) -> Result<()> {
        let Some(message) = &operation.message else {
            return Ok(());
        };
        let concerned = matches!(operation.kind, OperationKind::Send | OperationKind::Draft);
        if !concerned || provider.is_local() {
            return Ok(());
        }
        let mut attachments = message.attachments.clone();
        for (index, attachment) in attachments.iter_mut().enumerate() {
            if attachment.file.is_some() {
                continue;
            }
            let source = attachment.source.unwrap_or(AttachmentSource {
                message: message.id,
                index,
            });
            let raw = match self.raw(provider, source.message).await {
                // Without its content the attachment stays, and the message is not sent.
                Err(Error::NotFound | Error::Invalid(_)) => continue,
                raw => raw?,
            };
            if let Some(found) = mime::attachment_content(&raw, attachment, source.index) {
                let id = almanacc_core::random_id();
                attachment.size = found.content.len() as u64;
                attachment.file = Some(self.store.files.add_draft_file(&id, &found.content)?);
                attachment.source = None;
            }
        }
        if attachments != message.attachments {
            let database = &self.store.database;
            database.set_attachments(message.id, &attachments)?;
        }
        Ok(())
    }

    async fn raw(&self, provider: &dyn MailProvider, message_id: i64) -> Result<Vec<u8>> {
        let Store { database, files } = self.store.as_ref();
        if let Some(raw) = files.cached(message_id) {
            return Ok(raw);
        }
        let message = database.message(message_id)?;
        if message.account_id != self.account_id {
            // Attachments can also come from a message of another account.
            return Err(Error::NotFound);
        }
        let place = database.remote_place(message_id)?.ok_or(Error::NotFound)?;
        let raw = provider.download(&place).await?;
        files.cache(message_id, &raw)?;
        // Of a large message only the beginning was known.
        if message.mailbox != almanacc_core::model::mailbox::DRAFTS
            && let Some(parsed) = mime::parse(&raw)
            && parsed.attachments != message.attachments
        {
            database.replace_content(message_id, &parsed)?;
        }
        Ok(raw)
    }

    /// Remembers why the account does not work, or that it does.
    fn note(&self, error: Option<&Error>) {
        let stuck = matches!(error, Some(Error::SignIn(_) | Error::Certificate { .. }));
        self.stuck.store(stuck, Ordering::Relaxed);
        let problem = error.map(|error| match error {
            Error::Offline(_) => "offline".to_owned(),
            Error::SignIn(reason) => format!("signIn:{reason}"),
            Error::Certificate { host, .. } => format!("certificate:{host}"),
            error => error.to_string(),
        });
        let database = &self.store.database;
        if let Ok(true) = database.set_account_problem(self.account_id, problem.as_deref()) {
            self.tell(Event::AccountsChanged);
        }
    }
}

fn pause(error: &Error, failures: u32) -> Duration {
    match error {
        Error::SignIn(_) | Error::Certificate { .. } => SIGN_IN_PAUSE,
        _ => Duration::from_secs((FIRST_PAUSE << failures.min(10)).min(LONGEST_PAUSE)),
    }
}
