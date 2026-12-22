//! Finds the mail servers of an address.
//!
//! Only the owner of the domain is asked: its DNS records (RFC 6186 and 8314), then its own
//! autoconfig file, then the usual names. No central directory learns the domain. The result is a
//! suggestion, which the user sees before the password is sent anywhere.

use std::time::Duration;

use almanacc_core::model::{MailSettings, Security, Server};
use hickory_resolver::{TokioResolver, proto::rr::RData};
use tokio::time::timeout;

use crate::tls;

const STEP: Duration = Duration::from_secs(8);
const LARGEST_FILE: usize = 256 * 1024;

pub fn icloud() -> MailSettings {
    MailSettings {
        incoming: server("imap.mail.me.com", 993, Security::Tls),
        outgoing: server("smtp.mail.me.com", 587, Security::StartTls),
        days: 90,
        ..MailSettings::default()
    }
}

/// Always returns something to start from. Servers that were not found have an empty name and the
/// usual port.
pub async fn discover(address: &str) -> MailSettings {
    let mut settings = MailSettings {
        url: String::new(),
        login: address.to_owned(),
        incoming: server("", 993, Security::Tls),
        outgoing: server("", 465, Security::Tls),
        days: 90,
    };
    let Some((user, domain)) = address.rsplit_once('@') else {
        return settings;
    };
    let domain = domain.trim().to_lowercase();
    let is_name = domain.contains('.')
        && domain
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '.');
    if !is_name {
        return settings;
    }

    let (records, file) = tokio::join!(
        timeout(STEP, from_records(&domain)),
        timeout(STEP, from_file(&domain, address, user))
    );
    let (incoming, outgoing) = records.unwrap_or_default();
    let file = file.ok().flatten();
    if let Some(found) = &file {
        settings.login.clone_from(&found.login);
    }
    settings.incoming = incoming
        .or_else(|| file.as_ref().map(|file| file.incoming.clone()))
        .unwrap_or(settings.incoming);
    settings.outgoing = outgoing
        .or_else(|| file.map(|file| file.outgoing))
        .unwrap_or(settings.outgoing);

    if settings.incoming.host.is_empty() {
        let guesses = [
            server(&format!("imap.{domain}"), 993, Security::Tls),
            server(&format!("mail.{domain}"), 993, Security::Tls),
            server(&domain, 993, Security::Tls),
        ];
        settings.incoming = first_answering(&guesses).await.unwrap_or_default();
    }
    if settings.outgoing.host.is_empty() {
        let same = settings.incoming.host.clone();
        let hosts = [format!("smtp.{domain}"), format!("mail.{domain}"), same];
        let guesses: Vec<_> = hosts
            .iter()
            .filter(|host| !host.is_empty())
            .flat_map(|host| {
                [
                    server(host, 465, Security::Tls),
                    server(host, 587, Security::StartTls),
                ]
            })
            .collect();
        settings.outgoing = first_answering(&guesses).await.unwrap_or_default();
    }
    settings
}

fn server(host: &str, port: u16, security: Security) -> Server {
    Server {
        host: host.to_owned(),
        port,
        security,
        certificate: None,
    }
}

async fn first_answering(servers: &[Server]) -> Option<Server> {
    let checks: Vec<_> = servers
        .iter()
        .cloned()
        .map(|server| {
            tokio::spawn(async move {
                let answers = timeout(STEP, tls::connect(&server)).await;
                matches!(answers, Ok(Ok(_))).then_some(server)
            })
        })
        .collect();
    for check in checks {
        if let Ok(Some(server)) = check.await {
            return Some(server);
        }
    }
    None
}

async fn from_records(domain: &str) -> (Option<Server>, Option<Server>) {
    let Some(resolver) = TokioResolver::builder_tokio()
        .ok()
        .and_then(|builder| builder.build().ok())
    else {
        return (None, None);
    };
    let look_up = async |service: &str, security| {
        let answer = resolver
            .srv_lookup(format!("{service}._tcp.{domain}."))
            .await
            .ok()?;
        let record = answer
            .answers()
            .iter()
            .filter_map(|record| match &record.data {
                RData::SRV(record) => Some(record),
                _ => None,
            })
            .min_by_key(|record| record.priority)?;
        let host = record.target.to_utf8();
        let host = host.trim_end_matches('.');
        // A single dot means that the domain does not offer the service.
        (!host.is_empty()).then(|| server(host, record.port, security))
    };
    let (imaps, imap, submissions, submission) = tokio::join!(
        look_up("_imaps", Security::Tls),
        look_up("_imap", Security::StartTls),
        look_up("_submissions", Security::Tls),
        look_up("_submission", Security::StartTls),
    );
    (imaps.or(imap), submissions.or(submission))
}

