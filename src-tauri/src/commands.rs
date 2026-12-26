//! Everything the UI can call.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use almanacc_core::{
    APP_NAME, Error,
    files::Files,
    model::{
        Account, Attachment, Calendar, CollectionChange, Contact, ContactList, Conversation, Draft,
        Event, Folder, FolderChange, MailChange, MailSettings, Message, MessageState, Notice,
        Recipient, SyncRun, Task, TaskList, ThreadRef, UnreadCount,
    },
    outbox,
    sanitize::{RemoteImages, sanitize},
    storage::{Database, Imported},
    sync::now,
};
use almanacc_providers::{
    discover,
    hub::{AccountInput, Event as HubEvent, Hub, WantedServices},
    local,
    profile::{AppSettings, Profile},
    series,
};
use percent_encoding::percent_decode_str;
use serde::{Serialize, Serializer};
use tauri::{
    AppHandle, State,
    ipc::{Channel, InvokeBody, Request},
};
use tauri_plugin_almanacc_android::{Access, access, allow_local_network};
use tauri_plugin_opener::OpenerExt;

use crate::{app::MAIL_SCHEME, attachments, mail_frame};

pub type ProfileState<'a> = State<'a, Arc<Profile>>;
pub type HubState<'a> = State<'a, Arc<Hub>>;
type CommandResult<T> = Result<T, CommandError>;

/// Where the UI listens for changes. It is replaced when the page loads again.
#[derive(Default)]
pub struct Watcher(Mutex<Option<Channel<HubEvent>>>);

impl Watcher {
    pub fn tell(&self, event: HubEvent) {
        if let Ok(channel) = self.0.lock()
            && let Some(channel) = channel.as_ref()
        {
            // Fails only while the page is gone.
            let _ = channel.send(event);
        }
    }
}

pub struct CommandError(Error);

impl<T: Into<Error>> From<T> for CommandError {
    fn from(error: T) -> Self {
        Self(error.into())
    }
}

impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
    demo_mode: bool,
    /// Whether this device can keep passwords of accounts.
    accounts_supported: bool,
    /// Whether the app has a menu bar or tray icon and can start at login.
    desktop: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageFrame {
    url: String,
    sandbox: &'static str,
    blocked_images: usize,
}

/// What came of an attempt to add or change an account.
#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum AccountResult {
    Saved {
        id: i64,
    },
    /// The user can decide to trust this one certificate.
    Certificate {
        host: String,
        fingerprint: String,
    },
    SignIn {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

#[tauri::command(async)]
pub fn app_info(profile: ProfileState<'_>, hub: HubState<'_>) -> CommandResult<AppInfo> {
    Ok(AppInfo {
        name: APP_NAME,
        version: env!("CARGO_PKG_VERSION"),
        demo_mode: profile.demo_mode()?,
        accounts_supported: hub.accounts_supported(),
        desktop: cfg!(desktop),
    })
}

#[tauri::command]
pub async fn set_demo_mode(
    profile: ProfileState<'_>,
    hub: HubState<'_>,
    enabled: bool,
) -> CommandResult<()> {
    profile.set_demo_mode(enabled)?;
    Ok(hub.restart()?)
}

#[tauri::command(async)]
pub fn watch(watcher: State<'_, Watcher>, channel: Channel<HubEvent>) {
    if let Ok(mut current) = watcher.0.lock() {
        *current = Some(channel);
    }
}

/// Reminders of Android have to fit what the user has just changed.
fn plans_changed() {
    #[cfg(target_os = "android")]
    crate::android::plans_changed();
}

/// Defines commands that pass their arguments to a method of the active database.
macro_rules! database_commands {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $output:ty = $call:expr;)*) => {
        $(#[tauri::command(async)]
        pub fn $name(profile: ProfileState<'_>, $($argument: $kind),*) -> CommandResult<$output> {
            let call: fn(&Database, $($kind),*) -> almanacc_core::Result<$output> = $call;
            Ok(call(&profile.active()?.database, $($argument),*)?)
        })*
    };
}

