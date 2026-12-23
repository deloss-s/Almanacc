//! Native side of the Kotlin plugin: background checks, which WorkManager starts with or without a
//! running UI, notifications and passwords.

use std::{
    path::Path,
    sync::{Arc, OnceLock, atomic::Ordering},
};

use almanacc_core::{
    Error, Result,
    model::{MailChange, SyncTrigger, ThreadRef, mailbox},
    storage::Database,
};
use almanacc_providers::{
    hub::{Event, Hub},
    news,
    profile::Profile,
    reminders,
    secrets::Secrets,
    widgets,
};
use chrono::Local;
use jni::{
    Env, EnvUnowned, JavaVM,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JObject, JString, JValue},
    refs::Global,
    strings::JNIStr,
    sys::{jboolean, jlong},
};
use tokio::sync::{Mutex, MutexGuard};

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

/// An object of Kotlin, and the machine that runs it.
type Service = OnceLock<(JavaVM, Global<JObject<'static>>)>;

/// `SecretStore.kt`.
static STORE: Service = OnceLock::new();

/// `MailNotifier.kt`.
static NOTIFIER: Service = OnceLock::new();

/// Held while a background check runs, and while the window starts its own work.
static TURN: Mutex<()> = Mutex::const_new(());

/// What the window works with. It keeps on running after the window has gone to the back.
static WINDOW: OnceLock<Arc<Hub>> = OnceLock::new();

/// Waits for a background check. Later ones leave the work to `hub`: two at a time could send the
/// same message twice.
pub async fn take_over(hub: &Arc<Hub>) -> MutexGuard<'static, ()> {
    let turn = TURN.lock().await;
    let _ = WINDOW.set(Arc::clone(hub));
    turn
}

/// Calls a method that takes one or two texts and returns a text or null.
fn call(
    service: &Service,
    method: &'static JNIStr,
    arguments: &[&str],
) -> std::result::Result<Option<String>, String> {
    let (machine, object) = service.get().ok_or("it is not ready")?;
    machine
        .attach_current_thread(|env: &mut Env| -> jni::errors::Result<Option<String>> {
            let texts = arguments
                .iter()
                .map(|text| JString::new(env, text))
                .collect::<jni::errors::Result<Vec<_>>>()?;
            let values: Vec<_> = texts.iter().map(|text| JValue::Object(text)).collect();
            let signature = if values.len() == 2 {
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;")
            } else {
                jni_sig!("(Ljava/lang/String;)Ljava/lang/String;")
            };
            let answer = env.call_method(object, method, signature, &values)?.l()?;
            if answer.is_null() {
                return Ok(None);
            }
            let answer = env.cast_local::<JString>(answer)?;
            Ok(Some(answer.try_to_string(env)?))
        })
        .map_err(|error| error.to_string())
}

/// Shows new mail in the notifications of the phone, whether there is a window or not.
pub fn notify(profile: &Profile, event: &Event) {
    if matches!(event, Event::CalendarChanged | Event::TasksChanged) {
        plans_changed();
    }
    let Event::NewMail { messages } = event else {
        return;
    };
    let news = news::of(profile, messages).unwrap_or_default();
    if news.is_empty() {
        return;
    }
    let json = serde_json::to_string(&news).expect("news are plain values");
    if let Err(error) = call(&NOTIFIER, jni_str!("announce"), &[&json]) {
        eprintln!("a notification could not be shown: {error}");
    }
}

/// Lets `Reminders.kt` look again at what is due.
pub fn plans_changed() {
    if let Err(error) = call(&NOTIFIER, jni_str!("plansChanged"), &[""]) {
        eprintln!("reminders could not be set: {error}");
    }
}

/// Passwords, encrypted with a key in the Android Keystore.
pub struct KeystoreSecrets;

impl KeystoreSecrets {
    /// Calls a method of `SecretStore`.
    fn call(method: &'static JNIStr, arguments: &[&str]) -> Result<Option<String>> {
        call(&STORE, method, arguments)
            .map_err(|reason| Error::Provider(format!("the system's password storage: {reason}")))
    }

    fn change(method: &'static JNIStr, arguments: &[&str]) -> Result<()> {
        match Self::call(method, arguments)? {
            None => Ok(()),
            Some(reason) => Err(Error::Provider(format!(
                "the system's password storage: {reason}"
            ))),
        }
    }
}

