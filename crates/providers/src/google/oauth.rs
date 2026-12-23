//! The sign-in in the system browser: authorization code with PKCE, returned to a random port of
//! this computer (RFC 8252). The app never sees the password.

use std::time::Duration;

use almanacc_core::{Error, Result, random_id};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use reqwest::Url;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::{Instant, sleep, timeout},
};

use super::{
    Client, Endpoints,
    api::{self, http},
};

/// All of the mail. Only this one lets the app empty the trash.
const MAIL: &str = "https://mail.google.com/";
const CALENDAR: &str = "https://www.googleapis.com/auth/calendar";
const TASKS: &str = "https://www.googleapis.com/auth/tasks";
const CONTACTS: &str = "https://www.googleapis.com/auth/contacts";
/// How long the user has for the pages of Google.
const PATIENCE: Duration = Duration::from_secs(600);
/// How long to try to reach Google with the answer of the browser, which is valid for some minutes.
const EXCHANGE: Duration = Duration::from_secs(300);
/// Brings the app back to the screen. The Android manifest has the same address.
const APP_LINK: &str = "almanacc://signed-in";
const LONGEST_REQUEST: usize = 16 * 1024;

/// What the user has allowed.
pub struct Grant {
    pub address: String,
    pub name: String,
    pub refresh_token: String,
    pub mail: bool,
    pub calendar: bool,
    pub tasks: bool,
    pub contacts: bool,
}

/// Opens the browser with `open` and waits until the user is done there. Dropping the future
/// cancels the sign-in.
pub async fn sign_in(
    endpoints: &Endpoints,
    client: &Client,
    address: Option<&str>,
    open: &(dyn Fn(&str) -> Result<()> + Sync),
) -> Result<Grant> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let state = random_id();
    // 64 characters, from 256 random bits.
    let verifier = random_id() + &random_id();
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, verifier.as_bytes());
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(digest);

    let mut url = Url::parse(&endpoints.authorize)
        .map_err(|_| Error::Invalid("the sign-in address is not valid"))?;
    url.query_pairs_mut()
        .append_pair("client_id", client.id())
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_type", "code")
        .append_pair(
            "scope",
            &format!("openid email profile {MAIL} {CALENDAR} {TASKS} {CONTACTS}"),
        )
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        // Only with the question for consent does Google always send a lasting token.
        .append_pair(
            "prompt",
            if address.is_some() {
                "consent"
            } else {
                "select_account consent"
            },
        );
    if let Some(address) = address {
        url.query_pairs_mut().append_pair("login_hint", address);
    }
    open(url.as_str())?;

    let code = timeout(PATIENCE, wait_for_code(&listener, &state))
        .await
        .map_err(|_| Error::Invalid("the sign-in took too long. Start it again"))??;
    drop(listener);
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("code_verifier", verifier.as_str()),
        ("redirect_uri", redirect.as_str()),
    ];
    // While the browser is on the screen, Android can keep the app away from the network. The user
    // comes back soon.
    let (http, begun) = (http(), Instant::now());
    let tokens = loop {
        match api::tokens(&http, endpoints, client, &form).await {
            Err(Error::Offline(_)) if begun.elapsed() < EXCHANGE => {
                sleep(Duration::from_secs(1)).await;
            }
            tokens => break tokens?,
        }
    };
    let allowed = |scope: &str| tokens.scope.split(' ').any(|granted| granted == scope);
    let (mail, calendar) = (allowed(MAIL), allowed(CALENDAR));
    let (tasks, contacts) = (allowed(TASKS), allowed(CONTACTS));
    if !mail && !calendar && !tasks && !contacts {
        return Err(Error::Invalid(
            "nothing was allowed. Sign in again and tick the boxes on the page of Google",
        ));
    }
    if tokens.refresh_token.is_empty() {
        return Err(Error::Provider(
            "Google did not allow lasting access. Sign in again".into(),
        ));
    }
    let person = claims(&tokens.id_token)
        .ok_or_else(|| Error::Provider("Google did not say whose account this is".into()))?;
    let text = |name: &str| person[name].as_str().unwrap_or("").to_owned();
    let address = text("email");
    if address.is_empty() {
        return Err(Error::Provider(
            "Google did not say whose account this is".into(),
        ));
    }
    Ok(Grant {
        name: Some(text("name"))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| address.clone()),
        address,
        refresh_token: tokens.refresh_token,
        mail,
        calendar,
        tasks,
        contacts,
    })
}