/// The same for commands that leave something for the server.
macro_rules! server_commands {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $output:ty = $call:expr;)*) => {
        $(#[tauri::command(async)]
        pub fn $name(
            profile: ProfileState<'_>, hub: HubState<'_>, $($argument: $kind),*
        ) -> CommandResult<$output> {
            let call: fn(&Database, $($kind),*) -> almanacc_core::Result<$output> = $call;
            let output = call(&profile.active()?.database, $($argument),*)?;
            hub.push();
            plans_changed();
            Ok(output)
        })*
    };
}

database_commands! {
    accounts() -> Vec<Account> = |db| db.accounts();
    account_settings(id: i64) -> MailSettings = |db, id| db.mail_settings(id);
    folders() -> Vec<Folder> = |db| db.folders();
    unread_counts() -> Vec<UnreadCount> = |db| db.unread_counts();
    conversations(mailbox: String, account_id: Option<i64>, limit: u32, offset: u32)
        -> Vec<Conversation> = |db, mailbox, account, limit, offset| {
            db.conversations(&mailbox, account, limit, offset)
        };
    search_messages(query: String, limit: u32) -> Vec<Conversation> =
        |db, query, limit| db.search(&query, limit);
    thread(thread: ThreadRef, mailbox: String) -> Vec<Message> =
        |db, thread, mailbox| db.thread(&thread, &mailbox);
    draft(id: i64) -> Draft = |db, id| db.draft(id);
    recipients(text: String, limit: u32) -> Vec<Recipient> =
        |db, text, limit| db.recipients(&text, limit);
    contact_lists() -> Vec<ContactList> = |db| db.contact_lists();
    set_contact_list_visible(id: i64, visible: bool) -> () =
        |db, id, visible| db.set_contact_list_visible(id, visible);
    contacts() -> Vec<Contact> = |db| db.contacts();
    notices() -> Vec<Notice> = |db| db.take_notices();
    trust_images(address: String) -> () = |db, address| db.trust_images_from(&address);
    calendars() -> Vec<Calendar> = |db| db.calendars();
    set_calendar_visible(id: i64, visible: bool) -> () =
        |db, id, visible| db.set_calendar_visible(id, visible);
    set_calendar_color(id: i64, color: Option<String>) -> () =
        |db, id, color| db.set_calendar_color(id, color.as_deref());
    set_calendars_visible(id: i64, visible: bool) -> () =
        |db, id, visible| db.set_calendars_visible(id, visible);
    events(from: i64, to: i64, from_date: String, to_date: String) -> Vec<Event> =
        |db, from, to, from_date, to_date| db.events((from, to), (&from_date, &to_date));
    task_lists() -> Vec<TaskList> = |db| db.task_lists();
    set_task_list_visible(id: i64, visible: bool) -> () =
        |db, id, visible| db.set_task_list_visible(id, visible);
    set_task_list_color(id: i64, color: Option<String>) -> () =
        |db, id, color| db.set_task_list_color(id, color.as_deref());
    tasks() -> Vec<Task> = |db| db.tasks();
    sync_runs(limit: u32) -> Vec<SyncRun> = |db, limit| db.sync_runs(limit);
}

