use std::sync::Arc;

use almanacc_core::{
    APP_NAME, Error,
    model::{
        Account, Calendar, Contact, Conversation, Draft, Event, Folder, MailChange, Message,
        MessageState, SyncRun, SyncTrigger, Task, TaskList, ThreadRef, UnreadCount,
    },
    sanitize::{RemoteImages, is_openable, sanitize},
    storage::Database,
    sync,
};
use almanacc_providers::profile::Profile;
use serde::{Serialize, Serializer};
use tauri::{
    AppHandle, Manager, State, Url, WebviewUrl, WebviewWindowBuilder,
    http::{Request, Response},
};
use tauri_plugin_opener::OpenerExt;

use crate::mail_frame;

const MAIL_SCHEME: &str = "mail";

type ProfileState<'a> = State<'a, Arc<Profile>>;
type CommandResult<T> = Result<T, CommandError>;

struct CommandError(Error);

impl From<Error> for CommandError {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    name: &'static str,
    version: &'static str,
    demo_mode: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageFrame {
    url: String,
    sandbox: &'static str,
    blocked_images: usize,
}

#[tauri::command(async)]
fn app_info(profile: ProfileState<'_>) -> CommandResult<AppInfo> {
    Ok(AppInfo {
        name: APP_NAME,
        version: env!("CARGO_PKG_VERSION"),
        demo_mode: profile.demo_mode()?,
    })
}

#[tauri::command(async)]
fn set_demo_mode(profile: ProfileState<'_>, enabled: bool) -> CommandResult<()> {
    Ok(profile.set_demo_mode(enabled)?)
}

/// Defines commands that pass their arguments to a method of the active database.
macro_rules! database_commands {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $output:ty = $call:expr;)*) => {
        $(#[tauri::command(async)]
        fn $name(profile: ProfileState<'_>, $($argument: $kind),*) -> CommandResult<$output> {
            let call: fn(&Database, $($kind),*) -> almanacc_core::Result<$output> = $call;
            Ok(call(profile.active()?, $($argument),*)?)
        })*
    };
}

database_commands! {
    accounts() -> Vec<Account> = |db| db.accounts();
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
    change_threads(threads: Vec<ThreadRef>, mailbox: String, change: MailChange)
        -> Vec<MessageState> = |db, threads, mailbox, change| {
            db.change_threads(&threads, &mailbox, &change)
        };
    restore_messages(states: Vec<MessageState>) -> () = |db, states| db.restore_messages(&states);
    draft(id: i64) -> Draft = |db, id| db.draft(id);
    save_draft(draft: Draft) -> i64 = |db, draft| db.save_draft(&draft, sync::now());
    delete_draft(id: i64) -> () = |db, id| db.delete_draft(id);
    contacts(text: String, limit: u32) -> Vec<Contact> = |db, text, limit| db.contacts(&text, limit);
    calendars() -> Vec<Calendar> = |db| db.calendars();
    set_calendar_visible(id: i64, visible: bool) -> () =
        |db, id, visible| db.set_calendar_visible(id, visible);
    events(from: i64, to: i64, from_date: String, to_date: String) -> Vec<Event> =
        |db, from, to, from_date, to_date| db.events((from, to), (&from_date, &to_date));
    save_event(event: Event) -> i64 = |db, event| db.save_event(&event);
    delete_event(id: i64) -> () = |db, id| db.delete_event(id);
    task_lists() -> Vec<TaskList> = |db| db.task_lists();
    tasks() -> Vec<Task> = |db| db.tasks();
    save_task(task: Task) -> i64 = |db, task| db.save_task(&task);
    delete_task(id: i64) -> () = |db, id| db.delete_task(id);
}

/// Sends a draft. Only demo accounts exist so far, and their mail goes nowhere.
#[tauri::command(async)]
fn send_draft(profile: ProfileState<'_>, id: i64) -> CommandResult<()> {
    if !profile.demo_mode()? {
        return Err(Error::Invalid("this version cannot send mail yet").into());
    }
    Ok(profile.active()?.mark_draft_sent(id, sync::now())?)
}

#[tauri::command(async)]
fn ui_state(profile: ProfileState<'_>) -> CommandResult<Option<String>> {
    Ok(profile.ui_state()?)
}

