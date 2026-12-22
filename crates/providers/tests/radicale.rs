//! Ordinary use of calendars and tasks with a real Radicale.
//!
//! Needs Radicale: `ALMANACC_RADICALE=/path/to/radicale cargo test -p almanacc-providers`. Without
//! the variable, these tests do nothing.

#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use almanacc_core::{
    Error,
    model::{CollectionChange, Event, EventTime, MailSettings, Task},
    storage::Database,
    sync::now,
};
use almanacc_providers::{
    hub::{AccountInput, Hub},
    profile::{Profile, Store},
    secrets::MemorySecrets,
};
use reqwest::{Client, Method, StatusCode};
use support::{Network, PASSWORD, Radicale};
use tokio::time::sleep;

/// The user's other calendar app, connected directly to the server.
struct Other {
    http: Client,
    base: String,
}

impl Other {
    fn new(server: &Radicale) -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        Self {
            http: Client::new(),
            base: format!("http://127.0.0.1:{}", server.port),
        }
    }

    async fn send(&self, method: &str, path: &str, body: &str) -> (StatusCode, String) {
        let method = Method::from_bytes(method.as_bytes()).unwrap();
        let answer = self
            .http
            .request(method, format!("{}{path}", self.base))
            .basic_auth("me", Some(PASSWORD))
            .header("Depth", "1")
            .body(body.to_owned())
            .send()
            .await
            .unwrap();
        (answer.status(), answer.text().await.unwrap())
    }

    async fn put(&self, path: &str, content: &str) {
        let content = content.replace('\n', "\r\n");
        let body = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{content}END:VCALENDAR\r\n");
        let (status, text) = self.send("PUT", path, &body).await;
        assert!(status.is_success(), "{status} {text}");
    }

    /// Everything in a collection, with lines unfolded.
    async fn all(&self, path: &str) -> String {
        let (_, text) = self.send("GET", path, "").await;
        text.replace("\r\n ", "")
    }
}

struct App {
    hub: Hub,
    store: Arc<Store>,
    account: i64,
    _directory: tempfile::TempDir,
}

fn input(network: &Network) -> AccountInput {
    AccountInput {
        id: None,
        kind: "caldav".into(),
        label: String::new(),
        name: String::new(),
        address: String::new(),
        color: "#000000".into(),
        notify: true,
        settings: MailSettings {
            url: format!("localhost:{}", network.imap),
            login: "me".into(),
            ..MailSettings::default()
        },
        password: Some("wrong".into()),
    }
}