server_commands! {
    save_event(event: Event) -> i64 = |db, event| db.save_event(&event, now());
    delete_event(id: i64) -> () = |db, id| db.delete_event(id, now());
    save_series(event: Event, following: bool, new_rule: bool) -> i64 =
        |db, event, following, new_rule| series::save(db, &event, following, new_rule, now());
    delete_series(id: i64, following: bool) -> i64 =
        |db, id, following| series::delete(db, id, following, now());
    undo_series(id: i64) -> bool = |db, id| db.undo_series(id, now());
    save_task(task: Task) -> i64 = |db, task| db.save_task(&task, now());
    delete_task(id: i64) -> () = |db, id| db.delete_task(id, now());
    save_contact(contact: Contact) -> i64 = |db, contact| db.save_contact(&contact, now());
    delete_contact(id: i64) -> () = |db, id| db.delete_contact(id, now());
    change_threads(threads: Vec<ThreadRef>, mailbox: String, change: MailChange)
        -> Vec<MessageState> = |db, threads, mailbox, change| {
            db.change_threads(&threads, &mailbox, &change)
        };
    restore_messages(states: Vec<MessageState>) -> () = |db, states| db.restore_messages(&states);
    save_draft(draft: Draft) -> i64 = |db, draft| db.save_draft(&draft, now());
    delete_draft(id: i64) -> () = |db, id| db.delete_draft(id, now());
    send_draft(id: i64, delay: u32) -> () = |db, id, delay| {
        let address = db.message(id)?.sender_address;
        let message_id = outbox::new_message_id(&address);
        db.queue_draft(id, &message_id, now(), now() + i64::from(delay))
    };
    cancel_send(id: i64) -> bool = |db, id| db.cancel_send(id, now());
}

#[tauri::command(async)]
pub fn ui_state(profile: ProfileState<'_>) -> CommandResult<Option<String>> {
    Ok(profile.ui_state()?)
}

#[tauri::command(async)]
pub fn set_ui_state(profile: ProfileState<'_>, state: &str) -> CommandResult<()> {
    Ok(profile.set_ui_state(state)?)
}

#[tauri::command(async)]
pub fn app_settings(profile: ProfileState<'_>) -> CommandResult<AppSettings> {
    Ok(profile.app_settings()?)
}

#[tauri::command(async)]
pub fn set_app_settings(profile: ProfileState<'_>, settings: AppSettings) -> CommandResult<()> {
    profile.set_app_settings(&settings)?;
    plans_changed();
    Ok(())
}

/// What the phone allows for new mail. See `access` of the Android plugin.
#[tauri::command]
pub async fn background_access(app: AppHandle, ask: Option<String>) -> Access {
    access(&app, ask.as_deref()).await
}

/// Saves all settings and accounts, encrypted, where the user wants them. Returns the place.
#[tauri::command]
pub async fn export_settings(
    app: AppHandle,
    hub: HubState<'_>,
    password: String,
) -> CommandResult<Option<String>> {
    let file = hub.export_settings(&password)?;
    Ok(attachments::export(&app, &file).await?)
}

#[tauri::command]
pub async fn import_settings(
    app: AppHandle,
    hub: HubState<'_>,
    file: String,
    password: String,
) -> CommandResult<Imported> {
    let imported = hub.import_settings(&file, &password)?;
    open_local_network(&app, &hub).await?;
    Ok(imported)
}

/// Asks for access to the user's own network if an account needs it, and starts again with it.
pub async fn open_local_network(app: &AppHandle, hub: &Hub) -> almanacc_core::Result<()> {
    if cfg!(target_os = "android") && hub.has_local_server().await? {
        let answer = allow_local_network(app).await;
        if answer.asked && answer.allowed {
            hub.restart()?;
        }
    }
    Ok(())
}

/// Suggests servers for an address.
#[tauri::command]
pub async fn discover_mail(kind: String, address: String) -> MailSettings {
    if kind == "icloud" {
        return MailSettings {
            login: address,
            ..discover::icloud()
        };
    }
    discover::discover(&address).await
}

#[tauri::command]
pub async fn save_account(
    hub: HubState<'_>,
    app: AppHandle,
    account: AccountInput,
) -> CommandResult<AccountResult> {
    if local::has_local_server(&account.settings).await && !allow_local_network(&app).await.allowed
    {
        return Ok(AccountResult::Failed {
            reason:
                "this server is in your own network, and Android does not let Almanacc use it. \
                     Allow “Nearby devices” in the Android settings of the app"
                    .into(),
        });
    }
    Ok(match hub.save_account(account).await {
        Ok(id) => AccountResult::Saved { id },
        Err(Error::Certificate { host, fingerprint }) => {
            AccountResult::Certificate { host, fingerprint }
        }
        Err(Error::SignIn(reason)) => AccountResult::SignIn { reason },
        Err(error) => AccountResult::Failed {
            reason: error.to_string(),
        },
    })
}