#[tauri::command(async)]
fn set_ui_state(profile: ProfileState<'_>, state: &str) -> CommandResult<()> {
    Ok(profile.set_ui_state(state)?)
}

#[tauri::command(async)]
fn message_frame(
    profile: ProfileState<'_>,
    id: i64,
    show_images: bool,
) -> CommandResult<MessageFrame> {
    let images = if show_images {
        RemoteImages::Allow
    } else {
        RemoteImages::Block
    };
    let blocked_images = sanitize(&profile.active()?.message_body(id)?, images).blocked_images;
    let query = if show_images { "?images" } else { "" };
    let url = format!("{}/{id}{query}", mail_frame::origin(MAIL_SCHEME));
    Ok(MessageFrame {
        url,
        sandbox: mail_frame::SANDBOX,
        blocked_images,
    })
}

#[tauri::command]
async fn sync_now(profile: ProfileState<'_>) -> CommandResult<i64> {
    Ok(profile.sync(SyncTrigger::App, true).await?)
}

#[tauri::command(async)]
fn sync_runs(profile: ProfileState<'_>, limit: u32) -> CommandResult<Vec<SyncRun>> {
    Ok(profile.active()?.sync_runs(limit)?)
}

fn serve_message(app: &AppHandle, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let images = match request.uri().query() {
        Some("images") => RemoteImages::Allow,
        _ => RemoteImages::Block,
    };
    let body = request
        .uri()
        .path()
        .trim_start_matches('/')
        .parse()
        .ok()
        .and_then(|id| {
            let profile = app.try_state::<Arc<Profile>>()?;
            profile.active().ok()?.message_body(id).ok()
        });
    match body {
        Some(body) => mail_frame::response(mail_frame::document(&body, images), images),
        None => mail_frame::not_found(),
    }
}

/// Opens an address from a message in the system browser or mail app.
fn open_externally(app: &AppHandle, url: &Url) {
    if is_openable(url.as_str()) {
        let app = app.clone();
        let url = url.to_string();
        // Android answers on the UI thread, which is the one that calls this function.
        tauri::async_runtime::spawn_blocking(move || {
            if app.opener().open_url(url, None::<&str>).is_err() {
                eprintln!("no app could open a link from a message");
            }
        });
    }
}

/// Whether the app's own window may load an address. Everything else stays outside.
fn is_internal(url: &Url) -> bool {
    let is = |scheme: &str| {
        url.as_str()
            .starts_with(&format!("{}/", mail_frame::origin(scheme)))
    };
    let is_dev =
        cfg!(debug_assertions) && url.host_str() == Some("localhost") && url.port() == Some(5173);
    is("tauri") || is(MAIL_SCHEME) || is_dev || url.as_str() == "about:blank"
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_almanacc_android::init())
        .register_uri_scheme_protocol(MAIL_SCHEME, |context, request| {
            serve_message(context.app_handle(), &request)
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            set_demo_mode,
            accounts,
            folders,
            unread_counts,
            conversations,
            search_messages,
            thread,
            change_threads,
            restore_messages,
            draft,
            save_draft,
            delete_draft,
            send_draft,
            contacts,
            calendars,
            set_calendar_visible,
            events,
            save_event,
            delete_event,
            task_lists,
            tasks,
            save_task,
            delete_task,
            ui_state,
            set_ui_state,
            message_frame,
            sync_now,
            sync_runs,
        ])
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            app.manage(Arc::new(Profile::open(&directory)?));

            let navigation_app = app.handle().clone();
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .on_navigation(move |url| {
                    let internal = is_internal(url);
                    // Android reports a clicked link here, other systems report it as a new window.
                    if !internal && cfg!(target_os = "android") {
                        open_externally(&navigation_app, url);
                    }
                    internal
                });
            #[cfg(desktop)]
            let window = {
                let link_app = app.handle().clone();
                window
                    .title(APP_NAME)
                    .inner_size(1320.0, 840.0)
                    .min_inner_size(420.0, 480.0)
                    // The page handles dropped files itself.
                    .disable_drag_drop_handler()
                    .on_new_window(move |url, _features| {
                        open_externally(&link_app, &url);
                        tauri::webview::NewWindowResponse::Deny
                    })
            };
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start the app");
}
