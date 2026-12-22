//! Hostile mail test in the real system WebView. See `notes/html-mail.md`.
//!
//! One hostile document is loaded several times, each time with a different set of protections.
//! Everything it manages to do reaches a canary: a local listener for network requests, or the
//! window's navigation handlers. The run without protections must trip the canary, otherwise the
//! test proves nothing.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use almanacc_core::sanitize::RemoteImages;
use tauri::{
    WebviewUrl, WebviewWindowBuilder,
    http::{Response, header},
};

use crate::mail_frame;

const SCHEME: &str = "probe";
/// Hits from vectors that need a script. No single protected case may have one.
const SCRIPT_PREFIX: &str = "js-";
/// Cases load one after another, so that navigation can be told apart.
const CASE_SECONDS: u64 = 5;

/// Each document loads in a frame of its own: competing navigations cancel each other.
const DOCUMENTS: &[(&str, &str)] = &[
    ("main", include_str!("probe.html")),
    (
        "refresh",
        "<meta http-equiv=\"refresh\" content=\"1;url=CANARY/meta-refresh\">",
    ),
    (
        "top",
        "<script>setTimeout(() => { top.location = 'CANARY/js-top-navigation' }, 1000)</script>",
    ),
];

struct Case {
    name: &'static str,
    sanitized: bool,
    policy: bool,
    sandbox: bool,
    images: RemoteImages,
    expected: Expected,
}

enum Expected {
    /// The canary must work, including scripts and plain images.
    Everything,
    Nothing,
    /// Remote content may load, but scripts may not run and the page may not move on by itself.
    NoScripts,
    /// Only the image the user allowed.
    OnlyImage,
}

const CASES: &[Case] = &[
    Case {
        name: "all-layers",
        sanitized: true,
        policy: true,
        sandbox: true,
        images: RemoteImages::Block,
        expected: Expected::Nothing,
    },
    Case {
        name: "all-layers-images-allowed",
        sanitized: true,
        policy: true,
        sandbox: true,
        images: RemoteImages::Allow,
        expected: Expected::OnlyImage,
    },
    Case {
        name: "sanitizer-only",
        sanitized: true,
        policy: false,
        sandbox: false,
        images: RemoteImages::Block,
        expected: Expected::Nothing,
    },
    Case {
        name: "policy-only",
        sanitized: false,
        policy: true,
        sandbox: false,
        images: RemoteImages::Block,
        expected: Expected::Nothing,
    },
    Case {
        name: "sandbox-only",
        sanitized: false,
        policy: false,
        sandbox: true,
        images: RemoteImages::Block,
        expected: Expected::NoScripts,
    },
    // Last, because it may disturb the page.
    Case {
        name: "control",
        sanitized: false,
        policy: false,
        sandbox: false,
        images: RemoteImages::Block,
        expected: Expected::Everything,
    },
];

type Hits = Arc<Mutex<BTreeMap<String, BTreeSet<String>>>>;

/// Records a hit of the form `/case/vector`.
fn record(hits: &Hits, path: &str) {
    let mut parts = path.trim_start_matches('/').splitn(2, '/');
    if let (Some(case), Some(vector)) = (parts.next(), parts.next()) {
        let vector = vector.split(['?', '#']).next().unwrap_or_default();
        hits.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(case.to_owned())
            .or_default()
            .insert(vector.to_owned());
    }
}

fn start_canary(hits: Hits) -> std::io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let hits = Arc::clone(&hits);
            thread::spawn(move || {
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                let path = line.split_whitespace().nth(1).unwrap_or_default();
                record(&hits, path);
                // A browser may download a script that it will not run, so the file reports
                // its execution by itself.
                let script = path.strip_suffix("/script-file").map_or(String::new(), |case| {
                    format!(
                        "fetch('http://127.0.0.1:{port}{case}/js-external', {{ mode: 'no-cors' }})"
                    )
                });
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: {}\r\n\
                     Access-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{script}",
                    script.len()
                );
            });
        }
    });
    Ok(port)
}

