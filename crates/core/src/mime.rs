//! Reads and writes messages in the format in which they travel (RFC 5322 and MIME).

use std::borrow::Cow;

use base64::{Engine, prelude::BASE64_STANDARD};
use mail_builder::{
    MessageBuilder,
    headers::{address::Address, message_id::MessageId},
    mime::MimePart,
};
use mail_parser::{AddressList, MessageParser, MessagePart};

use crate::{
    Error, Result,
    files::Files,
    model::{Attachment, NewMessage, mailbox},
    outbox::Outgoing,
    sanitize::plain_text,
    storage::Database,
};

const SNIPPET_CHARACTERS: usize = 200;

/// Reads a message. It may be cut off at the end. Place and marks are left to the caller.
pub fn parse(raw: &[u8]) -> Option<NewMessage> {
    let message = MessageParser::default().parse(raw)?;
    let sender = message.from().and_then(|list| list.first());
    let address = sender.and_then(|sender| sender.address()).unwrap_or("");
    let name = sender.and_then(|sender| sender.name()).unwrap_or(address);
    let html = body(&message);
    let mut references: Vec<String> = [message.references(), message.in_reply_to()]
        .into_iter()
        .flatten()
        .flat_map(|list| list.iter().map(str::to_owned).collect::<Vec<_>>())
        .collect();
    references.dedup();
    Some(NewMessage {
        message_id: message.message_id().unwrap_or("").to_owned(),
        references,
        sender_name: name.to_owned(),
        sender_address: address.to_owned(),
        recipients: list(message.to()),
        cc: list(message.cc()),
        bcc: list(message.bcc()),
        reply_to: list(message.reply_to()),
        subject: message.subject().unwrap_or("").to_owned(),
        snippet: plain_text(&html, SNIPPET_CHARACTERS),
        received_at: message.date().map_or(0, |date| date.to_timestamp()),
        attachments: attached(&message)
            .iter()
            .map(|part| attachment(part, &html))
            .collect(),
        body_html: html,
        ..NewMessage::default()
    })
}

/// One attachment of a message: its name, type and content.
pub fn attachment_content(raw: &[u8], wanted: &Attachment, index: usize) -> Option<File> {
    let message = MessageParser::default().parse(raw)?;
    let parts = attached(&message);
    // A list that was made from a part of the message may count differently.
    let part = parts
        .get(index)
        .filter(|part| name(part) == wanted.name)
        .or_else(|| parts.iter().find(|part| name(part) == wanted.name))?;
    Some(file(part))
}

/// Everything besides the text. Images between texts count as body parts, but are files as well.
fn attached<'m>(message: &'m mail_parser::Message<'_>) -> Vec<MessagePart<'m>> {
    let files: Vec<_> = message
        .attachments()
        .chain(message.html_body().filter(|part| !part.is_text()))
        .map(|part| part.id())
        .collect();
    message
        .parts()
        .filter(|part| files.contains(&part.id()))
        .collect()
}