async fn from_file(domain: &str, address: &str, user: &str) -> Option<MailSettings> {
    // Fails only if it was done before.
    let _ = rustls::crypto::CryptoProvider::install_default(
        rustls::crypto::aws_lc_rs::default_provider(),
    );
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(STEP)
        .build()
        .ok()?;
    // The address is not sent along, although the format allows for it.
    for url in [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
    ] {
        let Ok(mut response) = client.get(url).send().await else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let mut content = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            content.extend_from_slice(&chunk);
            if content.len() > LARGEST_FILE {
                return None;
            }
        }
        let found = read_file(&String::from_utf8_lossy(&content), domain, address, user);
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Reads a Mozilla autoconfig file.
fn read_file(xml: &str, domain: &str, address: &str, user: &str) -> Option<MailSettings> {
    let document = roxmltree::Document::parse(xml).ok()?;
    let find = |tag: &str, kind: &str| {
        document
            .descendants()
            .filter(|node| node.has_tag_name(tag) && node.attribute("type") == Some(kind))
            .find_map(|node| {
                let text = |name: &str| {
                    let child = node.children().find(|child| child.has_tag_name(name))?;
                    Some(
                        child
                            .text()?
                            .trim()
                            .replace("%EMAILADDRESS%", address)
                            .replace("%EMAILLOCALPART%", user)
                            .replace("%EMAILDOMAIN%", domain),
                    )
                };
                let security = match text("socketType")?.as_str() {
                    "SSL" => Security::Tls,
                    "STARTTLS" => Security::StartTls,
                    // A file must not talk anybody into an open connection.
                    _ => return None,
                };
                let found = server(&text("hostname")?, text("port")?.parse().ok()?, security);
                Some((found, text("username")))
            })
    };
    let (incoming, login) = find("incomingServer", "imap")?;
    let (outgoing, _) = find("outgoingServer", "smtp")?;
    Some(MailSettings {
        url: String::new(),
        login: login.unwrap_or_else(|| address.to_owned()),
        incoming,
        outgoing,
        days: 90,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<?xml version="1.0"?>
<clientConfig version="1.1"><emailProvider id="x.example"><domain>x.example</domain>
<incomingServer type="pop3"><hostname>pop.x.example</hostname><port>995</port>
  <socketType>SSL</socketType><username>%EMAILADDRESS%</username></incomingServer>
<incomingServer type="imap"><hostname>plain.x.example</hostname><port>143</port>
  <socketType>plain</socketType><username>a</username></incomingServer>
<incomingServer type="imap"><hostname>mail.%EMAILDOMAIN%</hostname><port>993</port>
  <socketType>SSL</socketType><username>%EMAILLOCALPART%</username></incomingServer>
<outgoingServer type="smtp"><hostname>out.x.example</hostname><port>587</port>
  <socketType>STARTTLS</socketType></outgoingServer>
</emailProvider></clientConfig>"#;

    #[test]
    fn reads_an_autoconfig_file_and_skips_open_connections() {
        let found = read_file(FILE, "x.example", "ann@x.example", "ann").unwrap();
        assert_eq!(found.login, "ann");
        assert_eq!(found.incoming, server("mail.x.example", 993, Security::Tls));
        assert_eq!(
            found.outgoing,
            server("out.x.example", 587, Security::StartTls)
        );
        assert!(read_file("<html>", "x", "a@x", "a").is_none());
    }

    #[tokio::test]
    async fn nonsense_finds_nothing() {
        for address in ["", "ann", "ann@", "ann@localhost", "a@b/c.d"] {
            assert_eq!(discover(address).await.incoming.host, "");
        }
    }
}