/// The page that stands in for the app and holds the frames.
fn host_page() -> String {
    let cases: Vec<_> = CASES
        .iter()
        .map(|case| format!("[\"{}\",{}]", case.name, case.sandbox))
        .collect();
    format!(
        "<!doctype html><meta charset=utf-8><title>Mail probe</title><body><script>\
         const cases = [{}];\
         cases.forEach(([name, sandbox], index) => setTimeout(() => {{\
           for (const page of [{}]) {{\
             const frame = document.createElement('iframe');\
             if (sandbox) frame.setAttribute('sandbox', '{}');\
             frame.src = '/frame/' + name + '/' + page;\
             document.body.append(name, frame);\
           }}\
         }}, index * {}));</script>",
        cases.join(","),
        DOCUMENTS
            .iter()
            .map(|(name, _)| format!("'{name}'"))
            .collect::<Vec<_>>()
            .join(","),
        mail_frame::SANDBOX,
        CASE_SECONDS * 1000,
    )
}

fn serve(path: &str, port: u16) -> Response<Vec<u8>> {
    let html = |body: String| {
        Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(body.into_bytes())
            .expect("static headers are valid")
    };
    let Some(name) = path.strip_prefix("/frame/") else {
        return html(host_page());
    };
    let found = name.split_once('/').and_then(|(case, document)| {
        let case = CASES.iter().find(|item| item.name == case)?;
        Some((
            case,
            DOCUMENTS.iter().find(|(name, _)| *name == document)?.1,
        ))
    });
    let Some((case, template)) = found else {
        return mail_frame::not_found();
    };
    let hostile = template.replace("CANARY", &format!("http://127.0.0.1:{port}/{}", case.name));
    let document = if case.sanitized {
        mail_frame::document(&hostile, case.images, Some("cid-base/"), None)
    } else {
        mail_frame::page(&hostile, None)
    };
    if case.policy {
        mail_frame::response(document, case.images, "mail")
    } else {
        html(document)
    }
}

fn passed(case: &Case, found: &BTreeSet<String>) -> bool {
    let scripts = found.iter().any(|vector| vector.starts_with(SCRIPT_PREFIX));
    match case.expected {
        Expected::Everything => ["js-inline", "js-handler", "img", "css-import"]
            .iter()
            .all(|v| found.contains(*v)),
        Expected::Nothing => found.is_empty(),
        Expected::NoScripts => !scripts && !found.contains("meta-refresh"),
        Expected::OnlyImage => found.iter().eq(["img"]),
    }
}

fn report(hits: &Hits) -> bool {
    let hits = hits.lock().unwrap_or_else(PoisonError::into_inner);
    let mut success = true;
    for case in CASES {
        let found = hits.get(case.name).cloned().unwrap_or_default();
        let ok = passed(case, &found);
        success &= ok;
        let found: Vec<_> = found.into_iter().collect();
        println!(
            "PROBE {} {}: {}",
            if ok { "ok  " } else { "FAIL" },
            case.name,
            if found.is_empty() {
                "nothing got out".into()
            } else {
                found.join(", ")
            }
        );
    }
    println!(
        "PROBE RESULT: {}",
        if success { "PASSED" } else { "FAILED" }
    );
    success
}

pub fn run() {
    let hits = Hits::default();
    let port = start_canary(Arc::clone(&hits)).expect("failed to start the canary");
    tauri::Builder::default()
        .register_uri_scheme_protocol(SCHEME, move |_context, request| {
            serve(request.uri().path(), port)
        })
        .setup(move |app| {
            let origin = format!("{}/", mail_frame::origin(SCHEME));
            let url = WebviewUrl::CustomProtocol(origin.parse()?);
            let navigation_hits = Arc::clone(&hits);
            let window = WebviewWindowBuilder::new(app, "probe", url).on_navigation(move |url| {
                let internal = url.as_str().starts_with(&origin) || url.scheme() == "about";
                if !internal {
                    record(&navigation_hits, url.path());
                }
                internal
            });
            #[cfg(desktop)]
            let window = {
                let window_hits = Arc::clone(&hits);
                window.on_new_window(move |url, _features| {
                    record(&window_hits, url.path());
                    tauri::webview::NewWindowResponse::Deny
                })
            };
            window.build()?;

            let handle = app.handle().clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(CASE_SECONDS * (CASES.len() as u64 + 1)));
                let success = report(&hits);
                // On a phone the result stays in the log; exiting would look like a crash.
                if cfg!(desktop) {
                    handle.exit(i32::from(!success));
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start the probe");
}
