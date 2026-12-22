//! Requests to Google with a fresh access token, patience and readable errors.

use std::{
    collections::VecDeque,
    sync::{Mutex as SyncMutex, PoisonError},
    time::Duration,
};

use almanacc_core::{Error, Result};
use reqwest::{Method, StatusCode, header};
use serde::Deserialize;
use serde_json::Value;
use tokio::{
    sync::Mutex,
    time::{Instant, sleep, sleep_until},
};

use crate::tls;

use super::{Client, Endpoints};

const ATTEMPTS: u32 = 6;
/// Pauses before a request is sent again whose connection broke. Only then the account is offline.
const LOST_PAUSES: [Duration; 3] = [
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(3),
];
/// A longer pause that Google asks for is left to the next sync.
const LONGEST_PAUSE: u64 = 60;
/// Google counts the units of Gmail per minute.
const WINDOW: Duration = Duration::from_secs(60);

/// Between two changes of contacts. An import can have thousands.
const WRITE_PAUSE: Duration = Duration::from_millis(800);

/// Units of Gmail that may be spent in a minute. Google's limit is 6000 for a user. The rest is for
/// small requests, which are not counted here.
#[derive(Clone, Copy)]
pub enum Allowance {
    /// Leaves something for what the user does meanwhile.
    Background = 4800,
    User = 5700,
}

/// What was spent during the last minute.
#[derive(Default)]
struct Budget(VecDeque<(Instant, u32)>);

impl Budget {
    /// How long to wait until there is room for `units`.
    fn wait(&mut self, units: u32, limit: u32, now: Instant) -> Duration {
        while self.0.front().is_some_and(|(at, _)| now - *at >= WINDOW) {
            self.0.pop_front();
        }
        let mut spent: u32 = self.0.iter().map(|(_, units)| units).sum();
        let mut wait = Duration::ZERO;
        for (at, old) in &self.0 {
            if spent + units <= limit {
                break;
            }
            spent -= old;
            wait = (*at + WINDOW).saturating_duration_since(now);
        }
        wait
    }
}

/// The connection to one account.
pub struct Api {
    pub(super) endpoints: Endpoints,
    http: reqwest::Client,
    client: Client,
    refresh_token: String,
    /// Valid until the given moment.
    access: Mutex<Option<(String, Instant)>>,
    budget: SyncMutex<Budget>,
    /// When the next contact may be written.
    next_write: Mutex<Instant>,
}

/// An answer other than success.
#[derive(Debug)]
pub struct Failure {
    pub status: u16,
    pub error: Error,
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        failure.error
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self { status: 0, error }
    }
}

pub struct Request<'a> {
    method: Method,
    url: String,
    query: Vec<(&'a str, String)>,
    body: Option<(String, Vec<u8>)>,
    if_match: Option<&'a str>,
    once: bool,
}

impl<'a> Request<'a> {
    pub fn new(method: Method, url: String) -> Self {
        Self {
            method,
            url,
            query: Vec::new(),
            body: None,
            if_match: None,
            once: false,
        }
    }

    pub fn get(url: String) -> Self {
        Self::new(Method::GET, url)
    }

    pub fn query(mut self, name: &'a str, value: impl ToString) -> Self {
        self.query.push((name, value.to_string()));
        self
    }

    pub fn json(self, value: &Value) -> Self {
        self.body("application/json".into(), value.to_string().into_bytes())
    }

    pub fn body(mut self, kind: String, content: Vec<u8>) -> Self {
        self.body = Some((kind, content));
        self
    }

    pub fn if_match(mut self, etag: &'a str) -> Self {
        self.if_match = Some(etag).filter(|etag| !etag.is_empty());
        self
    }

    /// Never repeats the request when its outcome is unknown. Such an outcome is `Unconfirmed`.
    pub fn once(mut self) -> Self {
        self.once = true;
        self
    }
}

pub(super) fn http() -> reqwest::Client {
    let (config, _) = tls::client_config(None).expect("the settings are valid");
    reqwest::Client::builder()
        .tls_backend_preconfigured(config)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        // Shorter than the time between two syncs. After a sleep or in another network, a kept
        // connection is dead, and nobody says so.
        .pool_idle_timeout(Duration::from_secs(20))
        .tcp_keepalive(Duration::from_secs(15))
        .build()
        .expect("the settings are valid")
}

#[derive(Deserialize)]
pub(super) struct Tokens {
    pub access_token: String,
    pub expires_in: u64,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub id_token: String,
}