#[tauri::command(async)]
pub fn remove_account(hub: HubState<'_>, id: i64) -> CommandResult<()> {
    Ok(hub.remove_account(id)?)
}

#[tauri::command]
pub async fn switch_services(
    hub: HubState<'_>,
    id: i64,
    wanted: WantedServices,
) -> CommandResult<()> {
    Ok(hub.switch_services(id, &wanted)?)
}

#[tauri::command(async)]
pub fn has_google_client(hub: HubState<'_>) -> CommandResult<bool> {
    Ok(hub.has_google_client()?)
}

/// Keeps the client from a file of Google Cloud in the secret storage.
#[tauri::command(async)]
pub fn import_google_client(hub: HubState<'_>, json: &str) -> CommandResult<()> {
    Ok(hub.import_google_client(json)?)
}

/// Signs in with the system browser. Returns nothing when the user has cancelled it.
#[tauri::command]
pub async fn sign_in_google(
    app: AppHandle,
    hub: HubState<'_>,
    id: Option<i64>,
    color: String,
) -> CommandResult<Option<i64>> {
    let open = |url: &str| {
        app.opener()
            .open_url(url, None::<&str>)
            .map_err(|_| Error::Invalid("no browser could be opened"))
    };
    let result = hub.sign_in_google(id, &color, &open).await;
    // The browser is still in front.
    #[cfg(desktop)]
    if !matches!(result, Ok(None)) {
        crate::desktop::show_window(&app);
    }
    Ok(result?)
}

#[tauri::command(async)]
pub fn cancel_sign_in(hub: HubState<'_>) {
    hub.cancel_sign_in();
}

/// `by_user` is false when the window only came back to the front.
#[tauri::command]
pub async fn sync_now(hub: HubState<'_>, by_user: bool) -> CommandResult<()> {
    hub.sync_now(by_user).await;
    Ok(())
}

#[tauri::command]
pub async fn load_older(
    hub: HubState<'_>,
    mailbox: String,
    account_id: Option<i64>,
) -> CommandResult<usize> {
    Ok(hub.load_older(account_id, &mailbox).await?)
}

#[tauri::command]
pub async fn search_servers(hub: HubState<'_>, query: String) -> CommandResult<usize> {
    Ok(hub.search(&query).await?)
}

#[tauri::command]
pub async fn change_folder(
    hub: HubState<'_>,
    account_id: i64,
    change: FolderChange,
) -> CommandResult<()> {
    Ok(hub.change_folder(account_id, change).await?)
}

#[tauri::command]
pub async fn empty_trash(hub: HubState<'_>, account_id: i64) -> CommandResult<()> {
    Ok(hub.empty_trash(account_id).await?)
}

#[tauri::command]
pub async fn change_calendar(
    hub: HubState<'_>,
    account_id: i64,
    change: CollectionChange,
) -> CommandResult<()> {
    Ok(hub.change_calendar(account_id, change).await?)
}

/// Saves a calendar to the downloads and returns the path of the file.
#[tauri::command]
pub async fn export_calendar(
    app: AppHandle,
    hub: HubState<'_>,
    id: i64,
) -> CommandResult<Option<String>> {
    let file = hub.export_calendar(id).await?;
    Ok(attachments::export(&app, &file).await?)
}

#[tauri::command]
pub async fn change_task_list(
    hub: HubState<'_>,
    account_id: i64,
    change: CollectionChange,
) -> CommandResult<()> {
    Ok(hub.change_task_list(account_id, change).await?)
}

