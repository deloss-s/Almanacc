use std::sync::Arc;

use almanacc_core::{
    mime,
    sanitize::{RemoteImages, is_openable},
};
#[cfg(debug_assertions)]
use almanacc_providers::google::Endpoints;
use almanacc_providers::{
    hub::{Event, Hub},
    profile::Profile,
    secrets::Secrets,
};
use percent_encoding::percent_decode_str;
use tauri::{
    AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder,
    http::{Request, Response},
};
use tauri_plugin_opener::OpenerExt;

#[cfg(desktop)]
use crate::desktop;
use crate::{
    attachments,
    commands::{self, Watcher},
    mail_frame,
};

pub const MAIL_SCHEME: &str = "mail";

/// Serves `/{message}` as a page and `/{message}/{content id}` as an image in it.
async fn serve_mail(app: AppHandle, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = request.uri().path().trim_start_matches('/');
    let (id, content_id) = match path.split_once('/') {
        Some((id, content_id)) => (id, Some(content_id)),
        None => (path, None),
    };
    let (Ok(id), Some(hub), Some(profile)) = (
        id.parse(),
        app.try_state::<Arc<Hub>>(),
        app.try_state::<Arc<Profile>>(),
    ) else {
        return mail_frame::not_found();
    };
    if let Some(content_id) = content_id {
        let content_id = percent_decode_str(content_id).decode_utf8_lossy();
        let image = hub.raw(id).await.ok();
        return match image.and_then(|raw| mime::inline_image(&raw, &content_id)) {
            Some(image) => mail_frame::image(&image.kind, image.content),
            None => mail_frame::not_found(),
        };
    }
    let mut images = RemoteImages::Block;
    let mut width = None;
    for option in request.uri().query().unwrap_or_default().split('&') {
        match option.split_once('=') {
            None if option == "images" => images = RemoteImages::Allow,
            Some(("width", value)) => width = value.parse().ok(),
            _ => {}
        }
    }
    let body = profile
        .active()
        .and_then(|store| store.database.message_body(id));
    match body {
        Ok(body) => {
            let base = format!("{}/{id}/", mail_frame::origin(MAIL_SCHEME));
            let document = mail_frame::document(&body, images, Some(&base), width);
            mail_frame::response(document, images, MAIL_SCHEME)
        }
        Err(_) => mail_frame::not_found(),
    }
}

/// Apps that a link in an event may open directly. ui/src/lib/links.ts has the same list. An
/// invitation can come from anybody, so no other scheme gets through.
const APP_SCHEMES: [&str; 8] = [
    "tel",
    "sms",
    "zoommtg",
    "zoomus",
    "msteams",
    "tg",
    "facetime",
    "facetime-audio",
];