/// Asks for tokens. `form` has everything except the client.
pub(super) async fn tokens(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    client: &Client,
    form: &[(&str, &str)],
) -> Result<Tokens> {
    let mut fields = vec![
        ("client_id", client.id.as_str()),
        ("client_secret", client.secret.as_str()),
    ];
    fields.extend(form);
    let response = http
        .post(&endpoints.token)
        .form(&fields)
        .send()
        .await
        .map_err(offline)?;
    let status = response.status();
    let body = response.bytes().await.map_err(offline)?;
    if status.is_success() {
        return serde_json::from_slice(&body)
            .map_err(|_| Error::Provider("Google sent an unusable answer to the sign-in".into()));
    }
    if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::Provider("Google cannot sign in right now".into()));
    }
    let answer: Value = serde_json::from_slice(&body).unwrap_or_default();
    Err(Error::SignIn(match answer["error"].as_str() {
        Some("invalid_grant") => "the access has expired or was revoked. Sign in again".into(),
        Some("invalid_client" | "unauthorized_client" | "deleted_client") => {
            "Google does not know the imported client. Import its file again".into()
        }
        Some(other) => format!("Google answered “{other}”"),
        None => format!("Google answered with status {status}"),
    }))
}

impl Client {
    pub(super) fn id(&self) -> &str {
        &self.id
    }
}

fn offline(error: reqwest::Error) -> Error {
    // The original text names the full address, which does not belong into logs.
    let host = error.url().and_then(|url| url.host_str());
    let reason = if error.is_timeout() {
        "no answer in time"
    } else if error.is_connect() {
        "not reachable"
    } else {
        "the connection broke"
    };
    Error::Offline(format!("{} ({reason})", host.unwrap_or("Google")))
}

impl Api {
    pub fn new(endpoints: Endpoints, client: Client, refresh_token: String) -> Self {
        Self {
            endpoints,
            http: http(),
            client,
            refresh_token,
            access: Mutex::default(),
            budget: SyncMutex::default(),
            next_write: Mutex::new(Instant::now()),
        }
    }

    /// How long to wait until `units` can be spent.
    pub fn wait_for(&self, units: u32, allowance: Allowance) -> Duration {
        let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
        budget.wait(units, allowance as u32, Instant::now())
    }

    /// Waits until `units` can be spent, and counts them.
    pub async fn spend(&self, units: u32, allowance: Allowance) {
        loop {
            let wait = {
                let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
                let now = Instant::now();
                let wait = budget.wait(units, allowance as u32, now);
                if wait.is_zero() {
                    budget.0.push_back((now, units));
                    return;
                }
                wait
            };
            sleep(wait).await;
        }
    }

    /// Spreads changes of contacts, which Google wants one after another and not too many a minute.
    pub async fn pace(&self) {
        let mut next = self.next_write.lock().await;
        sleep_until(*next).await;
        *next = Instant::now() + WRITE_PAUSE;
    }

    async fn access_token(&self) -> Result<String> {
        let mut access = self.access.lock().await;
        if let Some((token, until)) = access.as_ref()
            && *until > Instant::now()
        {
            return Ok(token.clone());
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", self.refresh_token.as_str()),
        ];
        let mut pauses = LOST_PAUSES.iter();
        let tokens = loop {
            match tokens(&self.http, &self.endpoints, &self.client, &form).await {
                Err(error @ Error::Offline(_)) => match pauses.next() {
                    Some(pause) => sleep(*pause).await,
                    None => return Err(error),
                },
                answer => break answer?,
            }
        };
        let lifetime = Duration::from_secs(tokens.expires_in.saturating_sub(60));
        *access = Some((tokens.access_token.clone(), Instant::now() + lifetime));
        Ok(tokens.access_token)
    }

    async fn forget_token(&self, used: &str) {
        let mut access = self.access.lock().await;
        if access.as_ref().is_some_and(|(token, _)| token == used) {
            *access = None;
        }
    }