/// Adds the events of an iCalendar file to a calendar.
#[tauri::command]
pub async fn import_calendar(hub: HubState<'_>, id: i64, text: String) -> CommandResult<Imported> {
    Ok(hub.import_calendar(id, &text).await?)
}

#[tauri::command]
pub async fn change_contact_list(
    hub: HubState<'_>,
    account_id: i64,
    change: CollectionChange,
) -> CommandResult<()> {
    Ok(hub.change_contact_list(account_id, change).await?)
}

/// Saves a contact list, or all contacts of an account, to the downloads and returns the path.
#[tauri::command]
pub async fn export_contacts(
    app: AppHandle,
    hub: HubState<'_>,
    account_id: i64,
    list_id: Option<i64>,
) -> CommandResult<Option<String>> {
    let file = hub.export_contacts(account_id, list_id).await?;
    Ok(attachments::export(&app, &file).await?)
}

/// Adds the contacts of a vCard file to a list.
#[tauri::command(async)]
pub fn import_contacts(hub: HubState<'_>, list_id: i64, text: &str) -> CommandResult<Imported> {
    Ok(hub.import_contacts(list_id, text)?)
}

#[tauri::command(async)]
pub fn message_frame(
    profile: ProfileState<'_>,
    id: i64,
    show_images: bool,
    width: Option<u32>,
) -> CommandResult<MessageFrame> {
    let database = &profile.active()?.database;
    let show_images = show_images || database.images_trusted(id)?;
    let images = if show_images {
        RemoteImages::Allow
    } else {
        RemoteImages::Block
    };
    let blocked_images = sanitize(&database.message_body(id)?, images, None).blocked_images;
    let mut url = format!("{}/{id}", mail_frame::origin(MAIL_SCHEME));
    if show_images {
        url += "?images";
    }
    if let Some(width) = width {
        url += &format!("{}width={width}", if show_images { '&' } else { '?' });
    }
    Ok(MessageFrame {
        url,
        sandbox: mail_frame::SANDBOX,
        blocked_images,
    })
}

/// Keeps a file for a draft. The body is the content, the header `name` its encoded name.
#[tauri::command(async)]
pub fn attach_file(profile: ProfileState<'_>, request: Request<'_>) -> CommandResult<Attachment> {
    let content = match request.body() {
        InvokeBody::Raw(content) => content.clone(),
        // Android has no other way to pass bytes.
        InvokeBody::Json(json) => serde_json::from_value(json.clone())
            .map_err(|_| Error::Invalid("the file has no content"))?,
    };
    let name = request
        .headers()
        .get("name")
        .and_then(|name| name.to_str().ok())
        .unwrap_or("attachment");
    let files: &Files = &profile.active()?.files;
    Ok(Attachment {
        name: percent_decode_str(name).decode_utf8_lossy().into_owned(),
        size: content.len() as u64,
        file: Some(files.add_draft_file(&almanacc_core::random_id(), &content)?),
        ..Attachment::default()
    })
}

/// Downloads a message, so that its attachments can be sent from another account.
#[tauri::command]
pub async fn fetch_message(hub: HubState<'_>, id: i64) -> CommandResult<()> {
    hub.raw(id).await?;
    Ok(())
}

/// Saves an attachment to the downloads and returns its path.
#[tauri::command]
pub async fn save_attachment(
    app: AppHandle,
    hub: HubState<'_>,
    message: i64,
    index: usize,
) -> CommandResult<PathBuf> {
    let file = hub.attachment(message, index).await?;
    Ok(attachments::save(&app, &file)?)
}

/// Opens an attachment with the system's app for it, or shows it in its folder when opening it
/// could run something.
#[tauri::command]
pub async fn open_attachment(
    app: AppHandle,
    hub: HubState<'_>,
    message: i64,
    index: usize,
) -> CommandResult<()> {
    let file = hub.attachment(message, index).await?;
    Ok(attachments::open(&app, &file)?)
}
