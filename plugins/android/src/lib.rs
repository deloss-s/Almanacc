//! Android platform services. On other systems the plugin does nothing.

use tauri::{
    Runtime,
    plugin::{Builder, TauriPlugin},
};

#[cfg(target_os = "android")]
const PACKAGE: &str = "io.github.deloss_s.almanacc.background";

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
            }
            Ok(())
        })
        .build()
}
