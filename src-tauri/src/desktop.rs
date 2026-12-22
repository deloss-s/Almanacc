//! What only desktop systems have: the icon in the menu bar or tray, a window that can be closed
//! while the app keeps running, notifications and the start at login.

use std::sync::Arc;

use almanacc_core::{APP_NAME, model::Message};
use almanacc_providers::{hub::Event, profile::Profile};
use tauri::{
    AppHandle, Manager, WindowEvent,
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

/// More new messages than this are announced together.
const SINGLE_NOTIFICATIONS: usize = 3;

pub fn plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
        // First, so that a second start ends before it opens the database.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args(["--hidden"])
                .build(),
        )
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        #[cfg(target_os = "macos")]
        let _ = app.show();
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Whether the system started the app at login, where a window would be in the way.
pub fn starts_hidden() -> bool {
    std::env::args().any(|argument| argument == "--hidden")
}

pub fn add_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", format!("Open {APP_NAME}"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", format!("Quit {APP_NAME}"), true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let tray = TrayIconBuilder::with_id("main");
    // The menu bar draws the shape in its own color.
    #[cfg(target_os = "macos")]
    let tray = tray.icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.icon(Image::from_bytes(include_bytes!("../icons/32x32.png"))?);
    tray.tooltip(APP_NAME)
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let is_click = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            );
            if is_click && !cfg!(target_os = "macos") {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Hides the window instead of ending the app, if the user wants that.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        let profile = window.state::<Arc<Profile>>();
        if profile
            .app_settings()
            .is_ok_and(|settings| settings.keep_running)
        {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

pub fn notify(app: &AppHandle, event: &Event) {
    let Event::NewMail { messages } = event else {
        return;
    };
    let profile = app.state::<Arc<Profile>>();
    let allowed = profile
        .app_settings()
        .is_ok_and(|settings| settings.may_notify(chrono::Local::now().time()));
    // While the user looks at the list, a notification would only repeat it.
    let is_watched = app
        .get_webview_window("main")
        .is_some_and(|window| window.is_focused().unwrap_or(false));
    if !allowed || is_watched {
        return;
    }
    let Ok(store) = profile.active() else { return };
    let show = |title: &str, body: &str| {
        let _ = app.notification().builder().title(title).body(body).show();
    };
    if messages.len() > SINGLE_NOTIFICATIONS {
        show(&format!("{} new messages", messages.len()), "");
        return;
    }
    for id in messages {
        if let Ok(Message {
            sender_name,
            subject,
            ..
        }) = store.database.message(*id)
        {
            show(&sender_name, &subject);
        }
    }
}

#[tauri::command(async)]
pub fn launch_at_login(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command(async)]
pub fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|error| error.to_string())
}
