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
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Original,
    /// Most messages are made for 600 pixels and more. Senders describe the version for phones in
    /// style sheets, which are removed, so wide columns and spaces have to shrink here.
    Narrow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sanitized {
    /// A fragment for the document body.
    pub html: String,
    /// How many remote images were removed.
    pub blocked_images: usize,
}

/// Images that belong to the message have `cid:` addresses. `inline_base` replaces that prefix, and
/// what follows is encoded as one part of a path. Without it they are removed.
pub fn sanitize(untrusted: &str, images: RemoteImages, inline_base: Option<&str>) -> Sanitized {
    sanitize_for(untrusted, images, inline_base, Layout::Original)
}

/// Like `sanitize`, and changes the sizes that the sender chose if the screen is narrow.
pub fn sanitize_for(
    untrusted: &str,
    images: RemoteImages,
    inline_base: Option<&str>,
    layout: Layout,
) -> Sanitized {
    let inline_base = inline_base.map(str::to_owned);
    let blocked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&blocked);

    let mut builder = Builder::default();
    builder
        .add_tags(["center", "font"])
        // The title of the page is not a part of its text.
        .add_clean_content_tags(["title"])
        .add_generic_attributes(LAYOUT_ATTRIBUTES)
        .add_tag_attributes("font", ["face", "size"])
        .filter_style_properties(HashSet::from_iter(STYLE_PROPERTIES.iter().copied()))
        .url_schemes(HashSet::from(["http", "https", "mailto", "data", "cid"]))
        // Relative and protocol-relative addresses have no meaning in an email.
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .set_tag_attribute_value("a", "target", "_blank")
        .attribute_filter(move |element, attribute, value| {
            if attribute == "style" {
                let safe = safe_declarations(value);
                return Some(Cow::Owned(match layout {
                    Layout::Original => safe,
                    Layout::Narrow => narrow_declarations(element, &safe),
                }));
            }
            if layout == Layout::Narrow && attribute == "width" && element != "img" {
                return narrow_width(element, value).map(Cow::Borrowed);
            }
            if let ("img", "src", Some(id)) = (element, attribute, content_id(value)) {
                return inline_base.as_ref().map(|base| {
                    Cow::Owned(if base == "cid:" {
                        format!("{base}{id}")
                    } else {
                        format!("{base}{}", utf8_percent_encode(&id, NON_ALPHANUMERIC))
                    })
                });
            }
            // Android refuses connections without encryption.
            if cfg!(target_os = "android")
                && (element, attribute, images) == ("img", "src", RemoteImages::Allow)
                && has_scheme(value, "http://")
            {
                return Some(Cow::Owned(format!("https://{}", &value.trim_start()[7..])));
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

/// Wider columns and boxes do not fit on a phone together with something else.
const NARROW_WIDTH: f32 = 200.0;
const NARROW_SPACE: (f32, f32) = (32.0, 16.0);

/// A number of pixels, with or without the unit.
fn pixels(value: &str) -> Option<f32> {
    let value = value.trim().to_ascii_lowercase();
    value
        .strip_suffix("px")
        .unwrap_or(&value)
        .trim()
        .parse()
        .ok()
}

/// The width that an element gets on a phone. Without one it adapts to its content.
fn narrow_width<'a>(element: &str, value: &'a str) -> Option<&'a str> {
    match pixels(value) {
        Some(width) if width > NARROW_WIDTH => (element == "table").then_some("100%"),
        _ => Some(value),
    }
}

/// Shrinks what makes a message wider than a phone. Expects the result of `safe_declarations`.
fn narrow_declarations(element: &str, style: &str) -> String {
    let space = |value: &str, limit: f32| match pixels(value) {
        Some(size) if size > limit => format!("{limit}px"),
        _ => value.to_owned(),
    };
    let (vertical, horizontal) = NARROW_SPACE;
    let mut result = Vec::new();
    for declaration in style.split(';') {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let lower = value.to_ascii_lowercase();
        let value = if lower.contains("!important") {
            lower.replace("!important", "")
        } else {
            value.to_owned()
        };
        let value = value.trim();
        let value = match name.as_str() {
            "min-width" => continue,
            "white-space" if value.eq_ignore_ascii_case("nowrap") => continue,
            "width" if element != "img" => match narrow_width(element, value) {
                Some(width) => width.to_owned(),
                None => continue,
            },
            "padding-left" | "padding-right" | "margin-left" | "margin-right" => {
                space(value, horizontal)
            }
            "padding-top" | "padding-bottom" | "margin-top" | "margin-bottom" => {
                space(value, vertical)
            }
            "padding" | "margin" if !value.contains('(') => {
                let parts: Vec<_> = value.split_whitespace().collect();
                let sides = match parts[..] {
                    [all] => [all, all, all, all],
                    [y, x] => [y, x, y, x],
                    [top, x, bottom] => [top, x, bottom, x],
                    [top, right, bottom, left] => [top, right, bottom, left],
                    _ => continue,
                };
                let limits = [vertical, horizontal, vertical, horizontal];
                sides
                    .iter()
                    .zip(limits)
                    .map(|(side, limit)| space(side, limit))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            _ => value.to_owned(),
        };
        result.push(format!("{name}:{value}"));
    }
    result.join(";")
}

/// The policy for the message document. It allows no scripts, frames, forms or connections.
///
/// `sandbox` holds the same tokens as the frame's attribute, so that each works without the other.
///
/// `inline_source` is where the images of the message itself come from.
pub fn content_security_policy(images: RemoteImages, sandbox: &str, inline_source: &str) -> String {
    let sources = match images {
        RemoteImages::Block => "data:",
        RemoteImages::Allow => "data: https: http:",
    };
    format!(
        "default-src 'none'; img-src {sources} {inline_source}; style-src 'unsafe-inline'; form-action 'none'; \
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

/// The identifier in a `cid:` address.
fn content_id(url: &str) -> Option<String> {
    let id = has_scheme(url, "cid:").then(|| &url.trim()[4..])?;
    // Senders may have encoded it already.
    Some(percent_decode_str(id).decode_utf8_lossy().into_owned())
}

fn has_scheme(url: &str, prefix: &str) -> bool {
    url.trim_start()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Marks links whose text names another site than the one they lead to. Expects sanitized HTML.
///
/// The message frame shows the value of `data-leads-to` next to such a link.
pub fn mark_misleading_links(html: &str) -> String {
    let mut result = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<a ") {
        let (before, link) = rest.split_at(start);
        result.push_str(before);
        let end = link.find("</a>").unwrap_or(link.len());
        let (link, after) = link.split_at(end);
        match misleading_target(link) {
            Some(host) => {
                // The host has only safe characters, see `host_of`.
                result.push_str(&format!("<a data-leads-to=\"{host}\" "));
                result.push_str(&link[3..]);
            }
            None => result.push_str(link),
        }
        rest = after;
    }
    result + rest
}

fn misleading_target(link: &str) -> Option<String> {
    let (tag, content) = link.split_once('>')?;
    let address = tag.split_once("href=\"")?.1.split('"').next()?;
    let target = is_web(address).then(|| host_of(address))??;
    let text = plain_text(content, 300);
    let shown = host_of(text.split_whitespace().next()?)?;
    let related = |one: &str, other: &str| {
        one == other
            || one
                .strip_suffix(other)
                .is_some_and(|rest| rest.ends_with('.'))
    };
    (!related(&shown, &target) && !related(&target, &shown)).then_some(target)
}

/// The host in something that looks like a web address, without `www.`.
fn host_of(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let is_address = is_web(&lower);
    let host = lower
        .split_once("://")
        .map_or(lower.as_str(), |(_, rest)| rest);
    let host = host.split(['/', '?', '#', ':']).next()?;
    // Everything before `@` is a user name. Outside an address it is an email.
    let host = match host.rsplit_once('@') {
        Some((_, host)) if is_address => host,
        Some(_) => return None,
        None => host,
    };
    let host = host.trim_end_matches('.');
    let host = host.strip_prefix("www.").unwrap_or(host);
    let (_, last) = host.rsplit_once('.')?;
    let is_name = host
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '.');
    // `report.pdf` and `version 1.2` are not addresses, but only a full address is certain.
    let is_domain = last.len() >= 2 && last.chars().all(char::is_alphabetic);
    let is_file = [
        "pdf", "doc", "docx", "xls", "xlsx", "txt", "zip", "png", "jpg", "html",
    ]
    .contains(&last);
    (is_name && (is_address || (is_domain && !is_file))).then(|| host.to_owned())
}