impl App {
    /// Adds an account the way a user with a self-signed server does it.
    async fn start(network: &Network) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let profile = Arc::new(Profile::open(directory.path()).unwrap());
        let hub = Hub::new(
            Arc::clone(&profile),
            Arc::new(MemorySecrets::default()),
            Arc::new(|_| {}),
        );
        let mut input = input(network);
        match hub.save_account(input.clone()).await {
            Err(Error::Certificate { fingerprint, .. }) => {
                input.settings.incoming.certificate = Some(fingerprint);
            }
            other => panic!("{other:?}"),
        }
        let wrong = hub.save_account(input.clone()).await;
        assert!(matches!(wrong, Err(Error::SignIn(_))), "{wrong:?}");
        input.password = Some(PASSWORD.into());
        let account = hub.save_account(input.clone()).await.unwrap();
        assert!(hub.save_account(input).await.is_err());
        let store = Arc::clone(profile.active().unwrap());
        Self {
            hub,
            store,
            account,
            _directory: directory,
        }
    }

    fn database(&self) -> &Database {
        &self.store.database
    }

    async fn sync(&self) {
        self.hub.sync_now(true).await;
        let accounts = self.database().accounts().unwrap();
        assert_eq!(accounts[0].problem, None);
    }

    fn calendar(&self, name: &str) -> i64 {
        let calendars = self.database().calendars().unwrap();
        calendars.iter().find(|c| c.name == name).unwrap().id
    }

    fn list(&self, name: &str) -> i64 {
        let lists = self.database().task_lists().unwrap();
        lists.iter().find(|list| list.name == name).unwrap().id
    }

    fn events(&self) -> Vec<Event> {
        let always = (0, i64::MAX);
        let days = ("0000-01-01", "9999-12-31");
        let mut events = self.database().events(always, days).unwrap();
        events.sort_by_key(|event| format!("{:?}", event.time));
        events
    }

    fn event(&self, title: &str) -> Event {
        let mut events = self.events().into_iter();
        events.find(|event| event.title == title).unwrap()
    }

    fn task(&self, title: &str) -> Task {
        let mut tasks = self.database().tasks().unwrap().into_iter();
        tasks.find(|task| task.title == title).unwrap()
    }

    async fn save(&self, event: &Event) {
        self.database().save_event(event, now()).unwrap();
        self.pushed().await;
    }

    async fn save_task(&self, task: &Task) {
        self.database().save_task(task, now()).unwrap();
        self.pushed().await;
    }

    /// Waits until the server has all changes.
    async fn pushed(&self) {
        self.hub.push();
        for _ in 0..200 {
            let events = self.database().next_event_change_at(self.account).unwrap();
            let tasks = self.database().next_task_change_at(self.account).unwrap();
            if events.is_none() && tasks.is_none() {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("the changes were not sent");
    }

    fn notices(&self) -> Vec<String> {
        let notices = self.database().take_notices().unwrap();
        notices.into_iter().map(|notice| notice.text).collect()
    }
}

fn day(offset: i64) -> chrono::NaiveDate {
    (chrono::Utc::now() + chrono::TimeDelta::days(offset)).date_naive()
}

fn create(name: &str) -> CollectionChange {
    CollectionChange::Create {
        name: name.into(),
        color: Some("#d93025".into()),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn calendars_and_lists_are_managed() {
    let Some(server) = Radicale::start().await else {
        return;
    };
    let network = Network::start(server.port).await;
    let other = Other::new(&server);
    let app = App::start(&network).await;
    app.sync().await;
    assert!(app.database().calendars().unwrap().is_empty());
    let account = &app.database().accounts().unwrap()[0];
    assert_eq!(account.address, format!("me@localhost:{}", network.imap));
    assert_eq!(
        (account.mail, account.calendar, account.tasks),
        (None, Some(true), Some(true))
    );

    let calendars = |change| app.hub.change_calendar(app.account, change);
    let lists = |change| app.hub.change_task_list(app.account, change);
    calendars(create("Family & <friends>")).await.unwrap();
    lists(create("Shopping")).await.unwrap();
    assert!(lists(create(" ")).await.is_err());
    app.sync().await;
    let names = || {
        let calendars = app.database().calendars().unwrap();
        let lists = app.database().task_lists().unwrap();
        (
            calendars.into_iter().map(|c| c.name).collect::<Vec<_>>(),
            lists.into_iter().map(|l| l.name).collect::<Vec<_>>(),
        )
    };
    // Neither is also the other.
    assert_eq!(
        names(),
        (vec!["Family & <friends>".into()], vec!["Shopping".into()])
    );
    let calendar = &app.database().calendars().unwrap()[0];
    assert_eq!(
        (calendar.color.as_str(), calendar.own_color),
        ("#d93025", false)
    );

    let id = calendar.id;
    let name = "Family".to_owned();
    calendars(CollectionChange::Rename { id, name })
        .await
        .unwrap();
    let id = app.list("Shopping");
    let name = "Food".to_owned();
    lists(CollectionChange::Rename { id, name }).await.unwrap();
    app.sync().await;
    assert_eq!(names(), (vec!["Family".into()], vec!["Food".into()]));

    // Another app makes something that is both.
    let both = r#"<C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:set><D:prop>
        <D:displayname>Both</D:displayname></D:prop></D:set></C:mkcalendar>"#;
    other.send("MKCALENDAR", "/me/both/", both).await;
    app.sync().await;
    assert_eq!(names().0.len() + names().1.len(), 4);

    for name in ["Both", "Family"] {
        let id = app.calendar(name);
        calendars(CollectionChange::Delete { id }).await.unwrap();
    }
    app.sync().await;
    assert_eq!(names(), (vec![], vec!["Food".into()]));

    network.set_online(false);
    assert!(lists(create("Offline")).await.is_err());
    assert_eq!(names().1.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn events_go_both_ways_without_losses() {
    let Some(server) = Radicale::start().await else {
        return;
    };
    let network = Network::start(server.port).await;
    let other = Other::new(&server);
    other.send("MKCALENDAR", "/me/a/", "").await;
    other.send("MKCALENDAR", "/me/b/", "").await;
    let first = day(1).format("%Y%m%d");
    let lunch = format!(
        "BEGIN:VEVENT\nUID:lunch\nSUMMARY:Lunch\nX-MINE:yes\nCATEGORIES:FOOD\n\
         DTSTART;TZID=Europe/Berlin:{first}T120000\nDTEND;TZID=Europe/Berlin:{first}T130000\n\
         END:VEVENT\n"
    );
    other.put("/me/a/Lunch%20time.ics", &lunch).await;
    let water = format!(
        "BEGIN:VEVENT\nUID:water\nSUMMARY:Water\nDTSTART;VALUE=DATE:{first}\n\
         RRULE:FREQ=DAILY;COUNT=4\nEND:VEVENT\n"
    );
    other.put("/me/a/water.ics", &water).await;

    let app = App::start(&network).await;
    app.sync().await;
    assert_eq!(app.events().len(), 5);

    // The file has the series as such, and nothing is lost.
    let file = app
        .hub
        .export_calendar(app.event("Lunch").calendar_id)
        .await
        .unwrap();
    assert!(file.name.ends_with(".ics"));
    let file = String::from_utf8(file.content).unwrap();
    for (line, count) in [
        ("BEGIN:VCALENDAR", 1),
        ("BEGIN:VEVENT", 2),
        ("RRULE:FREQ=DAILY;COUNT=4", 1),
        ("X-MINE:yes", 1),
        ("BEGIN:VTIMEZONE", 1),
    ] {
        assert_eq!(file.matches(line).count(), count, "{line}\n{file}");
    }

    // Only what was changed is different on the server.
    let mut event = app.event("Lunch");
    event.title = "Late lunch".into();
    event.reminder_minutes = Some(10);
    app.save(&event).await;
    let there = other.all("/me/a/").await;
    for line in [
        "X-MINE:yes",
        "CATEGORIES:FOOD",
        "SUMMARY:Late lunch",
        "TRIGGER:-PT10M",
        &format!("DTSTART;TZID=Europe/Berlin:{first}T120000"),
    ] {
        assert!(there.contains(line), "{line}\n{there}");
    }

    // One of a series is changed, another one is deleted.
    let series = |app: &App| -> Vec<Event> {
        let mut events = app.events();
        events.retain(|event| event.title.starts_with("Water"));
        events
    };
    let mut second = series(&app)[1].clone();
    second.title = "Water twice".into();
    app.save(&second).await;
    let third = series(&app)[2].id.unwrap();
    app.database().delete_event(third, now() - 60).unwrap();
    app.pushed().await;
    app.sync().await;
    let titles: Vec<_> = series(&app).into_iter().map(|event| event.title).collect();
    assert_eq!(titles, ["Water", "Water twice", "Water"]);
    let there = other.all("/me/a/").await;
    assert_eq!(there.matches("RECURRENCE-ID").count(), 1);
    assert_eq!(there.matches("EXDATE").count(), 1);

    // A new event, which then moves to the other calendar.
    let new = Event {
        id: None,
        calendar_id: app.event("Late lunch").calendar_id,
        title: "Zahnarzt; 10 Uhr".into(),
        time: EventTime::Timed {
            starts_at: now() + 7200,
            ends_at: now() + 10800,
        },
        location: "Mitte, Berlin".into(),
        description: "Zeile 1\nZeile 2".into(),
        guests: "Ben <ben@example.com>".into(),
        reminder_minutes: None,
    };
    app.save(&new).await;
    app.sync().await;
    let mut saved = app.event(&new.title);
    assert_eq!(saved.guests, "ben@example.com");
    assert_eq!(
        (&saved.time, &saved.description),
        (&new.time, &new.description)
    );
    let calendars = app.database().calendars().unwrap();
    let target = calendars.iter().find(|c| c.id != saved.calendar_id);
    saved.calendar_id = target.unwrap().id;
    app.save(&saved).await;
    app.sync().await;
    assert!(!other.all("/me/a/").await.contains("Zahnarzt"));
    assert!(other.all("/me/b/").await.contains("Zahnarzt"));
    assert_eq!(app.event(&new.title).calendar_id, saved.calendar_id);
    assert_eq!(app.notices(), [""; 0]);

    // Both change the same event at the same time: different fields go together, equal ones not.
    let mut mine = app.event("Late lunch");
    let theirs = lunch.replace("SUMMARY:Lunch", "SUMMARY:Late lunch\nLOCATION:Park");
    other.put("/me/a/Lunch%20time.ics", &theirs).await;
    mine.title = "Early lunch".into();
    app.save(&mine).await;
    let both = app.event("Early lunch");
    assert_eq!(both.location, "Park");
    other
        .put("/me/a/Lunch%20time.ics", &theirs.replace("Park", "Home"))
        .await;
    app.save(&Event {
        location: "Office".into(),
        ..both
    })
    .await;
    assert_eq!(app.event("Late lunch").location, "Home");
    let notices = app.notices();
    assert!(
        notices.len() == 1 && notices[0].contains("Office"),
        "{notices:?}"
    );

    // Deleted by the other app.
    other.send("DELETE", "/me/a/water.ics", "").await;
    app.sync().await;
    assert!(series(&app).is_empty());
    let id = app.event("Late lunch").id.unwrap();
    app.database().delete_event(id, now() - 60).unwrap();
    app.pushed().await;
    assert!(!other.all("/me/a/").await.contains("lunch"));
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_go_both_ways() {
    let Some(server) = Radicale::start().await else {
        return;
    };
    let network = Network::start(server.port).await;
    let other = Other::new(&server);
    other.send("MKCALENDAR", "/me/a/", "").await;
    let due = day(3).format("%Y%m%d");
    let plants = format!(
        "BEGIN:VTODO\nUID:plants\nSUMMARY:Plants\nPRIORITY:1\nDUE;VALUE=DATE:{due}\n\
         RRULE:FREQ=WEEKLY\nEND:VTODO\n"
    );
    other.put("/me/a/plants.ics", &plants).await;
    let app = App::start(&network).await;
    app.sync().await;
    let list_id = app.task("Plants").list_id;
    assert_eq!(app.task("Plants").due_date, Some(day(3).to_string()));

    let milk = Task {
        id: None,
        list_id,
        title: "Milk".into(),
        notes: "Two, please".into(),
        due_date: Some(day(1).to_string()),
        completed: false,
    };
    // Written while the server is away, and only once afterwards.
    network.set_online(false);
    app.database().save_task(&milk, now()).unwrap();
    app.hub.push();
    sleep(Duration::from_millis(500)).await;
    network.set_online(true);
    app.sync().await;
    app.sync().await;
    app.pushed().await;
    let there = other.all("/me/a/").await;
    assert_eq!(there.matches("SUMMARY:Milk").count(), 1, "{there}");
    assert_eq!(app.database().tasks().unwrap().len(), 2);

    let mut done = app.task("Milk");
    done.completed = true;
    app.save_task(&done).await;
    assert!(other.all("/me/a/").await.contains("STATUS:COMPLETED"));
    done.completed = false;
    app.save_task(&done).await;
    assert!(!other.all("/me/a/").await.contains("COMPLETED"));

    // A repeating task moves on to its next date.
    let mut plants = app.task("Plants");
    plants.completed = true;
    app.save_task(&plants).await;
    app.sync().await;
    let plants = app.task("Plants");
    assert!(!plants.completed);
    assert_eq!(plants.due_date, Some(day(10).to_string()));
    let there = other.all("/me/a/").await;
    assert!(there.contains("PRIORITY:1") && there.contains("RRULE:FREQ=WEEKLY"));

    // The list moves to another one, and then goes away on the other side.
    let create = create("Later");
    app.hub.change_task_list(app.account, create).await.unwrap();
    app.save_task(&Task {
        list_id: app.list("Later"),
        ..app.task("Milk")
    })
    .await;
    app.sync().await;
    assert!(!other.all("/me/a/").await.contains("Milk"));
    assert_eq!(app.task("Milk").list_id, app.list("Later"));
    let id = app.task("Milk").id.unwrap();
    app.database().delete_task(id, now() - 60).unwrap();
    app.pushed().await;
    other.send("DELETE", "/me/a/plants.ics", "").await;
    app.sync().await;
    assert!(app.database().tasks().unwrap().is_empty());
    assert_eq!(app.notices(), [""; 0]);
}
