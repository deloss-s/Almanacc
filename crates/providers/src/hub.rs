//! Keeps all accounts in touch with their servers and answers requests that need a server.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use almanacc_core::{
    Error, Result, calendar, contacts,
    mime::{self, File},
    model::{Account, AttachmentSource, CollectionChange, FolderChange, MailSettings, SyncTrigger},
    outbox,
    provider::{CalendarProvider, ContactProvider, MailProvider, More, Services, TaskProvider},
    query, random_id,
    storage::{Database, Imported, Operation, OperationKind},
    sync::now,
    tasks,
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, Semaphore, watch},
    task::JoinHandle,
    time::{Instant, sleep_until, timeout},
};

use crate::{
    caldav::{self, export, import, vcard},
    demo,
    google::{self, Endpoints, gmail::Gmail},
    imap, local,
    profile::{Profile, Store},
    secrets::{self, Secrets},
    transfer::{self, Contents, MovedAccount},
};

/// The name of the imported Google client in the secret storage.
const GOOGLE_CLIENT: &str = "google-client";

/// Pauses after a failure, in seconds. They grow up to the longest one.
const FIRST_PAUSE: u64 = 10;
const LONGEST_PAUSE: u64 = 300;
/// The same while the server cannot be reached. Asking costs little, and the network can be back at any
/// moment.
const FIRST_OFFLINE_PAUSE: u64 = 5;
const LONGEST_OFFLINE_PAUSE: u64 = 60;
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
    /// Calendars or events are different now.
    CalendarChanged,
    /// Task lists or tasks are different now.
    TasksChanged,
    /// Contacts or their lists are different now.
    ContactsChanged,
    /// Accounts or their problems are different now.
    AccountsChanged,
    /// There are notices to show.
    Notices,
    Syncing {
        active: bool,
    },
    /// How many messages of an account are still to come.
    #[serde(rename_all = "camelCase")]
    Remaining {
        account_id: i64,
        messages: usize,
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
    google: Endpoints,
    /// Stops a sign-in that waits for the browser.
    sign_in_stopped: Notify,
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
    /// How the user calls the account. May be empty.
    pub label: String,
    /// What recipients see.
    pub name: String,
    pub address: String,
    pub color: String,
    pub notify: bool,
    pub settings: MailSettings,
    /// `None` keeps the stored password.
    pub password: Option<String>,
}

/// Adds the events of a file to a calendar that is only on this device.
fn import_here(database: &Database, calendar_id: i64, text: &str) -> Result<Imported> {
    const DAY: i64 = 86_400;
    let now = now();
    let mut there = database.events_of(calendar_id)?;
    there.iter_mut().for_each(|event| event.id = None);
    let mut tally = import::Tally::default();
    for part in import::parts(text)? {
        let mut events = import::events(&part, calendar_id, now - 365 * DAY, now + 730 * DAY);
        events.retain(|event| !there.contains(event));
        for event in &events {
            database.save_event(event, now)?;
        }
        tally.note(Ok(!events.is_empty()))?;
    }
    tally.finish()
}

/// Which services of an account should be on.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct WantedServices {
    pub mail: bool,
    pub calendar: bool,
    pub tasks: bool,
    pub contacts: bool,
}

impl Hub {
    pub fn new(profile: Arc<Profile>, secrets: Arc<dyn Secrets>, listener: Listener) -> Self {
        Self {
            profile,
            secrets,
            listener,
            workers: Mutex::default(),
            google: Endpoints::default(),
            sign_in_stopped: Notify::new(),
        }
    }

