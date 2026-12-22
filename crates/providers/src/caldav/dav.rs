//! Requests to a CalDAV (RFC 4791) or CardDAV (RFC 6352) server and the search for its
//! collections.

use std::{sync::Arc, time::Duration};

use almanacc_core::{Error, Result, model::MailSettings};
use reqwest::{Method, Url, header};
use roxmltree::{Document, Node};
use tokio::{sync::OnceCell, time::sleep};

use super::ics::Component;
use crate::tls::{Verifier, client_config};

const DAV: &str = "DAV:";
const SPACES: &str = r#"xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:S="http://calendarserver.org/ns/" xmlns:A="http://apple.com/ns/ical/" xmlns:V="urn:ietf:params:xml:ns:carddav""#;
/// How many files to ask for at once.
const AT_ONCE: usize = 100;

pub struct Dav {
    http: reqwest::Client,
    verifier: Arc<Verifier>,
    base: Url,
    login: String,
    password: String,
    home: OnceCell<Home>,
    books: OnceCell<Home>,
}

/// What a server can have, each in a place of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    Calendars,
    Books,
}

/// The kind of the files in address books.
pub const CARD: &str = "VCARD";

/// Where the calendars or address books are.
#[derive(Debug, Clone)]
struct Home {
    url: Url,
    /// The address is that of one collection.
    is_single: bool,
}

pub struct Answer {
    pub status: u16,
    pub etag: String,
    pub body: String,
}

impl Answer {
    pub fn is_missing(&self) -> bool {
        matches!(self.status, 404 | 410)
    }

    /// Makes everything but success an error.
    pub fn done(self) -> Result<Self> {
        match self.status {
            200..300 => Ok(self),
            404 | 410 => Err(Error::NotFound),
            status => Err(refused(status)),
        }
    }
}

fn refused(status: u16) -> Error {
    Error::Refused(match status {
        403 => "this is not allowed".into(),
        405 | 501 => "the server cannot do that".into(),
        413 => "this is too large".into(),
        status => format!("status {status}"),
    })
}

/// A calendar, a task list, or both, or an address book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub path: String,
    pub name: String,
    pub color: Option<String>,
    pub read_only: bool,
    pub events: bool,
    pub tasks: bool,
    /// Different after each change.
    pub version: Option<String>,
}

/// A file with events, tasks or a contact.
pub struct Resource {
    pub id: String,
    pub etag: String,
    pub content: Component,
}

/// What is different in a collection.
pub struct Changes {
    pub found: Vec<Resource>,
    /// The files that are not there any more, or cannot be read.
    pub gone: Vec<String>,
    /// `found` is everything there is.
    pub complete: bool,
    pub version: Option<String>,
}

/// What the server says about one address.
#[derive(Default)]
struct Entry {
    path: String,
    is_gone: bool,
    is_calendar: bool,
    is_book: bool,
    is_collection: bool,
    name: String,
    color: String,
    etag: String,
    data: Option<String>,
    token: String,
    tag: String,
    components: Option<Vec<String>>,
    rights: Option<Vec<String>>,
    principal: Option<String>,
    home: Option<String>,
    books: Option<String>,
}