    /// Returns the answer, or `Null` when it is empty.
    pub async fn call(&self, request: Request<'_>) -> std::result::Result<Value, Failure> {
        let mut attempt = 0;
        let mut pauses = LOST_PAUSES.iter();
        let mut signed_in_anew = false;
        loop {
            let token = self.access_token().await?;
            let mut builder = self
                .http
                .request(request.method.clone(), &request.url)
                .bearer_auth(&token)
                .query(&request.query);
            if let Some((kind, content)) = &request.body {
                builder = builder
                    .header(header::CONTENT_TYPE, kind)
                    .body(content.clone());
            } else if request.method == Method::POST {
                builder = builder.header(header::CONTENT_LENGTH, 0);
            }
            if let Some(etag) = request.if_match {
                builder = builder.header(header::IF_MATCH, etag);
            }
            let response = match builder.send().await {
                Ok(response) => response,
                Err(error) if request.once && !error.is_connect() => {
                    return Err(Error::Unconfirmed.into());
                }
                Err(error) => match pauses.next() {
                    Some(pause) => {
                        sleep(*pause).await;
                        continue;
                    }
                    None => return Err(offline(error).into()),
                },
            };
            let status = response.status();
            let wait = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()?.parse::<u64>().ok());
            let body = match response.bytes().await {
                Ok(body) => body,
                // It has done what was asked, only the answer was lost on the way.
                Err(_) if request.once => return Err(Error::Unconfirmed.into()),
                Err(error) => match pauses.next() {
                    Some(pause) => {
                        sleep(*pause).await;
                        continue;
                    }
                    None => return Err(offline(error).into()),
                },
            };
            if status.is_success() {
                if body.is_empty() {
                    return Ok(Value::Null);
                }
                return serde_json::from_slice(&body)
                    .map_err(|_| Error::Provider("Google sent an unusable answer".into()).into());
            }
            if status == StatusCode::UNAUTHORIZED && !signed_in_anew {
                signed_in_anew = true;
                self.forget_token(&token).await;
                continue;
            }
            let answer: Value = serde_json::from_slice(&body).unwrap_or_default();
            let failure = failure(status, &answer);
            let busy = matches!(failure.error, Error::Provider(_)) && !is_disabled(&answer);
            if request.once && status.is_server_error() {
                return Err(Failure {
                    status: status.as_u16(),
                    error: Error::Unconfirmed,
                });
            }
            attempt += 1;
            let pause = wait.unwrap_or(1 << attempt.min(5));
            if !busy || attempt >= ATTEMPTS || pause > LONGEST_PAUSE {
                return Err(failure);
            }
            sleep(Duration::from_secs(pause)).await;
        }
    }
}

fn reasons(answer: &Value) -> Vec<&str> {
    let error = &answer["error"];
    [&error["errors"], &error["details"]]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|entry| entry["reason"].as_str())
        .collect()
}

pub fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

pub fn text(value: &Value) -> String {
    value.as_str().unwrap_or("").to_owned()
}

fn is_disabled(answer: &Value) -> bool {
    reasons(answer)
        .iter()
        .any(|reason| ["accessNotConfigured", "SERVICE_DISABLED"].contains(reason))
}

fn failure(status: StatusCode, answer: &Value) -> Failure {
    let message = answer["error"]["message"]
        .as_str()
        .map_or_else(|| format!("status {status}"), str::to_owned);
    let reasons = reasons(answer);
    let has = |wanted: &[&str]| reasons.iter().any(|reason| wanted.contains(reason));
    let error = match status.as_u16() {
        401 => Error::SignIn("Google no longer accepts the access. Sign in again".into()),
        403 if is_disabled(answer) => Error::Provider(
            "a Google API is switched off in your Google Cloud project. Enable Gmail API, Google \
             Calendar API, Google Tasks API and People API there"
                .into(),
        ),
        403 if has(&["insufficientPermissions", "ACCESS_TOKEN_SCOPE_INSUFFICIENT"]) => {
            Error::SignIn("a permission is missing. Sign in again and allow everything".into())
        }
        403 if has(&[
            "rateLimitExceeded",
            "userRateLimitExceeded",
            "RATE_LIMIT_EXCEEDED",
            "quotaExceeded",
            "dailyLimitExceeded",
        ]) =>
        {
            Error::Provider(message)
        }
        404 | 410 => Error::NotFound,
        408 | 429 | 500.. => Error::Provider(message),
        _ => Error::Refused(message),
    };
    Failure {
        status: status.as_u16(),
        error,
    }
}

/// An identifier as a part of an address.
pub(super) fn escaped(id: &str) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            text.push(char::from(byte));
        } else {
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_frees_up_after_a_minute() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut budget = Budget::default();
        assert_eq!(budget.wait(600, 1000, start), Duration::ZERO);
        budget.0.push_back((at(0), 600));
        budget.0.push_back((at(10), 300));
        assert_eq!(budget.wait(100, 1000, at(20)), Duration::ZERO);
        assert_eq!(budget.wait(600, 1000, at(20)), Duration::from_secs(40));
        assert_eq!(budget.wait(900, 1000, at(20)), Duration::from_secs(50));
        assert_eq!(budget.wait(600, 1000, at(60)), Duration::ZERO);
    }
}
