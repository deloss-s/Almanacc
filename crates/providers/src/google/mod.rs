//! Google accounts: one sign-in for mail, calendar, tasks and contacts.
//!
//! The app has no credentials of its own. The user imports the file of a "Desktop app" client from
//! Google Cloud, and only its id and secret are kept, in the secret storage of the system.

mod api;
pub mod calendar;
pub mod contacts;
pub mod gmail;
mod oauth;
mod series;
pub mod tasks;

use almanacc_core::{Error, Result};
use serde::{Deserialize, Serialize};

pub use api::Api;
pub use oauth::{Grant, sign_in};

pub const KIND: &str = "google";

/// Where Google answers. Tests put a small server of their own here.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub gmail: String,
    pub gmail_upload: String,
    pub calendar: String,
    pub tasks: String,
    pub people: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            gmail: "https://gmail.googleapis.com/gmail/v1/users/me".into(),
            gmail_upload: "https://gmail.googleapis.com/upload/gmail/v1/users/me".into(),
            calendar: "https://www.googleapis.com/calendar/v3".into(),
            tasks: "https://tasks.googleapis.com/tasks/v1".into(),
            people: "https://people.googleapis.com/v1".into(),
        }
    }
}

impl Endpoints {
    /// Everything on one server, for tests.
    pub fn on(base: &str) -> Self {
        Self {
            authorize: format!("{base}/auth"),
            token: format!("{base}/token"),
            gmail: format!("{base}/gmail"),
            gmail_upload: format!("{base}/upload"),
            calendar: format!("{base}/calendar"),
            tasks: format!("{base}/tasks"),
            people: format!("{base}/people"),
        }
    }
}

/// Tells Google which app is asking. It gives no access without a sign-in.
#[derive(Clone, Serialize, Deserialize)]
pub struct Client {
    id: String,
    secret: String,
}

impl Client {
    /// Reads the file that Google Cloud offers for download. The addresses in it are ignored, so
    /// that a wrong file cannot send the sign-in somewhere else.
    pub fn from_file(json: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct File {
            installed: Option<Entry>,
            web: Option<serde::de::IgnoredAny>,
        }
        #[derive(Deserialize)]
        struct Entry {
            client_id: String,
            client_secret: String,
        }
        let file: File = serde_json::from_str(json)
            .map_err(|_| Error::Invalid("this is not a client file from Google Cloud"))?;
        match file {
            File {
                installed: Some(entry),
                ..
            } if entry.client_id.ends_with(".apps.googleusercontent.com")
                && !entry.client_secret.is_empty() =>
            {
                Ok(Self {
                    id: entry.client_id,
                    secret: entry.client_secret,
                })
            }
            File { web: Some(_), .. } => Err(Error::Invalid(
                "this file belongs to a web client. Create a client of the type “Desktop app”",
            )),
            _ => Err(Error::Invalid(
                "this is not the file of a client of the type “Desktop app”",
            )),
        }
    }

    pub fn to_secret(&self) -> String {
        serde_json::to_string(self).expect("two texts")
    }

    pub fn from_secret(secret: &str) -> Option<Self> {
        serde_json::from_str(secret).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktop_clients_are_accepted() {
        let file = |kind: &str, id: &str| {
            format!(r#"{{"{kind}":{{"client_id":"{id}","client_secret":"made-up"}}}}"#)
        };
        let id = "1.apps.googleusercontent.com";
        let client = Client::from_file(&file("installed", id)).unwrap();
        let again = Client::from_secret(&client.to_secret()).unwrap();
        assert_eq!((again.id.as_str(), again.secret.as_str()), (id, "made-up"));
        for wrong in [
            file("web", id),
            file("installed", "x"),
            "{}".into(),
            "x".into(),
        ] {
            assert!(matches!(Client::from_file(&wrong), Err(Error::Invalid(_))));
        }
    }
}