    /// Uses another server in place of Google. Only for tests.
    #[must_use]
    pub fn with_google(self, google: Endpoints) -> Self {
        Self { google, ..self }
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
            services: self.services(store, account),
            store: Arc::clone(store),
            listener: Arc::clone(&self.listener),
            wake: Notify::new(),
            connected: Notify::new(),
            stuck: AtomicBool::new(false),
            mail_turn: tokio::sync::Mutex::default(),
            calendar_turn: tokio::sync::Mutex::default(),
            tasks_turn: tokio::sync::Mutex::default(),
            contacts_turn: tokio::sync::Mutex::default(),
            sync_wanted: AtomicBool::new(account.kind != demo::KIND),
            plans_wanted: AtomicBool::new(false),
            begun: AtomicU64::new(0),
            rounds: watch::Sender::new(0),
        });
        let tasks = vec![
            tokio::spawn(Arc::clone(&context).work()),
            tokio::spawn(Arc::clone(&context).listen()),
        ];
        self.workers().insert(account.id, Worker { context, tasks });
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// The data that is in use now.
    pub fn store(&self) -> Result<&Arc<Store>> {
        self.profile.active()
    }

    /// A widget has changed a task.
    pub fn task_changed(&self) {
        (self.listener)(Event::TasksChanged);
        self.push();
    }

    /// A button of a notification has changed a message.
    pub fn mail_changed(&self) {
        (self.listener)(Event::MailChanged);
        self.push();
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
                let begun = worker.context.begun.load(Ordering::Relaxed);
                worker.context.sync_wanted.store(true, Ordering::Relaxed);
                worker.context.wake.notify_one();
                (rounds, begun)
            })
            .collect();
        let all = async {
            for (mut rounds, begun) in rounds {
                // A round that was on its way already may have missed the latest changes.
                let _ = rounds.wait_for(|done| *done > begun).await;
            }
        };
        let _ = timeout(Duration::from_secs(30), all).await;
    }

    /// One round without workers, for a background run of the system.
    pub async fn sync_once(&self, trigger: SyncTrigger, ui_started: bool) -> Result<i64> {
        let store = self.profile.active()?;
        let mut providers = Vec::new();
        for account in store.database.accounts()? {
            if let Ok(services) = self.services(store, &account) {
                providers.push((account.id, services));
            }
        }
        almanacc_core::sync::sync_once(
            &store.database,
            &store.files,
            &providers,
            trigger,
            ui_started,
            &|new| {
                let since = now() - NEWS_AGE;
                if let Ok(messages) = store.database.worth_a_notification(new, since)
                    && !messages.is_empty()
                {
                    (self.listener)(Event::NewMail { messages });
                }
            },
        )
        .await
    }

    /// Checks an account with its servers and saves it. Returns its id.
    pub async fn save_account(&self, mut input: AccountInput) -> Result<i64> {
        if self.profile.demo_mode()? {
            return Err(Error::Invalid("turn off demo mode to add an account"));
        }
        let store = Arc::clone(self.profile.active()?);
        let database = &store.database;
        if let Some(id) = input.id
            && input.kind == google::KIND
        {
            // There is no password. Everything else was settled in the browser.
            let known = database.mail_settings(id)?;
            if input.settings.days > known.days
                && let Some(cursor) = database.mail_cursor(id)?
            {
                database.set_mail_cursor(id, &Gmail::with_more_days(&cursor))?;
            }
            database.set_mail_settings(id, &input.settings)?;
            database.update_account(id, &input.label, &input.name, &input.color, input.notify)?;
            self.restart_account(&store, id)?;
            return Ok(id);
        }
        let password = match (&input.password, input.id) {
            (Some(password), _) => password.clone(),
            (None, Some(id)) => self
                .secrets
                .get(&secrets::of_account(id))?
                .unwrap_or_default(),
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
        let is_caldav = input.kind == caldav::KIND;
        if is_caldav {
            input.address = caldav::address(&input.settings);
            if input.name.is_empty() {
                input.name.clone_from(&input.address);
            }
        }
        if !same_server || input.password.is_some() {
            if is_caldav {
                let provider = caldav::CalDav::new(&input.settings, password.clone())?;
                provider.check().await?;
            } else {
                imap::check(&input.settings, &password).await?;
            }
        }

        let is_new = input.id.is_none();
        if (is_new || is_caldav)
            && database.accounts()?.iter().any(|account| {
                Some(account.id) != input.id
                    && account.kind != demo::KIND
                    && account.address.eq_ignore_ascii_case(&input.address)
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
            .set(&secrets::of_account(id), &password)
            .and_then(|()| database.set_mail_settings(id, &input.settings))
            .and_then(|()| {
                let AccountInput {
                    label,
                    name,
                    color,
                    notify,
                    ..
                } = &input;
                database.update_account(id, label, name, color, *notify)
            })
            .and_then(|()| match (is_caldav, is_new) {
                (true, true) => database.set_services(id, None, Some(true), Some(true), Some(true)),
                (true, false) => database.set_address(id, &input.address),
                _ => Ok(()),
            });
        if let Err(error) = saved {
            if is_new {
                database.remove_account(id)?;
            }
            return Err(error);
        }
        database.set_account_problem(id, None)?;
        self.restart_account(&store, id)?;
        Ok(id)
    }

    /// Whether an account has a server in the user's own network.
    pub async fn has_local_server(&self) -> Result<bool> {
        let database = &self.profile.active()?.database;
        for account in database.accounts()? {
            if local::has_local_server(&database.mail_settings(account.id)?).await {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn restart_account(&self, store: &Arc<Store>, id: i64) -> Result<()> {
        self.workers().remove(&id);
        let accounts = store.database.accounts()?;
        if let Some(account) = accounts.iter().find(|other| other.id == id) {
            self.start(store, account);
        }
        (self.listener)(Event::AccountsChanged);
        Ok(())
    }

    /// Switches the services of an account on or off. What is on this device stays here.
    pub fn switch_services(&self, id: i64, wanted: &WantedServices) -> Result<()> {
        let store = Arc::clone(self.profile.active()?);
        let database = &store.database;
        let accounts = database.accounts()?;
        let account = accounts.iter().find(|account| account.id == id);
        let account = account.ok_or(Error::NotFound)?;
        // Nothing can be switched on that the account does not have.
        let mail = account.mail.map(|_| wanted.mail);
        let calendar = account.calendar.map(|_| wanted.calendar);
        let tasks = account.tasks.map(|_| wanted.tasks);
        let contacts = account.contacts.map(|_| wanted.contacts);
        database.set_services(id, mail, calendar, tasks, contacts)?;
        if ![mail, calendar, tasks, contacts].contains(&Some(true)) {
            // Nobody works on it, so nobody would take the message away.
            database.set_account_problem(id, None)?;
        }
        self.restart_account(&store, id)
    }

    /// Whether the client file from Google Cloud was imported.
    pub fn has_google_client(&self) -> Result<bool> {
        Ok(self.google_client()?.is_some())
    }

    fn google_client(&self) -> Result<Option<google::Client>> {
        let secret = self.secrets.get(GOOGLE_CLIENT)?;
        Ok(secret.and_then(|secret| google::Client::from_secret(&secret)))
    }

    pub fn import_google_client(&self, json: &str) -> Result<()> {
        let client = google::Client::from_file(json)?;
        self.secrets.set(GOOGLE_CLIENT, &client.to_secret())
    }

    /// Adds a Google account, or signs in again to the account `id`. `open` shows an address in the
    /// browser. Returns `None` when the sign-in was cancelled.
    pub async fn sign_in_google(
        &self,
        id: Option<i64>,
        color: &str,
        open: &(dyn Fn(&str) -> Result<()> + Sync),
    ) -> Result<Option<i64>> {
        if self.profile.demo_mode()? {
            return Err(Error::Invalid("turn off demo mode to add an account"));
        }
        let client = self.google_client()?.ok_or(Error::Invalid(
            "import the client file from Google Cloud first",
        ))?;
        let store = Arc::clone(self.profile.active()?);
        let database = &store.database;
        let expected = match id {
            Some(id) => {
                let accounts = database.accounts()?;
                let account = accounts.into_iter().find(|account| account.id == id);
                Some(account.ok_or(Error::NotFound)?)
            }
            None => None,
        };
        self.cancel_sign_in();
        let address = expected.as_ref().map(|account| account.address.as_str());
        let grant = tokio::select! {
            grant = google::sign_in(&self.google, &client, address, open) => grant?,
            () = self.sign_in_stopped.notified() => return Ok(None),
        };
        if address.is_some_and(|address| !address.eq_ignore_ascii_case(&grant.address)) {
            return Err(Error::Invalid(
                "this was another Google account. Choose the same address in the browser",
            ));
        }
        let accounts = database.accounts()?;
        let known = accounts.iter().find(|account| {
            account.kind == google::KIND && account.address.eq_ignore_ascii_case(&grant.address)
        });
        let id = match known {
            Some(account) => account.id,
            None => database.ensure_account(google::KIND, &grant.name, &grant.address, color)?,
        };
        // A service that the user has switched off stays off.
        let service = |allowed: bool, before: Option<bool>| allowed.then(|| before.unwrap_or(true));
        let mail = service(grant.mail, known.and_then(|account| account.mail));
        let calendar = service(grant.calendar, known.and_then(|account| account.calendar));
        let tasks = service(grant.tasks, known.and_then(|account| account.tasks));
        let contacts = service(grant.contacts, known.and_then(|account| account.contacts));
        let saved = self
            .secrets
            .set(&secrets::of_account(id), &grant.refresh_token)
            .and_then(|()| database.set_services(id, mail, calendar, tasks, contacts));
        if let Err(error) = saved {
            if known.is_none() {
                database.remove_account(id)?;
            }
            return Err(error);
        }
        if known.is_none() {
            let settings = MailSettings {
                login: grant.address,
                days: 90,
                ..MailSettings::default()
            };
            database.set_mail_settings(id, &settings)?;
        }
        database.set_account_problem(id, None)?;
        self.restart_account(&store, id)?;
        Ok(Some(id))
    }

    pub fn cancel_sign_in(&self) {
        self.sign_in_stopped.notify_waiters();
    }

    /// Deletes an account with its local data and password. The server keeps its mail.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.workers().remove(&id);
        let store = self.profile.active()?;
        if !self.profile.demo_mode()? {
            self.secrets.delete(&secrets::of_account(id))?;
        }
        for message in store.database.message_ids(id)? {
            store.files.forget(message);
        }
        store.database.remove_account(id)?;
        (self.listener)(Event::AccountsChanged);
        Ok(())
    }

    /// All settings and accounts as a file for another device, encrypted with a password.
    pub fn export_settings(&self, password: &str) -> Result<File> {
        if self.profile.demo_mode()? {
            return Err(Error::Invalid("turn off demo mode first"));
        }
        let database = &self.profile.active()?.database;
        let move_out = |account: Account| -> Result<MovedAccount> {
            Ok(MovedAccount {
                settings: database.mail_settings(account.id)?,
                secret: self.secrets.get(&secrets::of_account(account.id))?,
                kind: account.kind,
                address: account.address,
                name: account.name,
                label: account.label,
                color: account.color,
                notify: account.notify,
                calendars_visible: account.calendars_visible,
                mail: account.mail,
                calendar: account.calendar,
                tasks: account.tasks,
                contacts: account.contacts,
            })
        };
        let accounts = database.accounts()?.into_iter().map(move_out);
        let contents = Contents {
            accounts: accounts.collect::<Result<_>>()?,
            ui_state: self.profile.ui_state()?,
            app_settings: self.profile.app_settings()?,
            google_client: self.google_client()?.map(|client| client.to_secret()),
        };
        Ok(File {
            name: "almanacc-settings.json".into(),
            kind: "application/json".into(),
            content: transfer::seal(&contents, password)?.into_bytes(),
        })
    }

    /// Takes over the settings of a file and adds its accounts. Accounts that are here already stay
    /// as they are, because the file may be older. Must be called inside the async runtime.
    pub fn import_settings(&self, file: &str, password: &str) -> Result<Imported> {
        if self.profile.demo_mode()? {
            return Err(Error::Invalid("turn off demo mode first"));
        }
        let contents = transfer::open(file, password)?;
        let store = Arc::clone(self.profile.active()?);
        let known = store.database.accounts()?;
        if let Some(client) = contents.google_client.as_deref()
            && let Some(client) = google::Client::from_secret(client)
            // The sign-ins that are here belong to the client that is here.
            && !(self.has_google_client()? && known.iter().any(|a| a.kind == google::KIND))
        {
            self.secrets.set(GOOGLE_CLIENT, &client.to_secret())?;
        }
        let mut imported = Imported::default();
        for account in &contents.accounts {
            let is_known = known.iter().any(|other| {
                other.kind == account.kind && other.address.eq_ignore_ascii_case(&account.address)
            });
            if is_known || account.kind == demo::KIND {
                imported.skipped += 1;
                continue;
            }
            let MovedAccount {
                kind,
                name,
                address,
                color,
                ..
            } = account;
            let id = store.database.ensure_account(kind, name, address, color)?;
            if let Err(error) = self.move_in(&store.database, id, account) {
                store.database.remove_account(id)?;
                return Err(error);
            }
            self.restart_account(&store, id)?;
            imported.added += 1;
        }
        self.profile.set_app_settings(&contents.app_settings)?;
        if let Some(state) = &contents.ui_state {
            self.profile.set_ui_state(state)?;
        }
        Ok(imported)
    }

    fn move_in(&self, database: &Database, id: i64, account: &MovedAccount) -> Result<()> {
        if let Some(secret) = &account.secret {
            self.secrets.set(&secrets::of_account(id), secret)?;
        }
        database.set_mail_settings(id, &account.settings)?;
        let MovedAccount {
            label,
            name,
            color,
            notify,
            ..
        } = account;
        database.update_account(id, label, name, color, *notify)?;
        database.set_calendars_visible(id, account.calendars_visible)?;
        database.set_services(
            id,
            account.mail,
            account.calendar,
            account.tasks,
            account.contacts,
        )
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

    /// Creates, renames or deletes a folder. Unlike other changes this one needs the server.
    pub async fn change_folder(&self, account_id: i64, change: FolderChange) -> Result<()> {
        let change = change.checked()?;
        let (context, provider) = self
            .providers(Some(account_id))
            .pop()
            .ok_or(Error::Invalid("this account is not connected"))?;
        let database = &context.store.database;
        if let FolderChange::Create { name: new } | FolderChange::Rename { to: new, .. } = &change {
            let is_itself =
                |other: &str| matches!(&change, FolderChange::Rename { name, .. } if name == other);
            let taken = database.folders()?.into_iter().any(|folder| {
                folder.account_id == account_id
                    && folder.name.to_lowercase() == new.to_lowercase()
                    && !is_itself(&folder.name)
            });
            if taken {
                return Err(Error::Invalid("there is already a folder with this name"));
            }
        }
        // A sync that is halfway through would look for the old folders.
        let Ok(_turn) = timeout(FOLDER_PATIENCE, context.mail_turn.lock()).await else {
            return Err(Error::Invalid(
                "mail is still being downloaded. Try again in a moment",
            ));
        };
        // Changes that wait may still use the old name.
        context.push(provider.as_ref()).await?;
        let result = provider.change_folder(database, account_id, &change).await;
        context.tell(Event::MailChanged);
        // The mail of a deleted folder is somewhere else now.
        if !provider.is_local() {
            context.sync_wanted.store(true, Ordering::Relaxed);
            context.wake.notify_one();
        }
        result
    }

    /// Deletes the mail in the trash of an account for good. This one needs the server, too.
    pub async fn empty_trash(&self, account_id: i64) -> Result<()> {
        let (context, provider) = self
            .providers(Some(account_id))
            .pop()
            .ok_or(Error::Invalid("this account is not connected"))?;
        let database = &context.store.database;
        let Ok(_turn) = timeout(FOLDER_PATIENCE, context.mail_turn.lock()).await else {
            return Err(Error::Invalid(
                "mail is still being downloaded. Try again in a moment",
            ));
        };
        // What was just put into the trash is not there yet on the server.
        context.push(provider.as_ref()).await?;
        provider.empty_trash(database, account_id).await?;
        database.empty_trash(account_id)?;
        context.tell(Event::MailChanged);
        Ok(())
    }

    /// The connection to an account, or `None` for an account that exists only on this device.
    fn connected(&self, account_id: i64) -> Result<Option<(Arc<Context>, Services)>> {
        let workers = self.workers();
        let context = &workers.get(&account_id).ok_or(Error::NotFound)?.context;
        let accounts = context.store.database.accounts()?;
        if accounts
            .iter()
            .any(|a| a.id == account_id && a.kind == demo::KIND)
        {
            return Ok(None);
        }
        let services = context.services.as_ref().map_err(|_| NOT_CONNECTED)?;
        Ok(Some((Arc::clone(context), services.clone())))
    }

    /// Creates, renames or deletes a calendar. Unlike changes of events this one needs the server.
    pub async fn change_calendar(&self, account_id: i64, change: CollectionChange) -> Result<()> {
        let change = change.checked()?;
        let store = self.profile.active()?;
        let database = &store.database;
        let place = |id| {
            let (owner, remote_id) = database.calendar_place(id)?;
            if owner == account_id {
                Ok(remote_id)
            } else {
                Err(Error::NotFound)
            }
        };
        let connection = self.connected(account_id)?;
        let _turn;
        let provider = match &connection {
            Some((context, services)) => {
                _turn = turn(&context.calendar_turn).await?;
                Some(services.calendar.as_ref().ok_or(NOT_CONNECTED)?)
            }
            None => None,
        };
        match &change {
            CollectionChange::Create { name, color } => {
                let color = color.as_deref().unwrap_or("#0b57d0");
                if let Some(provider) = provider {
                    let created = provider.create_calendar(name, color).await?;
                    let id = database.add_remote_calendar(account_id, &created)?;
                    if created.color != color {
                        database.set_calendar_color(id, Some(color))?;
                    }
                } else {
                    database.add_calendar(account_id, name, color, false)?;
                }
            }
            CollectionChange::Rename { id, name } => {
                if let (Some(provider), Some(remote_id)) = (provider, place(*id)?) {
                    provider.rename_calendar(&remote_id, name).await?;
                }
                database.rename_calendar(*id, name)?;
            }
            CollectionChange::Delete { id } => {
                if let (Some(provider), Some(remote_id)) = (provider, place(*id)?) {
                    provider.delete_calendar(&remote_id).await?;
                }
                database.remove_calendar(*id)?;
            }
        }
        self.after_collection(Event::CalendarChanged, &connection);
        Ok(())
    }

    /// A whole calendar as a file. The server is asked, because this device has only a part of it,
    /// and that without the rules of repeating events.
    pub async fn export_calendar(&self, id: i64) -> Result<File> {
        let store = self.profile.active()?;
        let database = &store.database;
        let calendars = database.calendars()?;
        let calendar = calendars.iter().find(|calendar| calendar.id == id);
        let calendar = calendar.ok_or(Error::NotFound)?;
        let (account_id, remote_id) = database.calendar_place(id)?;
        let content = match (self.connected(account_id)?, remote_id) {
            (Some((context, services)), Some(remote_id)) => {
                let provider = services.calendar.as_ref().ok_or(NOT_CONNECTED)?;
                // Changes that still wait belong into the file, too.
                context.round_of_calendar(&**provider, false).await?;
                provider.export_calendar(&remote_id, &calendar.name).await?
            }
            _ => {
                let events = database.events_of(id)?;
                let parts = events
                    .iter()
                    .map(|event| export::component(&random_id(), event))
                    .collect::<Result<Vec<_>>>()?;
                export::file(&calendar.name, parts)
            }
        };
        Ok(File {
            name: format!("{}.ics", calendar.name),
            kind: "text/calendar".into(),
            content: content.into_bytes(),
        })
    }

    /// Adds the events of an iCalendar file to a calendar. This needs a connection, because this
    /// device does not know series.
    pub async fn import_calendar(&self, id: i64, text: &str) -> Result<Imported> {
        let store = self.profile.active()?;
        let database = &store.database;
        let calendars = database.calendars()?;
        let calendar = calendars.iter().find(|calendar| calendar.id == id);
        if calendar.ok_or(Error::NotFound)?.read_only {
            return Err(Error::Invalid("this calendar is read-only"));
        }
        let (account_id, remote_id) = database.calendar_place(id)?;
        let connection = self.connected(account_id)?;
        let result = match (&connection, remote_id) {
            (Some((_, services)), Some(remote_id)) => {
                let provider = services.calendar.as_ref().ok_or(NOT_CONNECTED)?;
                provider.import_calendar(&remote_id, text).await
            }
            _ => import_here(database, id, text),
        };
        // Even an import that failed may have brought something.
        self.after_collection(Event::CalendarChanged, &connection);
        result
    }

    /// Creates, renames or deletes a task list, like a calendar.
    pub async fn change_task_list(&self, account_id: i64, change: CollectionChange) -> Result<()> {
        let change = change.checked()?;
        let store = self.profile.active()?;
        let database = &store.database;
        let place = |id| {
            let (owner, remote_id) = database.task_list_place(id)?;
            if owner == account_id {
                Ok(remote_id)
            } else {
                Err(Error::NotFound)
            }
        };
        let connection = self.connected(account_id)?;
        let _turn;
        let provider = match &connection {
            Some((context, services)) => {
                _turn = turn(&context.tasks_turn).await?;
                Some(services.tasks.as_ref().ok_or(NOT_CONNECTED)?)
            }
            None => None,
        };
        match &change {
            CollectionChange::Create { name, color } => {
                let id = if let Some(provider) = provider {
                    let created = provider.create_list(name).await?;
                    database.add_remote_task_list(account_id, &created)?
                } else {
                    database.add_task_list(account_id, name)?
                };
                // No server keeps a color for a list.
                if color.is_some() {
                    database.set_task_list_color(id, color.as_deref())?;
                }
            }
            CollectionChange::Rename { id, name } => {
                if let (Some(provider), Some(remote_id)) = (provider, place(*id)?) {
                    provider.rename_list(&remote_id, name).await?;
                }
                database.rename_task_list(*id, name)?;
            }
            CollectionChange::Delete { id } => {
                if let (Some(provider), Some(remote_id)) = (provider, place(*id)?) {
                    provider.delete_list(&remote_id).await?;
                }
                database.remove_task_list(*id)?;
            }
        }
        self.after_collection(Event::TasksChanged, &connection);
        Ok(())
    }

    /// Creates, renames or deletes a contact list, like a calendar.
    pub async fn change_contact_list(
        &self,
        account_id: i64,
        change: CollectionChange,
    ) -> Result<()> {
        let change = change.checked()?;
        let store = self.profile.active()?;
        let database = &store.database;
        let place = |id| {
            let lists = database.contact_lists()?;
            if lists.iter().any(|list| list.id == id && list.is_main) {
                return Err(Error::Invalid("this list belongs to the account"));
            }
            let (owner, remote_id) = database.contact_list_place(id)?;
            if owner == account_id {
                Ok(remote_id)
            } else {
                Err(Error::NotFound)
            }
        };
        let connection = self.connected(account_id)?;
        let _turn;
        let provider = match &connection {
            Some((context, services)) => {
                _turn = turn(&context.contacts_turn).await?;
                Some(services.contacts.as_ref().ok_or(NOT_CONNECTED)?)
            }
            None => None,
        };
        match &change {
            CollectionChange::Create { name, .. } => {
                if let Some(provider) = provider {
                    let created = provider.create_list(name).await?;
                    database.add_remote_contact_list(account_id, &created)?;
                } else {
                    database.add_contact_list(account_id, name, false)?;
                }
            }
            CollectionChange::Rename { id, name } => {
                let remote_id = place(*id)?;
                if let (Some(provider), Some(remote_id)) = (provider, remote_id) {
                    provider.rename_list(&remote_id, name).await?;
                }
                database.rename_contact_list(*id, name)?;
            }
            CollectionChange::Delete { id } => {
                let remote_id = place(*id)?;
                if let (Some(provider), Some(remote_id)) = (provider, remote_id) {
                    provider.delete_list(&remote_id).await?;
                }
                database.remove_contact_list(*id)?;
            }
        }
        self.after_collection(Event::ContactsChanged, &connection);
        Ok(())
    }

    /// A contact list, or all contacts of an account, as a file of vCards.
    pub async fn export_contacts(&self, account_id: i64, list_id: Option<i64>) -> Result<File> {
        let store = self.profile.active()?;
        let database = &store.database;
        let accounts = database.accounts()?;
        let account = accounts.iter().find(|account| account.id == account_id);
        let account = account.ok_or(Error::NotFound)?;
        let mut lists = database.contact_lists()?;
        lists.retain(|list| list.account_id == account_id);
        let name = match list_id {
            Some(id) => {
                let list = lists.iter().find(|list| list.id == id);
                list.ok_or(Error::NotFound)?.name.clone()
            }
            None if account.label.is_empty() => account.address.clone(),
            None => account.label.clone(),
        };
        let mut content = None;
        if let Some((context, services)) = self.connected(account_id)? {
            let provider = services.contacts.as_ref().ok_or(NOT_CONNECTED)?;
            // Changes that still wait belong into the file, too.
            context.round_of_contacts(&**provider, false).await?;
            let remote_ids = lists
                .iter()
                .filter(|list| list_id.is_none_or(|id| id == list.id))
                .filter_map(|list| database.contact_list_place(list.id).ok()?.1)
                .collect::<Vec<_>>();
            content = provider.export(&remote_ids).await?;
        }
        let content = match content {
            Some(content) => content,
            None => database
                .cards_of(account_id, list_id)?
                .iter()
                .map(|card| vcard::create(&random_id(), card).write())
                .collect(),
        };
        if content.is_empty() {
            return Err(Error::Invalid("there are no contacts to export"));
        }
        Ok(File {
            name: format!("{name}.vcf"),
            kind: "text/vcard".into(),
            content: content.into_bytes(),
        })
    }

    /// Adds the contacts of a vCard file to a list. They go to the server one after another.
    pub fn import_contacts(&self, list_id: i64, text: &str) -> Result<Imported> {
        let cards: Vec<_> = vcard::parse_all(text)
            .iter()
            .filter_map(|content| Some((vcard::read(content)?, content.write())))
            .collect();
        if cards.is_empty() {
            return Err(Error::Invalid("there are no contacts in this file"));
        }
        let store = self.profile.active()?;
        let imported = store.database.import_contacts(list_id, cards, now())?;
        self.push();
        Ok(imported)
    }

    /// A calendar can be a task list, too, so both are synced.
    fn after_collection(&self, event: Event, connection: &Option<(Arc<Context>, Services)>) {
        (self.listener)(event);
        if let Some((context, _)) = connection {
            context.plans_wanted.store(true, Ordering::Relaxed);
            context.sync_wanted.store(true, Ordering::Relaxed);
            context.wake.notify_one();
        }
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
                let mail = worker.context.services.as_ref().ok()?.mail.as_ref()?;
                Some((Arc::clone(&worker.context), Arc::clone(mail)))
            })
            .collect()
    }

    /// Connects the services of an account that are switched on.
    fn services(&self, store: &Store, account: &Account) -> Result<Services> {
        let (mail, calendar) = (account.mail == Some(true), account.calendar == Some(true));
        let tasks = account.tasks == Some(true);
        let contacts = account.contacts == Some(true);
        if account.kind == demo::KIND {
            let provider = Arc::new(demo::DemoMail::new(&account.address));
            return Ok(Services {
                mail: mail.then_some(provider as _),
                ..Services::default()
            });
        }
        if !mail && !calendar && !tasks && !contacts {
            return Ok(Services::default());
        }
        let settings = store.database.mail_settings(account.id)?;
        let secret = self
            .secrets
            .get(&secrets::of_account(account.id))?
            .ok_or_else(|| Error::SignIn("the password is missing".into()))?;
        if account.kind == caldav::KIND {
            let provider = Arc::new(caldav::CalDav::new(&settings, secret)?);
            return Ok(Services {
                mail: None,
                calendar: calendar.then(|| Arc::clone(&provider) as _),
                tasks: tasks.then(|| Arc::clone(&provider) as _),
                contacts: contacts.then_some(provider as _),
            });
        }
        if account.kind != google::KIND {
            let provider = Arc::new(imap::ImapMail::new(settings, secret));
            return Ok(Services {
                mail: mail.then_some(provider as _),
                ..Services::default()
            });
        }
        let client = self
            .google_client()?
            .ok_or_else(|| Error::SignIn("the Google client is missing".into()))?;
        let api = Arc::new(google::Api::new(self.google.clone(), client, secret));
        Ok(Services {
            mail: mail.then(|| Arc::new(Gmail::new(Arc::clone(&api), settings.days)) as _),
            calendar: calendar
                .then(|| Arc::new(google::calendar::GoogleCalendar::new(Arc::clone(&api))) as _),
            tasks: tasks.then(|| Arc::new(google::tasks::GoogleTasks::new(Arc::clone(&api))) as _),
            contacts: contacts.then(|| Arc::new(google::contacts::GoogleContacts::new(api)) as _),
        })
    }

    fn workers(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Worker>> {
        self.workers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Everything that the tasks of one account share.
struct Context {
    account_id: i64,
    /// Or why there is none.
    services: Result<Services>,
    store: Arc<Store>,
    listener: Listener,
    wake: Notify,
    /// The server can be reached again.
    connected: Notify,
    /// Only the user can solve the problem of this account.
    stuck: AtomicBool,
    /// Held while mail is synced, or while its folders are changed.
    mail_turn: tokio::sync::Mutex<()>,
    /// The same for the list of calendars.
    calendar_turn: tokio::sync::Mutex<()>,
    /// The same for task lists.
    tasks_turn: tokio::sync::Mutex<()>,
    /// The same for contact lists.
    contacts_turn: tokio::sync::Mutex<()>,
    sync_wanted: AtomicBool,
    /// Calendar, tasks and contacts are due even while mail comes in slices.
    plans_wanted: AtomicBool,
    /// The number of the sync that has finished last.
    rounds: watch::Sender<u64>,
    /// The number of the sync that has begun last.
    begun: AtomicU64,
}

const NOT_CONNECTED: Error = Error::Invalid("this account is not connected");

async fn turn(lock: &tokio::sync::Mutex<()>) -> Result<tokio::sync::MutexGuard<'_, ()>> {
    timeout(FOLDER_PATIENCE, lock.lock())
        .await
        .map_err(|_| Error::Invalid("the account is still being synced. Try again in a moment"))
}

/// How long a change of a folder or calendar waits for a sync.
const FOLDER_PATIENCE: Duration = Duration::from_secs(20);

/// Syncing many accounts at once would only make each of them slower.
static AT_ONCE: Semaphore = Semaphore::const_new(4);

impl Context {
    fn tell(&self, event: Event) {
        (self.listener)(event);
    }

    /// Sends local changes and syncs, as often as necessary.
    async fn work(self: Arc<Self>) {
        let database = &self.store.database;
        let services = match &self.services {
            Ok(services) => services.clone(),
            Err(error) => {
                self.note(Some(error));
                loop {
                    self.wake.notified().await;
                    let round = self.begun.fetch_add(1, Ordering::Relaxed) + 1;
                    self.rounds.send_replace(round);
                }
            }
        };
        let _ = database.release_operations(self.account_id);
        // The reason for an earlier failure may be gone, for example after a new sign-in.
        let _ = database.hurry_operations(self.account_id);
        let _ = database.hurry_event_changes(self.account_id);
        let _ = database.hurry_task_changes(self.account_id);
        let _ = database.hurry_contact_changes(self.account_id);
        let mut failures = 0;
        let mut next_sync = Instant::now();
        let mut more: Option<More> = None;
        let mut plans_at: Option<Instant> = None;
        let calendar = services.calendar.as_ref().map(|c| c.poll_interval());
        let tasks = services.tasks.as_ref().map(|t| t.poll_interval());
        let contacts = services.contacts.as_ref().map(|c| c.poll_interval());
        // Calendar, tasks and contacts are synced together.
        let plans_interval = [calendar, tasks, contacts].into_iter().flatten().min();
        loop {
            let wanted = self.sync_wanted.swap(false, Ordering::Relaxed);
            if wanted {
                self.begun.fetch_add(1, Ordering::Relaxed);
            }
            // While mail comes in slices, calendar and tasks keep their own pace.
            let plans_wanted = self.plans_wanted.swap(false, Ordering::Relaxed);
            let with_plans = wanted
                && plans_interval.is_some_and(|interval| {
                    plans_wanted
                        || more.is_none()
                        || plans_at.is_none_or(|at| at.elapsed() >= interval)
                });
            let (result, left) = self.round(&services, wanted, with_plans).await;
            if wanted {
                if left.is_some() || more.is_some() {
                    self.tell(Event::Remaining {
                        account_id: self.account_id,
                        messages: left.map_or(0, |more| more.messages),
                    });
                }
                more = left;
            }
            if with_plans {
                plans_at = Some(Instant::now());
            }
            if let Some(more) = more.filter(|_| wanted) {
                next_sync = Instant::now() + more.wait;
            } else if wanted && result.is_ok() {
                let mail = services.mail.as_ref().and_then(|mail| mail.poll_interval());
                // A century is as good as never.
                next_sync = Instant::now()
                    + mail
                        .into_iter()
                        .chain(plans_interval)
                        .min()
                        .unwrap_or(Duration::from_secs(100 * 365 * 24 * 3600));
            }
            if wanted {
                let round = self.begun.load(Ordering::Relaxed);
                self.rounds.send_replace(round);
            }
            let mut wake_at = next_sync;
            match &result {
                Ok(()) => {
                    if failures > 0 {
                        failures = 0;
                        self.connected.notify_one();
                        let _ = database.hurry_operations(self.account_id);
                        let _ = database.hurry_event_changes(self.account_id);
                        let _ = database.hurry_task_changes(self.account_id);
                        let _ = database.hurry_contact_changes(self.account_id);
                    }
                    // A problem of the calendar or the tasks stays until they were tried again.
                    if wanted && (with_plans || plans_interval.is_none()) {
                        self.note(None);
                    }
                    let mail = services.mail.is_some();
                    let calendar = services.calendar.is_some();
                    let tasks = services.tasks.is_some();
                    let contacts = services.contacts.is_some();
                    let due = [
                        mail.then(|| database.next_operation_at(self.account_id)),
                        calendar.then(|| database.next_event_change_at(self.account_id)),
                        tasks.then(|| database.next_task_change_at(self.account_id)),
                        contacts.then(|| database.next_contact_change_at(self.account_id)),
                    ];
                    if let Some(due) = due.into_iter().flatten().flatten().flatten().min() {
                        let seconds = u64::try_from(due - now()).unwrap_or(0);
                        wake_at = wake_at.min(Instant::now() + Duration::from_secs(seconds));
                    }
                }
                // The other service goes on.
                Err(error) if more.is_some() => {
                    // The mail has just arrived, so there is a connection.
                    if !matches!(error, Error::Offline(_)) {
                        self.note(Some(error));
                    }
                }
                Err(error) => {
                    // A short break is no news: the next attempt is only seconds away.
                    if failures > 0 || !matches!(error, Error::Offline(_)) {
                        self.note(Some(error));
                    }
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

    /// Sends local changes and, if wanted, syncs. All services work at the same time, and a problem
    /// with one does not stop the others. Also returns what is left of the mail.
    async fn round(
        &self,
        services: &Services,
        with_mail: bool,
        with_plans: bool,
    ) -> (Result<()>, Option<More>) {
        if with_mail {
            self.tell(Event::Syncing { active: true });
        }
        let mail = async {
            let Some(mail) = &services.mail else {
                return Ok(None);
            };
            let _turn = self.mail_turn.lock().await;
            self.push(mail.as_ref()).await?;
            if !with_mail {
                return Ok(None);
            }
            self.sync(mail.as_ref()).await
        };
        let calendar = async {
            match &services.calendar {
                Some(calendar) => self.round_of_calendar(calendar.as_ref(), with_plans).await,
                None => Ok(()),
            }
        };
        let tasks = async {
            match &services.tasks {
                Some(tasks) => self.round_of_tasks(tasks.as_ref(), with_plans).await,
                None => Ok(()),
            }
        };
        let contacts = async {
            match &services.contacts {
                Some(contacts) => self.round_of_contacts(contacts.as_ref(), with_plans).await,
                None => Ok(()),
            }
        };
        let (mail, calendar, tasks, contacts) = tokio::join!(mail, calendar, tasks, contacts);
        let plans = calendar.and(tasks).and(contacts);
        if with_mail {
            self.tell(Event::Syncing { active: false });
        }
        match mail {
            Ok(more) => (plans, more),
            Err(error) => (Err(error), None),
        }
    }

    async fn round_of_calendar(&self, provider: &dyn CalendarProvider, sync: bool) -> Result<()> {
        let (database, id) = (&self.store.database, self.account_id);
        let _own_turn = self.calendar_turn.lock().await;
        let sent = calendar::push(database, provider, id, now()).await?;
        if sent.any {
            self.tell(Event::CalendarChanged);
            self.tell(Event::Notices);
        }
        if !sync && !sent.series {
            return Ok(());
        }
        let _turn = AT_ONCE.acquire().await;
        let result = provider.sync(database, id).await;
        // Even a sync that failed may have brought something.
        if !matches!(result, Ok(false)) {
            self.tell(Event::CalendarChanged);
        }
        result.map(|_| ())
    }

    async fn round_of_tasks(&self, provider: &dyn TaskProvider, sync: bool) -> Result<()> {
        let (database, id) = (&self.store.database, self.account_id);
        let _own_turn = self.tasks_turn.lock().await;
        if tasks::push(database, provider, id, now()).await? {
            self.tell(Event::TasksChanged);
            self.tell(Event::Notices);
        }
        if !sync {
            return Ok(());
        }
        let _turn = AT_ONCE.acquire().await;
        let result = provider.sync(database, id).await;
        if !matches!(result, Ok(false)) {
            self.tell(Event::TasksChanged);
        }
        result.map(|_| ())
    }

    async fn round_of_contacts(&self, provider: &dyn ContactProvider, sync: bool) -> Result<()> {
        let (database, id) = (&self.store.database, self.account_id);
        let _own_turn = self.contacts_turn.lock().await;
        if contacts::push(database, provider, id, now()).await? {
            self.tell(Event::ContactsChanged);
            self.tell(Event::Notices);
        }
        if !sync {
            return Ok(());
        }
        let _turn = AT_ONCE.acquire().await;
        let result = provider.sync(database, id).await;
        if !matches!(result, Ok(false)) {
            self.tell(Event::ContactsChanged);
        }
        result.map(|_| ())
    }

    /// Waits for the server to announce changes.
    async fn listen(self: Arc<Self>) {
        let Ok(Services {
            mail: Some(provider),
            ..
        }) = &self.services
        else {
            return;
        };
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

    async fn sync(&self, provider: &dyn MailProvider) -> Result<Option<More>> {
        let _turn = AT_ONCE.acquire().await;
        let database = &self.store.database;
        let run = database.start_sync_run(SyncTrigger::App, true, now())?;
        let progress = || self.tell(Event::MailChanged);
        let result = provider.sync(database, self.account_id, &progress).await;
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
        Ok(synced.more)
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
            Error::Offline(server) => format!("offline:{server}"),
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
        Error::Offline(_) => Duration::from_secs(
            (FIRST_OFFLINE_PAUSE << failures.min(10)).min(LONGEST_OFFLINE_PAUSE),
        ),
        _ => Duration::from_secs((FIRST_PAUSE << failures.min(10)).min(LONGEST_PAUSE)),
    }
}