/// The content of an identity token. It came directly from Google over a secure connection, so its
/// signature says nothing new.
fn claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let json = BASE64_URL_SAFE_NO_PAD.decode(payload).ok()?;
    serde_json::from_slice(&json).ok()
}

async fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String> {
    let (sender, mut answers) = mpsc::channel(1);
    loop {
        tokio::select! {
            // Browsers also open connections on which nothing arrives, so none may block.
            connection = listener.accept() => {
                if let Ok((stream, _)) = connection {
                    let (sender, state) = (sender.clone(), state.to_owned());
                    tokio::spawn(async move {
                        let answer = timeout(Duration::from_secs(10), serve(stream, &state)).await;
                        if let Ok(Some(answer)) = answer {
                            let _ = sender.send(answer).await;
                        }
                    });
                }
            }
            Some(answer) = answers.recv() => return answer,
        }
    }
}

/// Answers one request. Returns the outcome if this was the browser coming back from Google.
async fn serve(mut stream: TcpStream, state: &str) -> Option<Result<String>> {
    let mut request = Vec::new();
    let mut buffer = [0; 2048];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        let count = stream.read(&mut buffer).await.ok()?;
        if count == 0 || request.len() > LONGEST_REQUEST {
            return None;
        }
        request.extend_from_slice(&buffer[..count]);
    }
    let text = String::from_utf8_lossy(&request);
    let outcome = text
        .strip_prefix("GET ")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|target| read_answer(target, state));
    let (status, message) = match &outcome {
        Some(Ok(_)) => (
            "200 OK",
            if cfg!(target_os = "android") {
                "Go back to Almanacc to finish."
            } else {
                "Almanacc has the answer. You can close this page."
            },
        ),
        Some(Err(_)) => (
            "200 OK",
            "The sign-in was not completed. You can close this page and try again in Almanacc.",
        ),
        None => ("404 Not Found", "Nothing here."),
    };
    // Not every browser follows the address by itself, so there is a button too.
    let (refresh, button) = if cfg!(target_os = "android") && outcome.is_some() {
        (
            format!("<meta http-equiv=refresh content=\"0;url={APP_LINK}\">"),
            format!(
                "<p><a href=\"{APP_LINK}\" style=\"display:inline-block;padding:14px 28px;\
                 border-radius:28px;background:#0b57d0;color:#fff;text-decoration:none\">\
                 Open Almanacc</a>"
            ),
        )
    } else {
        Default::default()
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\">\
         {refresh}\
         <title>Almanacc</title><body style=\"font:18px system-ui;text-align:center;\
         margin:20vh 24px;color-scheme:light dark\"><p>{message}</p>{button}"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
         Referrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    outcome
}

/// Reads the address to which Google has sent the browser. Requests of anybody else, who does not
/// know `state`, are ignored.
fn read_answer(target: &str, state: &str) -> Option<Result<String>> {
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    let value = |wanted: &str| {
        url.query_pairs()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/" || value("state")? != state {
        return None;
    }
    if let Some(code) = value("code") {
        return Some(Ok(code));
    }
    Some(Err(match value("error")?.as_str() {
        "access_denied" => Error::Invalid(
            "access was not allowed. If Google blocked it, add this address as a test user of your \
             Google Cloud project",
        ),
        _ => Error::Invalid("Google did not complete the sign-in"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_with_the_right_state_counts() {
        assert!(matches!(
            read_answer("/?state=s&code=4%2F0A", "s"),
            Some(Ok(code)) if code == "4/0A"
        ));
        assert!(matches!(
            read_answer("/?state=s&error=access_denied", "s"),
            Some(Err(Error::Invalid(_)))
        ));
        for other in [
            "/?state=x&code=a",
            "/?code=a",
            "/favicon.ico",
            "/x?state=s&code=a",
        ] {
            assert!(read_answer(other, "s").is_none(), "{other}");
        }
    }
}