/// Opens an address in the app that the system has for it, which is mostly the browser.
fn open_externally(app: &AppHandle, url: &Url) {
    // Links of messages never have such a scheme, see `sanitize`. Nothing is dialed without the user.
    if APP_SCHEMES.contains(&url.scheme()) || is_openable(url.as_str()) {
        let app = app.clone();
        let url = url.to_string();
        // Android answers on the UI thread, which is the one that calls this function.
        tauri::async_runtime::spawn_blocking(move || {
            if app.opener().open_url(url, None::<&str>).is_err() {
                eprintln!("no app could open a link");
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

/// `name` separates the passwords of this app from those of a test build with another identifier.
fn secrets(_name: &str) -> Arc<dyn Secrets> {
    #[cfg(desktop)]
    return Arc::new(almanacc_providers::secrets::SystemSecrets::new(_name));
    #[cfg(mobile)]
    return Arc::new(crate::android::KeystoreSecrets);
}

fn on_mail_event(app: &AppHandle, event: Event) {
    #[cfg(desktop)]
    desktop::notify(app, &event);
    #[cfg(target_os = "android")]
    crate::android::notify(&app.state::<Arc<Profile>>(), &event);
    app.state::<Watcher>().tell(event);
}

pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = desktop::plugins(builder).on_window_event(desktop::on_window_event);
    let app = builder
        // Its script would stop clicks on links and ask for a right that the page does not have.
        // `open_externally` opens them instead.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_almanacc_android::init())
        .register_asynchronous_uri_scheme_protocol(MAIL_SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(serve_mail(app, request).await);
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_demo_mode,
            commands::watch,
            commands::accounts,
            commands::account_settings,
            commands::discover_mail,
            commands::save_account,
            commands::remove_account,
            commands::switch_services,
            commands::has_google_client,
            commands::import_google_client,
            commands::sign_in_google,
            commands::cancel_sign_in,
            commands::folders,
            commands::unread_counts,
            commands::conversations,
            commands::load_older,
            commands::search_messages,
            commands::search_servers,
            commands::change_folder,
            commands::empty_trash,
            commands::change_calendar,
            commands::export_calendar,
            commands::export_settings,
            commands::import_settings,
            commands::import_calendar,
            commands::set_task_list_visible,
            commands::change_task_list,
            commands::thread,
            commands::change_threads,
            commands::restore_messages,
            commands::draft,
            commands::save_draft,
            commands::delete_draft,
            commands::send_draft,
            commands::cancel_send,
            commands::attach_file,
            commands::fetch_message,
            commands::save_attachment,
            commands::open_attachment,
            commands::contacts,
            commands::recipients,
            commands::contact_lists,
            commands::set_contact_list_visible,
            commands::save_contact,
            commands::delete_contact,
            commands::change_contact_list,
            commands::export_contacts,
            commands::import_contacts,
            commands::notices,
            commands::trust_images,
            commands::calendars,
            commands::set_calendar_visible,
            commands::set_calendar_color,
            commands::set_task_list_color,
            commands::set_calendars_visible,
            commands::events,
            commands::save_event,
            commands::delete_event,
            commands::save_series,
            commands::delete_series,
            commands::undo_series,
            commands::task_lists,
            commands::tasks,
            commands::save_task,
            commands::delete_task,
            commands::ui_state,
            commands::set_ui_state,
            commands::app_settings,
            commands::set_app_settings,
            commands::background_access,
            commands::message_frame,
            commands::sync_now,
            commands::sync_runs,
            #[cfg(desktop)]
            desktop::launch_at_login,
            #[cfg(desktop)]
            desktop::set_launch_at_login,
        ])
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            attachments::clean(app.handle());
            let profile = Arc::new(Profile::open(&directory)?);
            let handle = app.handle().clone();
            let hub = Hub::new(
                Arc::clone(&profile),
                secrets(&app.config().identifier),
                Arc::new(move |event| on_mail_event(&handle, event)),
            );
            // A test build can use the stand-in for Google. See the README.
            #[cfg(debug_assertions)]
            let hub = match std::env::var("ALMANACC_GOOGLE") {
                Ok(base) => hub.with_google(Endpoints::on(&base)),
                Err(_) => hub,
            };
            let hub = Arc::new(hub);
            app.manage(profile);
            app.manage(Watcher::default());
            app.manage(Arc::clone(&hub));
            #[cfg(desktop)]
            desktop::add_tray(app)?;

            let navigation_app = app.handle().clone();
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .on_navigation(move |url| {
                    let internal = is_internal(url);
                    // Android and macOS report a clicked link here, Windows reports it as a new window.
                    if !internal && cfg!(any(target_os = "android", target_os = "macos")) {
                        open_externally(&navigation_app, url);
                    }
                    internal
                });
            #[cfg(desktop)]
            let window = {
                let link_app = app.handle().clone();
                window
                    .title(almanacc_core::APP_NAME)
                    .inner_size(1320.0, 840.0)
                    .min_inner_size(420.0, 480.0)
                    .visible(!desktop::starts_hidden())
                    // The page handles dropped files itself.
                    .disable_drag_drop_handler()
                    .on_new_window(move |url, _features| {
                        open_externally(&link_app, &url);
                        tauri::webview::NewWindowResponse::Deny
                    })
            };
            window.build()?;
            let network_app = app.handle().clone();
            // Reading passwords can wait for the user, so the window must not wait for it.
            tauri::async_runtime::spawn(async move {
                let started = {
                    #[cfg(target_os = "android")]
                    let _turn = crate::android::take_over(&hub).await;
                    hub.restart()
                };
                let ready = match started {
                    Ok(()) => commands::open_local_network(&network_app, &hub).await,
                    error => error,
                };
                if let Err(error) = ready {
                    eprintln!("accounts could not be started: {error}");
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start the app");
    app.run(|_app, _event| {
        // A click on the Dock icon or a notification.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _event {
            desktop::show_window(_app);
        }
    });
}