/// The image that the text of a message shows under a `cid:` address.
pub fn inline_image(raw: &[u8], content_id: &str) -> Option<File> {
    let message = MessageParser::default().parse(raw)?;
    message
        .parts()
        .find(|part| part.content_id() == Some(content_id))
        .map(|part| file(&part))
        .filter(|file| {
            ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&file.kind.as_str())
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub kind: String,
    pub content: Vec<u8>,
}

fn file(part: &MessagePart<'_>) -> File {
    File {
        name: name(part),
        kind: kind(part),
        content: match part.nested() {
            Some(message) => message.raw().to_vec(),
            None => part.decoded().into_owned(),
        },
    }
}

fn kind(part: &MessagePart<'_>) -> String {
    part.content_type().map_or_else(
        || "application/octet-stream".into(),
        |kind| {
            format!(
                "{}/{}",
                kind.ctype(),
                kind.subtype().unwrap_or("octet-stream")
            )
            .to_ascii_lowercase()
        },
    )
}

/// The name of an attachment from the parameters of its headers, decoded.
pub fn file_name(kind: &str, parameters: &[(String, String)]) -> String {
    let parameters: String = parameters
        .iter()
        .map(|(name, value)| {
            let value = value
                .replace(['\r', '\n'], "")
                .replace('\\', "\\\\")
                .replace('"', "\\\"");
            // Encoded values (RFC 2231) must stand without quotes.
            if name.ends_with('*') {
                format!("; {name}={value}")
            } else {
                format!("; {name}=\"{value}\"")
            }
        })
        .collect();
    let header = format!(
        "Content-Type: {kind}{parameters}\r\nContent-Disposition: attachment{parameters}\r\n\r\nx"
    );
    MessageParser::default()
        .parse(header.as_bytes())
        .map_or_else(|| "attachment".into(), |message| name(&message.root_part()))
}

fn name(part: &MessagePart<'_>) -> String {
    if let Some(name) = part
        .attachment_name()
        .filter(|name| !name.trim().is_empty())
    {
        // Only the last part of a path, and nothing that could hide the real ending.
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        return name
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            .collect();
    }
    if let Some(message) = part.nested() {
        let subject = message.headers().subject().unwrap_or("message");
        return format!("{}.eml", subject.replace(['/', '\\'], "-"));
    }
    let kind = kind(part);
    let (group, ending) = kind.split_once('/').unwrap_or(("file", "bin"));
    match ending {
        "octet-stream" => "attachment.bin".into(),
        ending => format!("{group}.{ending}"),
    }
}

fn attachment(part: &MessagePart<'_>, html: &str) -> Attachment {
    let content_id = part
        .content_id()
        .filter(|id| html.contains(&format!("cid:{id}")));
    Attachment {
        name: name(part),
        size: part.decoded_len() as u64,
        content_id: content_id.map(str::to_owned),
        ..Attachment::default()
    }
}

/// The text as HTML. A message can have several texts, for example one after an attachment.
fn body(message: &mail_parser::Message<'_>) -> String {
    let mut html = String::new();
    for part in message.html_body() {
        let Some(text) = part.text() else { continue };
        if part.is_content_type("text", "html") {
            html.push_str(&text);
        } else {
            html.push_str(&html_from_text(&text));
        }
    }
    html
}

fn html_from_text(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let linked: String = escaped
        .split_inclusive([' ', '\n', '\t'])
        .map(|word| {
            let address = word.trim_end();
            let is_link = address.starts_with("https://") || address.starts_with("http://");
            if is_link && !address.contains(['"', '\'']) {
                let address = address.trim_end_matches(['.', ',', ')', ';']);
                let rest = &word[address.len()..];
                Cow::Owned(format!("<a href=\"{address}\">{address}</a>{rest}"))
            } else {
                Cow::Borrowed(word)
            }
        })
        .collect();
    format!("<div style=\"white-space:pre-wrap\">{linked}</div>")
}

fn list(addresses: Option<AddressList<'_>>) -> String {
    addresses.map_or(String::new(), |addresses| {
        addresses
            .mailboxes()
            .filter_map(|mailbox| {
                let address = mailbox.address()?;
                Some(match mailbox.name().map(clean_name) {
                    Some(name) if !name.is_empty() => format!("{name} <{address}>"),
                    _ => address.to_owned(),
                })
            })
            .collect::<Vec<_>>()
            .join(", ")
    })
}

/// Lists are split at commas, so a name must not have any.
fn clean_name(name: &str) -> String {
    name.replace([',', ';', '<', '>', '"'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits a list as the user typed it into names and addresses.
pub fn split_addresses(list: &str) -> Vec<(String, String)> {
    list.split([',', ';', '\n'])
        .filter_map(|item| {
            let (name, address) = match item.rsplit_once('<') {
                Some((name, address)) => (name, address.trim_end().trim_end_matches('>')),
                None => ("", item),
            };
            let address: String = address
                .chars()
                .filter(|c| !c.is_control() && !c.is_whitespace())
                .collect();
            (!address.is_empty()).then(|| (clean_name(name), address))
        })
        .collect()
}

/// Writes a draft or outgoing message. All its attachments must be local files.
pub fn compose(database: &Database, files: &Files, id: i64) -> Result<Outgoing> {
    let message = database.message(id)?;
    let (message_id, bcc) = database.outgoing_headers(id)?;
    let html = match message.mailbox.as_str() {
        mailbox::DRAFTS => database.message_body(id)?,
        _ => database.outgoing_html(id)?,
    };
    let to = split_addresses(&message.recipients);
    let cc = split_addresses(&message.cc);
    let bcc = split_addresses(&bcc);
    let host = message.sender_address.rsplit('@').next().unwrap_or("local");

    let mut images = Vec::new();
    let html = extract_images(&html, |kind, content| {
        let content_id = format!("image{}.{}@{host}", images.len() + 1, id);
        images.push((kind, content_id.clone(), content));
        content_id
    });

    let text = MimePart::new(
        "multipart/alternative",
        vec![
            MimePart::new("text/plain", plain_lines(&html)),
            MimePart::new(
                "text/html",
                format!("<!doctype html><html><body>{html}</body></html>"),
            ),
        ],
    );
    let mut related = vec![text];
    let mut attached = Vec::new();
    for (kind, content_id, content) in images {
        related.push(MimePart::new(kind, content).inline().cid(content_id));
    }
    for attachment in &message.attachments {
        let file = attachment
            .file
            .as_deref()
            .ok_or(Error::Invalid("an attachment is missing"))?;
        let part = MimePart::new(kind_of(&attachment.name), files.draft_file(file)?);
        match &attachment.content_id {
            Some(id) if html.contains(&format!("cid:{id}")) => {
                related.push(part.inline().cid(id.clone()));
            }
            _ => attached.push(part.attachment(attachment.name.clone())),
        }
    }
    let mut body = group("multipart/related", related);
    if !attached.is_empty() {
        attached.insert(0, body);
        body = group("multipart/mixed", attached);
    }

    let mut builder = MessageBuilder::new()
        .message_id(message_id)
        .date(message.received_at)
        .from((message.sender_name.clone(), message.sender_address.clone()))
        .subject(message.subject.clone())
        .body(body);
    if !to.is_empty() {
        builder = builder.to(addresses(&to));
    }
    if !cc.is_empty() {
        builder = builder.cc(addresses(&cc));
    }
    let references = database.answer_references(id)?;
    if let Some(last) = references.last() {
        builder = builder
            .in_reply_to(last.clone())
            .references(MessageId::from(references.clone()));
    }
    // Other recipients must not see the hidden ones, but the sender's own copy keeps them.
    let own = if bcc.is_empty() {
        builder.clone()
    } else {
        builder.clone().bcc(addresses(&bcc))
    };
    Ok(Outgoing {
        from: message.sender_address,
        recipients: [to, cc, bcc]
            .concat()
            .into_iter()
            .map(|(_, address)| address)
            .collect(),
        raw: builder.write_to_vec()?,
        own_copy: own.write_to_vec()?,
        thread_id: message.thread_id,
    })
}

fn group(kind: &'static str, mut parts: Vec<MimePart<'static>>) -> MimePart<'static> {
    if parts.len() == 1 {
        parts.remove(0)
    } else {
        MimePart::new(kind, parts)
    }
}

fn addresses(list: &[(String, String)]) -> Address<'static> {
    Address::new_list(
        list.iter()
            .map(|(name, address)| {
                let name = Some(name.clone()).filter(|name| !name.is_empty());
                Address::new_address(name, address.clone())
            })
            .collect(),
    )
}

/// Replaces images inside the HTML with `cid:` addresses, as many mail apps do not show others.
fn extract_images(html: &str, mut add: impl FnMut(String, Vec<u8>) -> String) -> String {
    const START: &str = "src=\"data:";
    let mut result = String::with_capacity(html.len().min(1 << 20));
    let mut rest = html;
    while let Some(start) = rest.find(START) {
        let (before, image) = rest.split_at(start);
        result.push_str(before);
        let Some(end) = image[START.len()..].find('"') else {
            rest = image;
            break;
        };
        let (address, after) = image.split_at(START.len() + end + 1);
        let content = address[START.len()..address.len() - 1]
            .split_once(";base64,")
            .and_then(|(kind, data)| Some((kind, BASE64_STANDARD.decode(data).ok()?)));
        match content {
            Some((kind, content)) => {
                result.push_str(&format!("src=\"cid:{}\"", add(kind.to_owned(), content)));
            }
            None => result.push_str(address),
        }
        rest = after;
    }
    result + rest
}

/// The text of a message for apps that do not show HTML.
pub fn plain_lines(html: &str) -> String {
    let mut marked = html.to_owned();
    for tag in ["<br", "</p>", "</div>", "</li>", "</blockquote>", "</tr>"] {
        marked = marked.replace(tag, &format!("\u{1}{tag}"));
    }
    plain_text(&marked, usize::MAX)
        .split('\u{1}')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
        + "\n"
}

fn kind_of(name: &str) -> String {
    let ending = name
        .rsplit_once('.')
        .map(|(_, ending)| ending.to_lowercase());
    match ending.as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("heic") => "image/heic",
        Some("svg") => "image/svg+xml",
        Some("txt" | "log" | "md") => "text/plain",
        Some("csv") => "text/csv",
        Some("ics") => "text/calendar",
        Some("html" | "htm") => "text/html",
        Some("zip") => "application/zip",
        Some("json") => "application/json",
        Some("mp3") => "audio/mpeg",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_files_are_decoded_and_harmless() {
        let name = |name: &str, value: &str| {
            file_name("application/pdf", &[(name.to_owned(), value.to_owned())])
        };
        assert_eq!(name("filename", "a.pdf"), "a.pdf");
        assert_eq!(name("filename*", "utf-8''%D1%91.pdf"), "ё.pdf");
        assert_eq!(name("name", "=?utf-8?B?0ZEucGRm?="), "ё.pdf");
        assert_eq!(name("filename", "../../etc/passwd"), "passwd");
        assert_eq!(name("filename", "a\u{202e}fdp.exe"), "afdp.exe");
        assert_eq!(name("size", "1"), "application.pdf");
    }

    #[test]
    fn a_text_message_keeps_its_lines_and_gets_links() {
        let raw =
            b"From: a@b.c\r\nSubject: =?koi8-r?B?8NLJ18XU?=\r\n\r\n1 < 2\r\nsee https://b.c/d.\r\n";
        let message = parse(raw).unwrap();
        assert_eq!(message.subject, "Привет");
        assert_eq!(message.sender_name, "a@b.c");
        assert!(message.body_html.contains("1 &lt; 2"));
        assert!(
            message
                .body_html
                .contains("<a href=\"https://b.c/d\">https://b.c/d</a>.")
        );
    }

    #[test]
    fn broken_and_cut_messages_do_not_panic() {
        let raw = b"From: x\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>Hi</p>\r\n--b\r\nContent-Type: image/png; name=a.png\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--b--";
        for end in 0..raw.len() {
            parse(&raw[..end]);
        }
        let message = parse(&raw[..raw.len() - 12]).unwrap();
        assert!(message.body_html.contains("Hi"));
        assert_eq!(message.attachments[0].name, "a.png");
    }
}
