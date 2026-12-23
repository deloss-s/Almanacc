//! Android platform services. On other systems the plugin does nothing.

use tauri::{
    AppHandle, Runtime,
    plugin::{Builder, TauriPlugin},
};

#[cfg(target_os = "android")]
const PACKAGE: &str = "io.github.deloss_s.almanacc.background";

#[cfg(target_os = "android")]
struct Android<R: Runtime>(tauri::plugin::PluginHandle<R>);

#[cfg(target_os = "android")]
static ASKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether the app may connect to servers in the user's own network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub struct LocalNetwork {
    pub allowed: bool,
    /// The user has just been asked.
    pub asked: bool,
}

/// Asks the user if the system wants that and it has not been done yet.
pub async fn allow_local_network<R: Runtime>(_app: &AppHandle<R>) -> LocalNetwork {
    let usual = LocalNetwork {
        allowed: true,
        asked: false,
    };
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;

        let _turn = ASKING.lock().await;
        let handle = &_app.state::<Android<R>>().inner().0;
        // Without an answer the connection itself will show what is wrong.
        handle
            .run_mobile_plugin_async("allowLocalNetwork", ())
            .await
            .unwrap_or(usual)
    }
    #[cfg(not(target_os = "android"))]
    usual
}

/// What Android allows for new mail. Other systems have no such limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Access {
    pub notifications: bool,
    /// Saving battery does not delay the background checks.
    pub battery: bool,
}

/// Tells what is allowed. `ask` first asks the user: `once` for notifications, if that has never
/// been done, `notifications` or `battery` in any case.
pub async fn access<R: Runtime>(_app: &AppHandle<R>, _ask: Option<&str>) -> Access {
    let usual = Access {
        notifications: true,
        battery: true,
    };
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;

        #[derive(serde::Serialize)]
        struct Ask<'a> {
            ask: Option<&'a str>,
        }

        // Android drops a question that comes while another one is open.
        let _turn = ASKING.lock().await;
        let handle = &_app.state::<Android<R>>().inner().0;
        handle
            .run_mobile_plugin_async("access", Ask { ask: _ask })
            .await
            .unwrap_or(usual)
    }
    #[cfg(not(target_os = "android"))]
    usual
}

/// Lets the user choose a place for a text file and returns its name there. Without a choice it
/// returns nothing.
#[cfg(target_os = "android")]
pub async fn save_file<R: Runtime>(
    app: &AppHandle<R>,
    name: &str,
    content: &str,
) -> Result<Option<String>, String> {
    use tauri::Manager;

    #[derive(serde::Serialize)]
    struct SaveFile<'a> {
        name: &'a str,
        content: &'a str,
    }

    #[derive(serde::Deserialize)]
    struct Saved {
        name: Option<String>,
    }

    let handle = &app.state::<Android<R>>().inner().0;
    handle
        .run_mobile_plugin_async::<Saved>("saveFile", SaveFile { name, content })
        .await
        .map(|saved| saved.name)
        .map_err(|error| error.to_string())
}

/// Registers the plugin and schedules periodic background sync.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("almanacc-android")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;

                #[derive(serde::Serialize)]
                #[serde(rename_all = "camelCase")]
                struct ScheduleSync {
                    data_directory: std::path::PathBuf,
                }

                let handle = _api.register_android_plugin(PACKAGE, "BackgroundPlugin")?;
                let data_directory = _app.path().app_data_dir()?;
                handle.run_mobile_plugin::<()>("scheduleSync", ScheduleSync { data_directory })?;
                _app.manage(Android(handle));
            }
            Ok(())
        })
        .build()
}
