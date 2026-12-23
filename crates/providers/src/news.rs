//! What a notification says about new mail.

use almanacc_core::Result;
use chrono::Local;
use serde::Serialize;

use crate::profile::Profile;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct News {
    pub id: i64,
    pub account_id: i64,
    /// The address that received it.
    pub address: String,
    pub thread_id: String,
    pub sender: String,
    pub subject: String,
    pub snippet: String,
    pub received_at: i64,
}

/// The new messages, unless the user does not want to be told now.
pub fn of(profile: &Profile, messages: &[i64]) -> Result<Vec<News>> {
    if !profile.app_settings()?.may_notify(Local::now().time()) {
        return Ok(Vec::new());
    }
    let database = &profile.active()?.database;
    let accounts = database.accounts()?;
    let mut news = Vec::new();
    for id in messages {
        // It may have been moved or deleted meanwhile.
        let Ok(message) = database.message(*id) else {
            continue;
        };
        let account = accounts.iter().find(|one| one.id == message.account_id);
        let sender = if message.sender_name.is_empty() {
            message.sender_address
        } else {
            message.sender_name
        };
        news.push(News {
            id: message.id,
            account_id: message.account_id,
            address: account.map_or_else(String::new, |account| account.address.clone()),
            thread_id: message.thread_id,
            sender,
            subject: message.subject,
            snippet: message.snippet,
            received_at: message.received_at,
        });
    }
    Ok(news)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use almanacc_core::model::SyncTrigger;

    use super::*;
    use crate::{
        hub::{Event, Hub},
        secrets::MemorySecrets,
    };

    #[tokio::test]
    async fn a_background_check_tells_about_new_mail() {
        let directory = tempfile::tempdir().unwrap();
        let profile = Arc::new(Profile::open(directory.path()).unwrap());
        profile.set_demo_mode(true).unwrap();
        let told = Arc::new(Mutex::new(Vec::new()));
        let listener = {
            let told = Arc::clone(&told);
            Arc::new(move |event| {
                if let Event::NewMail { messages } = event {
                    told.lock().unwrap().extend(messages);
                }
            })
        };
        let hub = Hub::new(
            Arc::clone(&profile),
            Arc::new(MemorySecrets::default()),
            listener,
        );
        let added = hub.sync_once(SyncTrigger::Background, false).await.unwrap();
        let ids = told.lock().unwrap().clone();
        assert!(added > 0 && ids.len() == usize::try_from(added).unwrap());
        let news = of(&profile, &ids).unwrap();
        assert_eq!(news.len(), ids.len());
        assert!(
            news.iter()
                .all(|one| !one.sender.is_empty() && !one.address.is_empty())
        );

        let mut settings = profile.app_settings().unwrap();
        settings.notifications = false;
        profile.set_app_settings(&settings).unwrap();
        assert!(of(&profile, &ids).unwrap().is_empty());
    }
}
