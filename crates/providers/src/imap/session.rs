//! One signed-in connection to an IMAP server.

use std::{collections::BTreeSet, time::Instant};

use almanacc_core::{
    Error, Result,
    model::{MailSettings, Security},
};
use async_imap::{
    Client, Session,
    error::Error as ImapError,
    types::{Fetch, Mailbox},
};
use futures_util::TryStreamExt;

use crate::tls::{Stream, connect, encrypt, with_timeout};

pub struct Connection {
    pub session: Session<Stream>,
    pub features: Features,
    pub used: Instant,
    host: String,
    selected: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Features {
    pub condstore: bool,
    pub idle: bool,
    pub move_messages: bool,
    pub uidplus: bool,
}

impl Connection {
    pub async fn open(settings: &MailSettings, password: &str) -> Result<Self> {
        let server = &settings.incoming;
        let host = server.host.clone();
        let tcp = connect(server).await?;
        let mut client;
        match server.security {
            Security::Tls => {
                client = Client::new(with_timeout(encrypt(server, tcp).await?));
                greeting(&mut client, &host).await?;
            }
            Security::None => {
                client = Client::new(with_timeout(Box::new(tcp)));
                greeting(&mut client, &host).await?;
            }
            Security::StartTls => {
                let mut plain = Client::new(with_timeout(Box::new(tcp)));
                greeting(&mut plain, &host).await?;
                plain
                    .run_command_and_check_ok("STARTTLS", None)
                    .await
                    .map_err(|error| match failure(&host, error) {
                        Error::Offline(host) => Error::Offline(host),
                        _ => Error::Refused("the server does not offer STARTTLS".into()),
                    })?;
                // Anything that was read ahead is dropped here, so nobody can slip in answers.
                let encrypted = encrypt(server, plain.into_inner()).await?;
                client = Client::new(with_timeout(encrypted));
            }
        }
        let mut session = match client.login(&settings.login, password).await {
            Ok(session) => session,
            Err((ImapError::No(text), _)) if !text.contains("UNAVAILABLE") => {
                return Err(Error::SignIn(readable(&text)));
            }
            Err((ImapError::Bad(text), _)) => return Err(Error::SignIn(readable(&text))),
            Err((ImapError::Validate(_), _)) => {
                return Err(Error::SignIn("unsupported characters".into()));
            }
            Err((error, _)) => return Err(failure(&host, error)),
        };
        let found = session.capabilities().await;
        let found = found.map_err(|error| failure(&host, error))?;
        let features = Features {
            condstore: found.has_str("CONDSTORE") || found.has_str("QRESYNC"),
            idle: found.has_str("IDLE"),
            move_messages: found.has_str("MOVE"),
            uidplus: found.has_str("UIDPLUS"),
        };
        Ok(Self {
            session,
            features,
            used: Instant::now(),
            host,
            selected: None,
        })
    }

