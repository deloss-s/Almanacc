//! Reads the list of attachments out of a `BODYSTRUCTURE`.

use almanacc_core::{mime, model::Attachment};
use async_imap::imap_proto::{
    BodyContentCommon, BodyContentSinglePart, BodyStructure, ContentEncoding,
};

pub fn attachments(body: &BodyStructure<'_>, html: &str) -> Vec<Attachment> {
    let mut found = Vec::new();
    collect(body, html, &mut found);
    found
}

fn collect(body: &BodyStructure<'_>, html: &str, found: &mut Vec<Attachment>) {
    let (common, part, is_text) = match body {
        BodyStructure::Multipart { bodies, .. } => {
            for body in bodies {
                collect(body, html, found);
            }
            return;
        }
        BodyStructure::Text { common, other, .. } => (common, other, true),
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Message { common, other, .. } => (common, other, false),
    };
    let is_file = common
        .disposition
        .as_ref()
        .is_some_and(|disposition| disposition.ty.eq_ignore_ascii_case("attachment"));
    if is_text && !is_file {
        return;
    }
    let kind = format!("{}/{}", common.ty.ty, common.ty.subtype).to_lowercase();
    let content_id = part
        .id
        .as_deref()
        .map(|id| id.trim_matches(['<', '>']).to_owned())
        .filter(|id| html.contains(&format!("cid:{id}")));
    found.push(Attachment {
        name: mime::file_name(&kind, &parameters(common)),
        size: size(part),
        content_id,
        ..Attachment::default()
    });
}

/// The parameters that can hold a name, as they would stand in a header.
fn parameters(common: &BodyContentCommon<'_>) -> Vec<(String, String)> {
    let disposition = common
        .disposition
        .as_ref()
        .and_then(|disposition| disposition.params.as_ref());
    [disposition, common.ty.params.as_ref()]
        .into_iter()
        .flatten()
        .flatten()
        .map(|(name, value)| (name.to_lowercase(), value.to_string()))
        .collect()
}

fn size(part: &BodyContentSinglePart<'_>) -> u64 {
    let encoded = u64::from(part.octets);
    match part.transfer_encoding {
        // Four characters for three bytes, and a line break after every 76.
        ContentEncoding::Base64 => encoded * 76 / 78 * 3 / 4,
        _ => encoded,
    }
}
