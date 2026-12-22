//! Serves message bodies to the sandboxed frame, each with its own Content Security Policy.
//!
//! The UI never receives message HTML: it only gets the address of the frame.

use almanacc_core::sanitize::{
    Layout, RemoteImages, content_security_policy, mark_misleading_links, sanitize_for,
};
use tauri::http::{Response, StatusCode, header};

/// Adapts wide messages to the frame and shows where a link leads. The frame has no scripts, so
/// the address is drawn with CSS.
const STYLE: &str = "\
    :root { color-scheme: light; background: #fff; color: #1f1f1f; }\
    body { margin: 16px 16px 48px; font: 14px/1.5 system-ui, sans-serif; overflow-wrap: anywhere; }\
    img, table { max-width: 100%; }\
    img { height: auto; }\
    a:hover::after, a:focus-visible::after { content: attr(href); position: fixed; left: 8px;\
      bottom: 8px; max-width: calc(100% - 40px); padding: 4px 8px; border-radius: 8px;\
      background: #1f1f1f; color: #fff; font: 12px/1.4 system-ui, sans-serif; }\
    a[data-leads-to]::before { content: '\\26A0  opens ' attr(data-leads-to) ': ';\
      color: #b3261e; font-weight: 600; }";

/// Below this width a message gets the layout for phones.
const NARROW: u32 = 600;

/// A page with a fixed width stays as it is when the frame zooms, and can be moved around.
fn fixed_width(width: u32) -> String {
    let narrow = if width < NARROW {
        "body { margin: 12px 12px 48px; font-size: 16px; }\
         body, td, th { overflow-wrap: break-word; }\
         a { overflow-wrap: anywhere; }\
         pre { white-space: pre-wrap; }"
    } else {
        ""
    };
    format!("html {{ width: {width}px; text-size-adjust: none; }}{narrow}")
}

/// Tokens for the frame's `sandbox`. They let a clicked link leave the frame and nothing else.
///
/// The window refuses the navigation or popup and hands the address to the system instead. The
/// Android WebView has no popups, so there a click arrives as a navigation of the whole window.
pub const SANDBOX: &str = if cfg!(target_os = "android") {
    "allow-popups allow-top-navigation-by-user-activation"
} else {
    "allow-popups"
};

/// `inline_base` is the address below which the message's own images are served.
///
/// `width` is the width of the frame in pixels if the message has to fit it, as on touch screens.
pub fn document(
    untrusted: &str,
    images: RemoteImages,
    inline_base: Option<&str>,
    width: Option<u32>,
) -> String {
    let layout = match width {
        Some(width) if width < NARROW => Layout::Narrow,
        _ => Layout::Original,
    };
    let body = sanitize_for(untrusted, images, inline_base, layout).html;
    page(&mark_misleading_links(&body), width)
}

pub fn page(body: &str, width: Option<u32>) -> String {
    let width = width.map(fixed_width).unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <style>{STYLE}{width}</style></head><body>{body}</body></html>"
    )
}

pub fn response(html: String, images: RemoteImages, scheme: &str) -> Response<Vec<u8>> {
    let inline_source = if cfg!(any(windows, target_os = "android")) {
        origin(scheme)
    } else {
        format!("{scheme}:")
    };
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(
            header::CONTENT_SECURITY_POLICY,
            content_security_policy(images, SANDBOX, &inline_source),
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::CACHE_CONTROL, "no-store")
        .body(html.into_bytes())
        .expect("static headers are valid")
}

#[cfg_attr(feature = "mail-probe", allow(dead_code))]
pub fn image(kind: &str, content: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .body(content)
        .expect("the kind is one of a fixed list")
}

pub fn not_found() -> Response<Vec<u8>> {
    let mut response = response(String::new(), RemoteImages::Block, "mail");
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}

/// Base address of a custom protocol. Windows and Android serve it over `http`.
pub fn origin(scheme: &str) -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{scheme}.localhost")
    } else {
        format!("{scheme}://localhost")
    }
}