impl Entry {
    fn read(response: Node<'_, '_>) -> Self {
        let text = |node: Node<'_, '_>| node.text().unwrap_or("").trim().to_owned();
        let status = |node: Node<'_, '_>| {
            let line = child(node, "status")?.text()?;
            line.split_whitespace().nth(1)?.parse::<u16>().ok()
        };
        let href = |node| Some(text(child(node, "href")?)).filter(|href| !href.is_empty());
        let mut entry = Self {
            path: href(response).unwrap_or_default(),
            is_gone: matches!(status(response), Some(404 | 410)),
            ..Self::default()
        };
        let parts = response
            .children()
            .filter(|node| node.has_tag_name((DAV, "propstat")))
            .filter(|part| status(*part).is_none_or(|status| (200..300).contains(&status)));
        for property in parts
            .filter_map(|part| child(part, "prop"))
            .flat_map(|properties| properties.children())
            .filter(Node::is_element)
        {
            let names = || {
                let inner = property.descendants().filter(Node::is_element);
                inner.map(|node| node.tag_name().name().to_owned())
            };
            match property.tag_name().name() {
                "resourcetype" => {
                    entry.is_calendar = names().any(|name| name == "calendar");
                    entry.is_book = names().any(|name| name == "addressbook");
                    entry.is_collection = names().any(|name| name == "collection");
                }
                "displayname" => entry.name = text(property),
                "calendar-color" => entry.color = text(property),
                "getetag" => entry.etag = text(property),
                "calendar-data" | "address-data" => entry.data = property.text().map(str::to_owned),
                "sync-token" => entry.token = text(property),
                "getctag" => entry.tag = text(property),
                "current-user-principal" => entry.principal = href(property),
                "calendar-home-set" => entry.home = href(property),
                "addressbook-home-set" => entry.books = href(property),
                "current-user-privilege-set" => entry.rights = Some(names().collect()),
                "supported-calendar-component-set" => {
                    let components = property
                        .children()
                        .filter_map(|node| node.attribute("name"));
                    entry.components = Some(components.map(str::to_uppercase).collect());
                }
                _ => {}
            }
        }
        entry
    }
}

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children()
        .find(|child| child.has_tag_name((DAV, name)))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The name of a file without the usual ending. Files with another one begin with a slash.
fn id_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".ics")
        .map_or_else(|| format!("/{name}"), str::to_owned)
}

pub fn path_of(collection: &str, id: &str) -> String {
    match id.strip_prefix('/') {
        Some(name) => format!("{collection}{name}"),
        None => format!("{collection}{id}.ics"),
    }
}

