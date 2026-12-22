//! Generated data, so that the app can be developed and reviewed without accounts.

use almanacc_core::{
    Error, Result,
    model::NewMessage,
    provider::{MailCapabilities, MailChanges, MailProvider},
    storage::Database,
    sync,
};
use async_trait::async_trait;

pub const KIND: &str = "demo";

const INITIAL_MESSAGES: u64 = 120;
const HOUR: i64 = 3600;

const ACCOUNTS: &[(&str, &str, &str)] = &[
    ("Personal", "alex@example.com", "#0b57d0"),
    ("Work", "alex@work.example", "#1e8e3e"),
];

const PEOPLE: &[(&str, &str)] = &[
    ("Maya Lindqvist", "maya@example.com"),
    ("Tomas Berg", "tomas@example.net"),
    ("City Library", "notices@library.example"),
    ("Priya Nair", "priya@work.example"),
    ("Northwind Rail", "tickets@rail.example"),
    ("Jonas Weber", "jonas@example.org"),
    ("Home Server", "alerts@home.example"),
];

const TOPICS: &[(&str, &str)] = &[
    (
        "Dinner on Friday",
        "Does half past seven still work for you? I can book the table today.",
    ),
    (
        "Your books are due next week",
        "Two items are due on Tuesday. You can renew them online.",
    ),
    (
        "Notes from the planning call",
        "Here are the decisions and the open questions from today.",
    ),
    (
        "Your ticket to Gothenburg",
        "Coach 4, seat 32. The platform is announced 20 minutes before.",
    ),
    (
        "Photos from the weekend",
        "I finally sorted them. The ones from the lake turned out best.",
    ),
    (
        "Backup finished",
        "All volumes were copied. The next backup starts on Sunday at 03:00.",
    ),
    (
        "Draft for review",
        "Could you read section two before Thursday? The rest can wait.",
    ),
];

/// A message that tries what hostile mail tries. It is part of the demo so that anyone can see
/// how such mail is shown. `.invalid` addresses never resolve.
const HOSTILE_HTML: &str = r#"<h2>Your mailbox is almost full</h2>
<p style="position:fixed;inset:0;background:url(https://tracker.invalid/css)">
This demo message tries to run scripts, load trackers, submit a form and leave the page.
You should see only plain text and one link.</p>
<script>document.body.innerHTML = "<h1>SCRIPT RAN</h1>"</script>
<img src="x" onerror="document.body.innerHTML = '<h1>HANDLER RAN</h1>'">
<img src="https://tracker.invalid/pixel.png" width="1" height="1" alt="">
<form action="https://phish.invalid"><input name="password" placeholder="Password"><button>Sign in</button></form>
<iframe src="https://phish.invalid"></iframe>
<meta http-equiv="refresh" content="0;url=https://phish.invalid">
<p><a href="https://phish.invalid/login">https://bank.example</a></p>
<p><a href="javascript:alert(1)">Script link</a></p>"#;

pub struct DemoMail {
    address: String,
}

impl DemoMail {
    pub fn new(address: &str) -> Self {
        Self {
            address: address.to_owned(),
        }
    }

    fn message(&self, number: u64, received_at: i64) -> NewMessage {
        // Different accounts get different sequences.
        let seed = number
            .wrapping_mul(31)
            .wrapping_add(self.address.len() as u64) as usize;
        let (sender_name, sender_address) = PEOPLE[seed % PEOPLE.len()];
        let (subject, text) = TOPICS[(seed / 3) % TOPICS.len()];
        NewMessage {
            remote_id: number.to_string(),
            sender_name: sender_name.into(),
            sender_address: sender_address.into(),
            subject: subject.into(),
            snippet: text.into(),
            body_html: format!(
                "<p>Hi Alex,</p><p>{text}</p>\
                 <p>More at <a href=\"https://example.com/\">example.com</a>.</p>\
                 <p>{sender_name}</p>"
            ),
            received_at,
            unread: number.is_multiple_of(4),
        }
    }

    fn hostile(&self, received_at: i64) -> NewMessage {
        NewMessage {
            remote_id: "hostile".into(),
            sender_name: "Mailbox Support".into(),
            sender_address: "support@phish.invalid".into(),
            subject: "Hostile message (demo)".into(),
            snippet: "This demo message tries to run scripts and load trackers.".into(),
            body_html: HOSTILE_HTML.into(),
            received_at,
            unread: true,
        }
    }
}

#[async_trait]
impl MailProvider for DemoMail {
    fn capabilities(&self) -> MailCapabilities {
        MailCapabilities::default()
    }

    /// The first call returns a history. Every later call returns one new message.
    async fn changes(&self, cursor: Option<&str>) -> Result<MailChanges> {
        let now = sync::now();
        let Some(cursor) = cursor else {
            let mut messages: Vec<_> = (0..INITIAL_MESSAGES)
                .map(|number| {
                    self.message(number, now - (INITIAL_MESSAGES - number) as i64 * 5 * HOUR)
                })
                .collect();
            messages.push(self.hostile(now - HOUR));
            return Ok(MailChanges {
                messages,
                cursor: INITIAL_MESSAGES.to_string(),
            });
        };
        let number: u64 = cursor
            .parse()
            .map_err(|_| Error::Provider("invalid demo cursor".into()))?;
        let mut message = self.message(number, now);
        message.unread = true;
        Ok(MailChanges {
            messages: vec![message],
            cursor: (number + 1).to_string(),
        })
    }
}

/// Adds the demo accounts. Calling it again changes nothing.
pub fn add_accounts(database: &Database) -> Result<()> {
    for (name, address, color) in ACCOUNTS {
        database.ensure_account(KIND, name, address, color)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use almanacc_core::model::SyncTrigger;

    use super::*;

    #[tokio::test]
    async fn first_sync_fills_the_inbox_and_later_ones_add_new_mail() {
        let database = Database::open_in_memory().unwrap();
        add_accounts(&database).unwrap();
        add_accounts(&database).unwrap();
        assert_eq!(database.accounts().unwrap().len(), ACCOUNTS.len());

        let accounts = ACCOUNTS.len() as i64;
        let first = crate::sync_all(&database, SyncTrigger::App, true)
            .await
            .unwrap();
        assert_eq!(first, accounts * (INITIAL_MESSAGES as i64 + 1));
        let second = crate::sync_all(&database, SyncTrigger::App, true)
            .await
            .unwrap();
        assert_eq!(second, accounts);
    }
}
