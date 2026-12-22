//! Turns untrusted email HTML into a document that is safe to show in the message frame.
//!
//! This is the first of three layers. The frame's `sandbox` attribute and the Content Security
//! Policy below must each hold on their own; see `notes/html-mail.md`.

use std::{
    borrow::Cow,
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use ammonia::{Builder, UrlRelative};

/// CSS properties that cannot load anything, cover the app or hide where a link leads.
/// Shorthands that accept `url()`, such as `background`, are left out on purpose.
const STYLE_PROPERTIES: &[&str] = &[
    "background-color",
    "border",
    "border-bottom",
    "border-collapse",
    "border-color",
    "border-left",
    "border-radius",
    "border-right",
    "border-spacing",
    "border-style",
    "border-top",
    "border-width",
    "color",
    "direction",
    "display",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-width",
    "min-width",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "text-align",
    "text-decoration",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
    "word-break",
];

const LAYOUT_ATTRIBUTES: &[&str] = &[
    "align",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "color",
    "dir",
    "height",
    "lang",
    "style",
    "valign",
    "width",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteImages {
    Block,
    Allow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sanitized {
    /// A fragment for the document body.
    pub html: String,
    /// How many remote images were removed.
    pub blocked_images: usize,
}

pub fn sanitize(untrusted: &str, images: RemoteImages) -> Sanitized {
    let blocked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&blocked);

    let mut builder = Builder::default();
    builder
        .add_tags(["center", "font"])
        .add_generic_attributes(LAYOUT_ATTRIBUTES)
        .add_tag_attributes("font", ["face", "size"])
        .filter_style_properties(HashSet::from_iter(STYLE_PROPERTIES.iter().copied()))
        .url_schemes(HashSet::from(["http", "https", "mailto", "data"]))
        // Relative and protocol-relative addresses have no meaning in an email.
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .set_tag_attribute_value("a", "target", "_blank")
        .attribute_filter(move |element, attribute, value| {
            if attribute == "style" {
                return Some(Cow::Owned(safe_declarations(value)));
            }
            let allowed = match (element, attribute) {
                ("img", "src") if is_inline_image(value) => true,
                ("img", "src") if is_web(value) => {
                    if images == RemoteImages::Block {
                        counter.fetch_add(1, Ordering::Relaxed);
                    }
                    images == RemoteImages::Allow
                }
                ("a", "href") => is_web(value) || has_scheme(value, "mailto:"),
                (_, "src" | "href" | "cite") => false,
                _ => true,
            };
            allowed.then_some(Cow::Borrowed(value))
        });
    let html = builder.clean(untrusted).to_string();
    Sanitized {
        html,
        blocked_images: blocked.load(Ordering::Relaxed),
    }
}

/// The first `limit` characters of the text in untrusted HTML, on one line.
pub fn plain_text(untrusted: &str, limit: usize) -> String {
    // A space between blocks keeps their words apart.
    let spaced = untrusted.replace('<', " <");
    let text = Builder::empty()
        .clean_content_tags(HashSet::from(["script", "style"]))
        .clean(&spaced)
        .to_string();
    let mut line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for (entity, character) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ] {
        line = line.replace(entity, character);
    }
    line.chars().take(limit).collect()
}

/// Drops declarations whose value calls a function other than a color or `calc`. The property list
/// alone does not check values, so `width: url(...)` would pass it.
fn safe_declarations(style: &str) -> String {
    let is_safe = |declaration: &&str| {
        let lower = declaration.to_ascii_lowercase();
        let mut parts = lower.split('(').peekable();
        let mut calls_are_safe = true;
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                let name = part
                    .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .next();
                calls_are_safe &=
                    matches!(name, Some("rgb" | "rgba" | "hsl" | "hsla" | "calc" | ""));
            }
        }
        // Escapes and comments can hide a function name.
        calls_are_safe && !lower.contains(['\\', '@']) && !lower.contains("/*")
    };
    style
        .split(';')
        .filter(is_safe)
        .collect::<Vec<_>>()
        .join(";")
}

/// The policy for the message document. It allows no scripts, frames, forms or connections.
///
/// `sandbox` holds the same tokens as the frame's attribute, so that each works without the other.
pub fn content_security_policy(images: RemoteImages, sandbox: &str) -> String {
    let sources = match images {
        RemoteImages::Block => "data:",
        RemoteImages::Allow => "data: https: http:",
    };
    format!(
        "default-src 'none'; img-src {sources}; style-src 'unsafe-inline'; form-action 'none'; \
         base-uri 'none'; sandbox {sandbox}"
    )
}

/// Whether the system browser or mail handler may open an address found in a message.
pub fn is_openable(url: &str) -> bool {
    is_web(url) || has_scheme(url, "mailto:")
}

fn is_web(url: &str) -> bool {
    has_scheme(url, "https://") || has_scheme(url, "http://")
}

/// SVG is excluded, because it can carry scripts and external references.
fn is_inline_image(url: &str) -> bool {
    ["png", "jpeg", "gif", "webp"]
        .iter()
        .any(|kind| has_scheme(url, &format!("data:image/{kind};base64,")))
}

fn has_scheme(url: &str, prefix: &str) -> bool {
    url.trim_start()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}