    pub fn from_session(session: Session<Stream>, features: Features, host: String) -> Self {
        Self {
            session,
            features,
            used: Instant::now(),
            host,
            selected: None,
        }
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn failure(&self, error: ImapError) -> Error {
        failure(&self.host, error)
    }

    /// The folder is still open from before.
    pub fn mark_selected(&mut self, path: &str) {
        self.selected = Some(path.to_owned());
    }

    pub async fn select(&mut self, path: &str) -> Result<()> {
        if self.selected.as_deref() == Some(path) {
            return Ok(());
        }
        self.selected = None;
        let result = self.session.select(path).await;
        result.map_err(|error| failure(&self.host, error))?;
        self.selected = Some(path.to_owned());
        Ok(())
    }

    pub async fn status(&mut self, path: &str) -> Result<Mailbox> {
        let modseq = if self.features.condstore {
            " HIGHESTMODSEQ"
        } else {
            ""
        };
        self.session
            .status(
                path,
                format!("(MESSAGES UIDNEXT UIDVALIDITY UNSEEN{modseq})"),
            )
            .await
            .map_err(|error| failure(&self.host, error))
    }

    /// Numbers of the messages that fit, in the selected folder.
    pub async fn search(&mut self, criteria: &str) -> Result<BTreeSet<u32>> {
        let found = self
            .session
            .uid_search(criteria)
            .await
            .map_err(|error| failure(&self.host, error))?;
        Ok(found.into_iter().collect())
    }

    pub async fn fetch(&mut self, uids: &str, items: &str) -> Result<Vec<Fetch>> {
        let stream = self
            .session
            .uid_fetch(uids, items)
            .await
            .map_err(|error| failure(&self.host, error))?;
        stream
            .try_collect()
            .await
            .map_err(|error| failure(&self.host, error))
    }

    pub async fn store(&mut self, uid: u32, change: &str) -> Result<()> {
        let stream = self
            .session
            .uid_store(uid.to_string(), change)
            .await
            .map_err(|error| failure(&self.host, error))?;
        stream
            .try_collect::<Vec<_>>()
            .await
            .map_err(|error| failure(&self.host, error))?;
        Ok(())
    }

    /// Deletes one message for good. Without UIDPLUS it is only marked, because `EXPUNGE` would
    /// also delete what other apps have marked. Marked messages are never shown.
    pub async fn delete(&mut self, uid: u32) -> Result<()> {
        self.store(uid, "+FLAGS.SILENT (\\Deleted)").await?;
        if self.features.uidplus {
            let stream = self
                .session
                .uid_expunge(uid.to_string())
                .await
                .map_err(|error| failure(&self.host, error))?;
            stream
                .try_collect::<Vec<_>>()
                .await
                .map_err(|error| failure(&self.host, error))?;
        }
        Ok(())
    }

    /// Deletes everything in the open folder for good.
    pub async fn delete_all(&mut self) -> Result<()> {
        let failed = |error| failure(&self.host, error);
        let change = "+FLAGS.SILENT (\\Deleted)";
        let stream = self.session.uid_store("1:*", change).await;
        let stream = stream.map_err(failed)?;
        stream.try_collect::<Vec<_>>().await.map_err(failed)?;
        let stream = self.session.expunge().await.map_err(failed)?;
        stream.try_collect::<Vec<_>>().await.map_err(failed)?;
        Ok(())
    }
}

async fn greeting(client: &mut Client<Stream>, host: &str) -> Result<()> {
    match client.read_response().await {
        Ok(Some(_)) => Ok(()),
        _ => Err(Error::Offline(host.to_owned())),
    }
}

/// Whether the connection can still be used after an error.
pub fn is_usable<T>(result: &Result<T>) -> bool {
    matches!(
        result,
        Ok(_) | Err(Error::Refused(_) | Error::Provider(_) | Error::NotFound)
    )
}

/// Answers that will be the same next time.
const FINAL: &[&str] = &[
    "NoPerm",
    "NOPERM",
    "OverQuota",
    "OVERQUOTA",
    "TryCreate",
    "TRYCREATE",
    "NonExistent",
    "NONEXISTENT",
    "ReadOnly",
    "READ-ONLY",
    "CANNOT",
    "LIMIT",
];

pub fn failure(host: &str, error: ImapError) -> Error {
    match error {
        ImapError::No(text) if FINAL.iter().any(|code| text.contains(code)) => {
            Error::Refused(readable(&text))
        }
        ImapError::No(text) => Error::Provider(readable(&text)),
        ImapError::Bad(text) => Error::Refused(readable(&text)),
        ImapError::Validate(_) => Error::Refused("unsupported characters".into()),
        // After an answer that makes no sense, the next one cannot be trusted either.
        _ => Error::Offline(host.to_owned()),
    }
}

/// The server's own words out of the library's description.
fn readable(text: &str) -> String {
    let words = ["information: Some(\"", "info: Some(\""]
        .iter()
        .find_map(|start| text.split_once(start))
        .and_then(|(_, rest)| rest.split("\")").next());
    words.unwrap_or("no reason given").replace("\\\"", "\"")
}

/// A quoted string for a command. It cannot break out of its quotes or line.
pub fn quote(text: &str) -> String {
    let safe: String = text.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", safe.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Decodes a folder name (RFC 3501, section 5.1.3).
pub fn decode_name(name: &str) -> String {
    let mut decoded = String::new();
    let mut rest = name;
    while let Some((before, after)) = rest.split_once('&') {
        decoded.push_str(before);
        let Some((encoded, after)) = after.split_once('-') else {
            decoded.push('&');
            rest = after;
            continue;
        };
        if encoded.is_empty() {
            decoded.push('&');
        } else {
            decoded.push_str(&decode_part(encoded).unwrap_or_else(|| format!("&{encoded}-")));
        }
        rest = after;
    }
    decoded + rest
}

/// The opposite of `decode_name`.
pub fn encode_name(name: &str) -> String {
    use base64::{Engine, alphabet, engine::general_purpose::*};
    let engine = GeneralPurpose::new(&alphabet::IMAP_MUTF7, NO_PAD);
    let mut encoded = String::new();
    let mut special = String::new();
    // The space at the end only closes the last part.
    for character in name.chars().chain([' ']) {
        let is_plain = matches!(character, ' '..='~');
        if is_plain && !special.is_empty() {
            let bytes: Vec<u8> = special.encode_utf16().flat_map(u16::to_be_bytes).collect();
            encoded += &format!("&{}-", engine.encode(bytes));
            special.clear();
        }
        match character {
            '&' => encoded.push_str("&-"),
            _ if is_plain => encoded.push(character),
            _ => special.push(character),
        }
    }
    encoded.pop();
    encoded
}

fn decode_part(encoded: &str) -> Option<String> {
    use base64::{Engine, alphabet, engine::general_purpose::*};
    let engine = GeneralPurpose::new(&alphabet::IMAP_MUTF7, NO_PAD);
    let bytes = engine.decode(encoded).ok()?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_folder_names() {
        for (name, decoded) in [
            ("Archive", "Archive"),
            ("Tom &- Jerry", "Tom & Jerry"),
            ("&BBAEQARFBDgEMg-/2026", "Архив/2026"),
            ("broken &", "broken &"),
            ("&!!-", "&!!-"),
        ] {
            assert_eq!(decode_name(name), decoded);
        }
        for name in [
            "Archive",
            "Tom & Jerry",
            "Архив/2026",
            "a 📁",
            "&",
            "Ä &- ü",
        ] {
            let encoded = encode_name(name);
            assert!(encoded.is_ascii());
            assert_eq!(decode_name(&encoded), name);
        }
        assert_eq!(encode_name("Архив/2026"), "&BBAEQARFBDgEMg-/2026");
    }

    #[test]
    fn a_quoted_string_cannot_end_a_command() {
        assert_eq!(quote("a\"b\\c\r\nLOGOUT"), "\"a\\\"b\\\\cLOGOUT\"");
    }

    #[test]
    fn shows_the_words_of_the_server() {
        let error = "code: None, info: Some(\"Mailbox is \\\"full\\\"\")";
        assert_eq!(readable(error), "Mailbox is \"full\"");
    }
}