impl Secrets for KeystoreSecrets {
    fn available(&self) -> bool {
        STORE.get().is_some()
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        let Some(answer) = Self::call(jni_str!("get"), &[name])? else {
            return Ok(None);
        };
        match answer.strip_prefix('=') {
            Some(secret) => Ok(Some(secret.to_owned())),
            None => Err(Error::Provider(format!(
                "the system's password storage: {}",
                answer.trim_start_matches('!')
            ))),
        }
    }

    fn set(&self, name: &str, secret: &str) -> Result<()> {
        Self::change(jni_str!("set"), &[name, secret])
    }

    fn delete(&self, name: &str) -> Result<()> {
        Self::change(jni_str!("delete"), &[name])
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_provide<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    store: JObject<'local>,
    notifier: JObject<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        if STORE.get().is_none() {
            let _ = STORE.set((env.get_java_vm()?, env.new_global_ref(&store)?));
        }
        if NOTIFIER.get().is_none() {
            let _ = NOTIFIER.set((env.get_java_vm()?, env.new_global_ref(&notifier)?));
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

// JNI writes the underscore of `deloss_s` as `_1`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_run<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data_directory: JString<'local>,
) -> jlong {
    env.with_env(|env| -> std::result::Result<jlong, SyncError> {
        let directory = data_directory.try_to_string(env)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let _turn = TURN.lock().await;
            if let Some(hub) = WINDOW.get() {
                hub.sync_now(false).await;
                return Ok(0);
            }
            let profile = Arc::new(Profile::open(Path::new(&directory))?);
            let listener = {
                let profile = Arc::clone(&profile);
                Arc::new(move |event| notify(&profile, &event))
            };
            let hub = Hub::new(profile, Arc::new(KeystoreSecrets), listener);
            let ui_started = UI_STARTED.load(Ordering::Relaxed);
            Ok(hub.sync_once(SyncTrigger::Background, ui_started).await?)
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// What to remind of now, and when the next one comes, as JSON.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_readReminders<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data_directory: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> std::result::Result<JString<'local>, SyncError> {
        let directory = data_directory.try_to_string(env)?;
        let now = Local::now();
        let found = match WINDOW.get() {
            Some(hub) => reminders::at(hub.profile(), &now)?,
            None => reminders::at(&Profile::open(Path::new(&directory))?, &now)?,
        };
        let json = serde_json::to_string(&found).expect("plain values");
        Ok(JString::new(env, json)?)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Works with the data that the window has open, or opens it.
fn with_data<T>(directory: &str, work: impl FnOnce(&Database) -> Result<T>) -> Result<T> {
    if let Some(hub) = WINDOW.get() {
        return work(&hub.store()?.database);
    }
    let profile = Profile::open(Path::new(directory))?;
    work(&profile.active()?.database)
}

/// What the widgets can show in a period, as JSON.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_readForWidgets<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data_directory: JString<'local>,
    from: jlong,
    to: jlong,
    from_date: JString<'local>,
    to_date: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> std::result::Result<JString<'local>, SyncError> {
        let directory = data_directory.try_to_string(env)?;
        let (first, last) = (from_date.try_to_string(env)?, to_date.try_to_string(env)?);
        let json = with_data(&directory, |database| {
            widgets::snapshot(database, (from, to), (&first, &last))
        })?;
        Ok(JString::new(env, json)?)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_completeTask<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data_directory: JString<'local>,
    id: jlong,
    completed: jboolean,
) {
    env.with_env(|env| -> std::result::Result<(), SyncError> {
        let directory = data_directory.try_to_string(env)?;
        with_data(&directory, |database| {
            widgets::complete_task(database, id, completed)
        })?;
        if let Some(hub) = WINDOW.get() {
            hub.task_changed();
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

/// Moves a message to the trash, or marks it as read.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_deloss_1s_almanacc_background_NativeSync_changeMail<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    data_directory: JString<'local>,
    id: jlong,
    account_id: jlong,
    thread_id: JString<'local>,
    delete: jboolean,
) {
    env.with_env(|env| -> std::result::Result<(), SyncError> {
        let directory = data_directory.try_to_string(env)?;
        let thread = ThreadRef {
            account_id,
            thread_id: thread_id.try_to_string(env)?,
        };
        let change = MailChange {
            mailbox: delete.then(|| mailbox::TRASH.to_owned()),
            unread: (!delete).then_some(false),
            starred: None,
        };
        with_data(&directory, |database| {
            database.change_message(id, &thread, &change)
        })?;
        if let Some(hub) = WINDOW.get() {
            hub.mail_changed();
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}
