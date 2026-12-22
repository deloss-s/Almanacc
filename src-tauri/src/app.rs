use std::sync::Arc;

use almanacc_core::{
    APP_NAME, Error,
    model::{Account, MessageSummary, SyncRun, SyncTrigger},
    sanitize::{RemoteImages, is_openable, sanitize},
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

#[tauri::command]
async fn set_demo_mode(profile: ProfileState<'_>, enabled: bool) -> CommandResult<()> {
    profile.set_demo_mode(enabled)?;
    if enabled && profile.active()?.messages(1, 0)?.is_empty() {
        profile.sync(SyncTrigger::App, true).await?;
    }
    Ok(())
}

#[tauri::command(async)]
fn accounts(profile: ProfileState<'_>) -> CommandResult<Vec<Account>> {
    Ok(profile.active()?.accounts()?)
}

#[tauri::command(async)]
fn messages(
    profile: ProfileState<'_>,
    limit: u32,
    offset: u32,
) -> CommandResult<Vec<MessageSummary>> {
    Ok(profile.active()?.messages(limit, offset)?)
}

#[tauri::command(async)]
fn search_messages(
    profile: ProfileState<'_>,
    query: &str,
    limit: u32,
) -> CommandResult<Vec<MessageSummary>> {
    Ok(profile.active()?.search(query, limit)?)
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
            messages,
            search_messages,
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
                    .inner_size(1200.0, 780.0)
                    .min_inner_size(420.0, 480.0)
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