impl Dav {
    pub fn new(settings: &MailSettings, password: String) -> Result<Self> {
        let address = settings.url.trim();
        let address = if address.contains("://") {
            address.to_owned()
        } else {
            format!("https://{address}")
        };
        let base = Url::parse(&address)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
            .ok_or(Error::Invalid("the address of the server is not valid"))?;
        let failed = |_| Error::Invalid("no secure connection is possible");
        let (config, verifier) =
            client_config(settings.incoming.certificate.clone()).map_err(failed)?;
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(config)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| Error::Invalid("no secure connection is possible"))?;
        Ok(Self {
            http,
            verifier,
            base,
            login: settings.login.clone(),
            password,
            home: OnceCell::new(),
            books: OnceCell::new(),
        })
    }

    fn url(&self, from: &Url, href: &str) -> Result<Url> {
        let mut url = from
            .join(href)
            .map_err(|_| Error::Provider("the server sent an unusable address".into()))?;
        // The password goes to no other server. Behind a proxy, a server may not know its own
        // scheme and port.
        if url.host() != self.base.host() {
            return Err(Error::Provider(
                "the server points to another server".into(),
            ));
        }
        let _ = url.set_scheme(self.base.scheme());
        let _ = url.set_port(self.base.port());
        Ok(url)
    }

    async fn send(
        &self,
        method: &str,
        url: &Url,
        headers: &[(&str, &str)],
        body: String,
    ) -> Result<Answer> {
        let method = Method::from_bytes(method.as_bytes()).expect("a method of this file");
        let mut url = url.clone();
        for _ in 0..5 {
            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .basic_auth(&self.login, Some(&self.password));
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            if !body.is_empty() {
                request = request.body(body.clone());
            }
            let host = url.host_str().unwrap_or_default().to_owned();
            let response = match request.send().await {
                Ok(response) => response,
                Err(_) => {
                    let port = url.port_or_known_default().unwrap_or_default();
                    return Err(match self.verifier.refused() {
                        Some(fingerprint) => Error::Certificate {
                            host: format!("{host}:{port}"),
                            fingerprint,
                        },
                        None => Error::Offline(host),
                    });
                }
            };
            let status = response.status().as_u16();
            let header = |name| {
                let value = response.headers().get(name)?.to_str().ok()?;
                Some(value.to_owned())
            };
            if let (301 | 302 | 307 | 308, Some(target)) = (status, header(header::LOCATION)) {
                url = self.url(&url, &target)?;
                continue;
            }
            let etag = header(header::ETAG).unwrap_or_default();
            let body = response.text().await.map_err(|_| Error::Offline(host))?;
            return match status {
                401 => Err(Error::SignIn("check the login and the password".into())),
                408 | 429 | 500.. if status != 501 => {
                    Err(Error::Provider(format!("the server answers {status}")))
                }
                _ => Ok(Answer { status, etag, body }),
            };
        }
        Err(Error::Provider("the server redirects in a circle".into()))
    }

    /// Sends XML and reads what the server says about each address, and the new version.
    async fn ask(
        &self,
        method: &str,
        url: &Url,
        depth: &str,
        body: String,
    ) -> Result<(Vec<Entry>, String)> {
        let headers = [
            ("Depth", depth),
            ("Content-Type", "application/xml; charset=utf-8"),
        ];
        let mut answer = self.send(method, url, &headers, body.clone()).await;
        if matches!(answer, Err(Error::Provider(_))) {
            // Radicale stumbles when a collection comes or goes while it reads them.
            sleep(Duration::from_millis(500)).await;
            answer = self.send(method, url, &headers, body).await;
        }
        let answer = answer?.done()?;
        let unusable = || Error::Provider("the server sent an unusable answer".into());
        if answer.status != 207 {
            return Err(Error::Refused(
                "this is not a CalDAV or CardDAV server".into(),
            ));
        }
        let document = Document::parse(&answer.body).map_err(|_| unusable())?;
        let root = document.root_element();
        let mut entries: Vec<_> = root
            .children()
            .filter(|node| node.has_tag_name((DAV, "response")))
            .map(Entry::read)
            .collect();
        for entry in &mut entries {
            entry.path = self.url(url, &entry.path)?.path().to_owned();
        }
        let token = child(root, "sync-token").and_then(|token| token.text());
        Ok((entries, token.unwrap_or("").trim().to_owned()))
    }

    async fn list(&self, url: &Url, depth: &str) -> Result<Vec<Entry>> {
        let body = format!(
            "<D:propfind {SPACES}><D:prop><D:resourcetype/><D:displayname/>\
             <D:current-user-principal/><D:current-user-privilege-set/><D:sync-token/>\
             <C:calendar-home-set/><V:addressbook-home-set/><C:supported-calendar-component-set/><S:getctag/>\
             <A:calendar-color/></D:prop></D:propfind>"
        );
        Ok(self.ask("PROPFIND", url, depth, body).await?.0)
    }

    async fn home(&self) -> Result<&Home> {
        let find = || self.find_home(Service::Calendars);
        self.home.get_or_try_init(find).await
    }

    /// `NotFound` if the server has no contacts for this user.
    async fn book_home(&self) -> Result<&Home> {
        let find = || self.find_home(Service::Books);
        self.books.get_or_try_init(find).await
    }

    async fn find_home(&self, service: Service) -> Result<Home> {
        let home = |url: Url, is_single| Ok(Home { url, is_single });
        let is_wanted = |entry: &Entry| match service {
            Service::Calendars => entry.is_calendar,
            Service::Books => entry.is_book,
        };
        let home_of = |entry: &Entry| match service {
            Service::Calendars => entry.home.clone(),
            Service::Books => entry.books.clone(),
        };
        let well_known = match service {
            Service::Calendars => "/.well-known/caldav",
            Service::Books => "/.well-known/carddav",
        };
        let mut trouble = None;
        for start in [self.base.clone(), self.url(&self.base, well_known)?] {
            let entries = match self.list(&start, "0").await {
                Ok(entries) => entries,
                Err(Error::Refused(_) | Error::NotFound) => continue,
                Err(error @ Error::Provider(_)) => {
                    trouble = Some(error);
                    continue;
                }
                Err(error) => return Err(error),
            };
            let Some(entry) = entries.into_iter().next() else {
                continue;
            };
            let here = self.url(&start, &entry.path)?;
            if is_wanted(&entry) {
                return home(here, true);
            }
            if let Some(found) = home_of(&entry) {
                return home(self.url(&here, &found)?, false);
            }
            if let Some(principal) = &entry.principal {
                let principal = self.url(&here, principal)?;
                let entries = self.list(&principal, "0").await?;
                if let Some(found) = entries.first().and_then(home_of) {
                    return home(self.url(&principal, &found)?, false);
                }
            }
            if entry.is_collection
                && let Ok(entries) = self.list(&here, "1").await
                && entries.iter().any(is_wanted)
            {
                return home(here, false);
            }
        }
        match (service, trouble) {
            // The server may have contacts after all, so none may be thought to be gone.
            (Service::Books, Some(trouble)) => Err(trouble),
            (Service::Books, None) => Err(Error::NotFound),
            (Service::Calendars, _) => {
                Err(Error::Invalid("no calendars were found at this address"))
            }
        }
    }

    pub async fn collections(&self) -> Result<Vec<Collection>> {
        let home = self.home().await?;
        let depth = if home.is_single { "0" } else { "1" };
        let entries = self.list(&home.url, depth).await?;
        let calendars = entries.into_iter().filter(|entry| entry.is_calendar);
        Ok(calendars.map(collection).collect())
    }

    /// The address books. `NotFound` if the server has none for this user.
    pub async fn books(&self) -> Result<Vec<Collection>> {
        let home = self.book_home().await?;
        let depth = if home.is_single { "0" } else { "1" };
        let entries = self.list(&home.url, depth).await?;
        let books = entries.into_iter().filter(|entry| entry.is_book);
        Ok(books.map(collection).collect())
    }

    pub async fn create_book(&self, name: &str) -> Result<String> {
        let home = match self.book_home().await {
            Err(Error::NotFound) => Err(Error::Refused("this server has no contacts".into())),
            home => home,
        }?;
        if home.is_single {
            return Err(Error::Invalid(
                "this account has the address of a single list. Enter the address of the server \
                 to have several",
            ));
        }
        let folder = home.url.path().trim_end_matches('/');
        let path = format!("{folder}/{}/", almanacc_core::random_id());
        let body = format!(
            "<D:mkcol {SPACES}><D:set><D:prop><D:resourcetype><D:collection/><V:addressbook/>\
             </D:resourcetype><D:displayname>{}</D:displayname></D:prop></D:set></D:mkcol>",
            escaped(name)
        );
        self.xml("MKCOL", &path, body).await?.done()?;
        Ok(path)
    }

    /// Creates a calendar for events or a list for tasks.
    pub async fn create(&self, name: &str, color: Option<&str>, kind: &str) -> Result<String> {
        let home = self.home().await?;
        if home.is_single {
            return Err(Error::Invalid(
                "this account has the address of a single calendar. Enter the address of the \
                 server to have several",
            ));
        }
        let folder = home.url.path().trim_end_matches('/');
        let path = format!("{folder}/{}/", almanacc_core::random_id());
        let color = color.map_or_else(String::new, |color| {
            format!("<A:calendar-color>{}</A:calendar-color>", escaped(color))
        });
        let body = format!(
            "<C:mkcalendar {SPACES}><D:set><D:prop><D:displayname>{}</D:displayname>{color}\
             <C:supported-calendar-component-set><C:comp name=\"{kind}\"/>\
             </C:supported-calendar-component-set></D:prop></D:set></C:mkcalendar>",
            escaped(name)
        );
        self.xml("MKCALENDAR", &path, body).await?.done()?;
        Ok(path)
    }

    async fn xml(&self, method: &str, path: &str, body: String) -> Result<Answer> {
        let headers = [("Content-Type", "application/xml; charset=utf-8")];
        let url = self.url(&self.base, path)?;
        self.send(method, &url, &headers, body).await
    }

    pub async fn rename(&self, path: &str, name: &str) -> Result<()> {
        let body = format!(
            "<D:propertyupdate {SPACES}><D:set><D:prop><D:displayname>{}</D:displayname>\
             </D:prop></D:set></D:propertyupdate>",
            escaped(name)
        );
        let answer = self.xml("PROPPATCH", path, body).await?.done()?;
        // The answer succeeds even if the change did not.
        let failed = Document::parse(&answer.body).ok().and_then(|document| {
            let lines = document
                .descendants()
                .filter(|node| node.has_tag_name((DAV, "status")));
            lines
                .filter_map(|line| line.text()?.split_whitespace().nth(1)?.parse::<u16>().ok())
                .find(|status| !(200..300).contains(status))
        });
        failed.map_or(Ok(()), |status| Err(refused(status)))
    }

    /// Deletes a file or a whole collection. False if somebody has changed it meanwhile.
    pub async fn delete(&self, path: &str, etag: &str) -> Result<bool> {
        let url = self.url(&self.base, path)?;
        let headers = [("If-Match", etag)];
        let headers = if etag.is_empty() { &[][..] } else { &headers };
        let answer = self.send("DELETE", &url, headers, String::new()).await?;
        if answer.status == 412 {
            return Ok(false);
        }
        if !answer.is_missing() {
            answer.done()?;
        }
        Ok(true)
    }

    pub async fn get(&self, path: &str) -> Result<Option<(String, Component)>> {
        let url = self.url(&self.base, path)?;
        let answer = self.send("GET", &url, &[], String::new()).await?;
        if answer.is_missing() {
            return Ok(None);
        }
        let answer = answer.done()?;
        let content = Component::parse(&answer.body)
            .ok_or_else(|| Error::Refused("the file on the server cannot be read".into()))?;
        Ok(Some((answer.etag, content)))
    }

    /// Writes a file, a new one if there is no `etag`. False if somebody was faster.
    pub async fn put(&self, path: &str, etag: Option<&str>, content: &Component) -> Result<bool> {
        let url = self.url(&self.base, path)?;
        let kind = if content.name == CARD {
            "text/vcard; charset=utf-8"
        } else {
            "text/calendar; charset=utf-8"
        };
        let mut headers = vec![("Content-Type", kind)];
        match etag {
            Some("") => {}
            Some(etag) => headers.push(("If-Match", etag)),
            None => headers.push(("If-None-Match", "*")),
        }
        let answer = self.send("PUT", &url, &headers, content.write()).await?;
        if answer.status == 412 {
            return Ok(false);
        }
        answer.done()?;
        Ok(true)
    }

    /// What has changed since the version `known`, or everything.
    pub async fn changes(
        &self,
        collection: &Collection,
        known: Option<&str>,
        kind: &str,
    ) -> Result<Changes> {
        let url = self.url(&self.base, &collection.path)?;
        if let Some(token) = known.and_then(|known| known.strip_prefix("token:")) {
            match self.changes_since(&url, token, kind).await {
                Ok(Some(changes)) => return Ok(changes),
                // The version is too old, or the server cannot do that.
                Ok(None) | Err(Error::Refused(_) | Error::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        let (found, gone) = self.query(&url, kind).await?;
        Ok(Changes {
            found,
            gone,
            complete: true,
            version: collection.version.clone(),
        })
    }

    /// All files of one kind, whether anything has changed or not.
    pub async fn everything(&self, collection: &str, kind: &str) -> Result<Vec<Resource>> {
        let url = self.url(&self.base, collection)?;
        Ok(self.query(&url, kind).await?.0)
    }

    async fn query(&self, url: &Url, kind: &str) -> Result<(Vec<Resource>, Vec<String>)> {
        if kind == CARD {
            let body = format!(
                "<V:addressbook-query {SPACES}><D:prop><D:getetag/><V:address-data/></D:prop>\
                 <V:filter/></V:addressbook-query>"
            );
            let (entries, _) = self.ask("REPORT", url, "1", body).await?;
            return Ok(resources(entries));
        }
        let body = format!(
            "<C:calendar-query {SPACES}><D:prop><D:getetag/><C:calendar-data/></D:prop>\
             <C:filter><C:comp-filter name=\"VCALENDAR\"><C:comp-filter name=\"{kind}\"/>\
             </C:comp-filter></C:filter></C:calendar-query>"
        );
        let (entries, _) = self.ask("REPORT", url, "1", body).await?;
        Ok(resources(entries))
    }

    async fn changes_since(&self, url: &Url, token: &str, kind: &str) -> Result<Option<Changes>> {
        let body = format!(
            "<D:sync-collection {SPACES}><D:sync-token>{}</D:sync-token>\
             <D:sync-level>1</D:sync-level><D:prop><D:getetag/></D:prop></D:sync-collection>",
            escaped(token)
        );
        let (entries, token) = self.ask("REPORT", url, "0", body).await?;
        // Without a new version, or with more to come, this is no use.
        if token.is_empty() || entries.iter().any(|entry| entry.path == url.path()) {
            return Ok(None);
        }
        let (gone, changed): (Vec<_>, Vec<_>) =
            entries.into_iter().partition(|entry| entry.is_gone);
        let mut changes = Changes {
            found: Vec::new(),
            gone: gone.iter().map(|entry| id_of(&entry.path)).collect(),
            complete: false,
            version: Some(format!("token:{token}")),
        };
        for part in changed.chunks(AT_ONCE) {
            let paths: String = part
                .iter()
                .map(|entry| format!("<D:href>{}</D:href>", escaped(&entry.path)))
                .collect();
            let (report, data) = if kind == CARD {
                ("V:addressbook-multiget", "V:address-data")
            } else {
                ("C:calendar-multiget", "C:calendar-data")
            };
            let body = format!(
                "<{report} {SPACES}><D:prop><D:getetag/><{data}/></D:prop>{paths}</{report}>"
            );
            let (entries, _) = self.ask("REPORT", url, "1", body).await?;
            let (found, gone) = resources(entries);
            changes.found.extend(found);
            changes.gone.extend(gone);
        }
        Ok(Some(changes))
    }
}

fn resources(entries: Vec<Entry>) -> (Vec<Resource>, Vec<String>) {
    let mut found = Vec::new();
    let mut gone = Vec::new();
    for entry in entries {
        let id = id_of(&entry.path);
        match entry.data.as_deref().and_then(Component::parse) {
            Some(content) => found.push(Resource {
                id,
                etag: entry.etag,
                content,
            }),
            None => gone.push(id),
        }
    }
    (found, gone)
}

fn collection(entry: Entry) -> Collection {
    let holds = |kind: &str| {
        let components = entry.components.as_ref();
        components.is_none_or(|components| components.iter().any(|component| component == kind))
    };
    let may_write = |rights: &Vec<String>| {
        let writing = ["all", "write", "write-content"];
        rights.iter().any(|right| writing.contains(&right.as_str()))
    };
    let version = if entry.token.is_empty() {
        Some(entry.tag.clone())
            .filter(|tag| !tag.is_empty())
            .map(|tag| format!("tag:{tag}"))
    } else {
        Some(format!("token:{}", entry.token))
    };
    let color = entry.color.get(..7).filter(|color| {
        color.starts_with('#') && color[1..].bytes().all(|digit| digit.is_ascii_hexdigit())
    });
    let folder = entry.path.trim_end_matches('/').rsplit('/').next();
    Collection {
        events: holds("VEVENT"),
        tasks: holds("VTODO"),
        read_only: entry
            .rights
            .as_ref()
            .is_some_and(|rights| !may_write(rights)),
        color: color.map(str::to_lowercase),
        version,
        name: if entry.name.is_empty() {
            folder.unwrap_or_default().to_owned()
        } else {
            entry.name.clone()
        },
        path: entry.path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_and_the_password_stays_with_its_server() {
        let text = r##"<multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:A="http://apple.com/ns/ical/">
          <response><href>/me/home/</href>
            <propstat><prop><resourcetype><C:calendar/><collection/></resourcetype>
              <displayname>Home &amp; garden</displayname><A:calendar-color>#FF0000ff</A:calendar-color>
              <C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set>
              <current-user-privilege-set><privilege><read/></privilege></current-user-privilege-set>
              <sync-token>http://x/1</sync-token></prop><status>HTTP/1.1 200 OK</status></propstat>
            <propstat><prop><getetag/></prop><status>HTTP/1.1 404 Not Found</status></propstat>
          </response></multistatus>"##;
        let document = Document::parse(text).unwrap();
        let entry = Entry::read(child(document.root_element(), "response").unwrap());
        let expected = Collection {
            path: "/me/home/".into(),
            name: "Home & garden".into(),
            color: Some("#ff0000".into()),
            read_only: true,
            events: false,
            tasks: true,
            version: Some("token:http://x/1".into()),
        };
        assert_eq!(collection(entry), expected);

        let settings = MailSettings {
            url: "dav.example.com:8443/sub/".into(),
            ..MailSettings::default()
        };
        let dav = Dav::new(&settings, String::new()).unwrap();
        let url = |href| dav.url(&dav.base, href).map(String::from);
        let moved = url("http://dav.example.com/me/").unwrap();
        assert_eq!(moved, "https://dav.example.com:8443/me/");
        assert!(url("https://other.example.com/me/").is_err());
        assert_eq!(path_of("/me/", &id_of("/me/a.ics")), "/me/a.ics");
        assert_eq!(path_of("/me/", &id_of("/me/a")), "/me/a");
    }
}
