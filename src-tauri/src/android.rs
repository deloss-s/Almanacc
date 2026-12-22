//! Native side of `NativeSync.kt`. WorkManager calls it, with or without a running UI.

use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};

use almanacc_core::{Error, model::SyncTrigger};
use almanacc_providers::{hub::Hub, profile::Profile, secrets::NoSecrets};
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    objects::{JClass, JString},
    sys::jlong,
};

use crate::UI_STARTED;

#[derive(Debug, thiserror::Error)]
enum SyncError {
    #[error(transparent)]
    Jni(#[from] jni::errors::Error),
    #[error(transparent)]
    Core(#[from] Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

// JNI writes the underscore of `deloss_s` as `_1`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_run<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data_directory: JString<'local>,
) -> jlong {
    env.with_env(|env| -> Result<jlong, SyncError> {
        let directory = data_directory.try_to_string(env)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let profile = Arc::new(Profile::open(Path::new(&directory))?);
        let hub = Hub::new(profile, Arc::new(NoSecrets), Arc::new(|_| {}));
        let ui_started = UI_STARTED.load(Ordering::Relaxed);
        Ok(runtime.block_on(hub.sync_once(SyncTrigger::Background, ui_started))?)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
