//! Ordinary use of calendars, tasks and contacts with a real Radicale.
//!
//! Needs Radicale: `ALMANACC_RADICALE=/path/to/radicale cargo test -p almanacc-providers`. Without
//! the variable, these tests do nothing.

#[allow(dead_code)]
mod support;

use std::{sync::Arc, time::Duration};

use almanacc_core::{
    Error,
    model::{CollectionChange, Contact, Detail, Event, EventTime, MailSettings, Task},
    storage::Database,
    sync::now,
};
use almanacc_providers::{
    hub::{AccountInput, Hub},
    profile::{Profile, Store},
    secrets::MemorySecrets,
    series,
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
            let contacts = self
                .database()
                .next_contact_change_at(self.account)
                .unwrap();
            if events.is_none() && tasks.is_none() && contacts.is_none() {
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

    // The same file goes into another calendar with everything, and only once.
    let calendars = |change| app.hub.change_calendar(app.account, change);
    calendars(create("Copy")).await.unwrap();
    let copy = app.calendar("Copy");
    let guest = "X-MINE:yes\r\nATTENDEE;CN=Zoe:mailto:zoe@example.com";
    let with_guest = file.replacen("X-MINE:yes", guest, 1);
    let series = file.matches("BEGIN:VEVENT").count();
    let imported = app.hub.import_calendar(copy, &with_guest).await.unwrap();
    assert_eq!((imported.added, imported.skipped), (series, 0));
    app.sync().await;
    let in_calendar = |id| app.events().iter().filter(|e| e.calendar_id == id).count();
    assert_eq!(
        in_calendar(copy),
        in_calendar(app.event("Lunch").calendar_id)
    );
    let path = app.database().calendar_place(copy).unwrap().1.unwrap();
    let there = other.all(&path).await;
    for line in [
        "X-MINE:yes",
        "RRULE:FREQ=DAILY;COUNT=4",
        "SCHEDULE-AGENT=NONE",
    ] {
        assert!(there.contains(line), "{line}\n{there}");
    }
    let again = app.hub.import_calendar(copy, &file).await.unwrap();
    assert_eq!((again.added, again.skipped), (0, series));
    calendars(CollectionChange::Delete { id: copy })
        .await
        .unwrap();

    // Only what was changed is different on the server.
    let mut event = app.event("Lunch");
    event.title = "Late lunch".into();
    event.reminders = vec![10];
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
        reminders: Vec::new(),
        series: None,
        repeat: String::new(),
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
async fn whole_series_are_created_changed_and_deleted() {
    let Some(server) = Radicale::start().await else {
        return;
    };
    let network = Network::start(server.port).await;
    let other = Other::new(&server);
    other.send("MKCALENDAR", "/me/a/", "").await;
    other.send("MKCALENDAR", "/me/b/", "").await;
    let app = App::start(&network).await;
    app.sync().await;
    let calendars = app.database().calendars().unwrap();
    let starts_at = now() / 3600 * 3600 + 86_400;
    let new = Event {
        id: None,
        calendar_id: calendars[0].id,
        title: "Course".into(),
        time: EventTime::Timed {
            starts_at,
            ends_at: starts_at + 3600,
        },
        location: String::new(),
        description: String::new(),
        guests: String::new(),
        reminders: vec![10],
        series: None,
        repeat: "FREQ=DAILY;COUNT=6".into(),
    };
    let save = |event: Event, following: bool, new_rule: bool| {
        series::save(app.database(), &event, following, new_rule, now()).unwrap()
    };
    let titles = || {
        let events = app.events().into_iter();
        events
            .map(|event| event.title)
            .collect::<Vec<_>>()
            .join(" ")
    };

    save(new, false, true);
    app.pushed().await;
    app.sync().await;
    assert_eq!(titles(), "Course Course Course Course Course Course");
    assert!(
        app.events()
            .iter()
            .all(|event| event.repeat == "FREQ=DAILY;COUNT=6")
    );
    let mut exam = app.events()[4].clone();
    exam.title = "Exam".into();
    app.save(&exam).await;
    app.sync().await;

    // The rest gets another name, except the date that has its own already.
    let mut class = app.events()[3].clone();
    class.title = "Class".into();
    save(class, true, false);
    assert_eq!(titles(), "Course Course Course Class Exam Class");
    app.pushed().await;
    app.sync().await;
    assert_eq!(titles(), "Course Course Course Class Exam Class");
    let files = other.all("/me/a/").await;
    assert_eq!(files.matches("RRULE:").count(), 2);
    assert!(
        files.contains("COUNT=3") && files.contains("UNTIL="),
        "{files}"
    );

    // All of the first part move to the other calendar and to every second day.
    let mut moved = app.events()[1].clone();
    moved.calendar_id = calendars[1].id;
    moved.repeat = "FREQ=DAILY;INTERVAL=2;COUNT=2".into();
    save(moved, false, true);
    app.pushed().await;
    app.sync().await;
    assert_eq!(app.events().len(), 5);
    assert!(other.all("/me/b/").await.contains("INTERVAL=2"));
    assert_eq!(other.all("/me/a/").await.matches("RRULE:").count(), 1);

    // Without a connection it is shown at once and sent later.
    network.set_online(false);
    let last = app
        .events()
        .into_iter()
        .rfind(|event| event.title == "Class");
    series::delete(app.database(), last.unwrap().id.unwrap(), true, now() - 60).unwrap();
    assert_eq!(app.events().len(), 4);
    app.hub.push();
    sleep(Duration::from_millis(300)).await;
    network.set_online(true);
    app.database().hurry_event_changes(app.account).unwrap();
    app.pushed().await;
    app.sync().await;
    assert_eq!(app.events().len(), 4);

    let one = app.event("Course").id.unwrap();
    series::delete(app.database(), one, false, now() - 60).unwrap();
    app.pushed().await;
    app.sync().await;
    assert_eq!(titles(), "Class Exam");
    assert_eq!(app.notices(), [""; 0]);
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
        due_time: None,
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

    // A time goes to the server and comes back, and can be taken away again.
    let mut timed = app.task("Milk");
    timed.due_time = Some("18:30".into());
    app.save_task(&timed).await;
    let there = other.all("/me/a/").await;
    assert!(there.contains("DUE:") && there.contains("00Z"), "{there}");
    assert_eq!(app.task("Milk").due_time.as_deref(), Some("18:30"));
    assert_eq!(app.task("Milk").due_date, Some(day(1).to_string()));
    timed.due_time = None;
    app.save_task(&timed).await;
    assert!(!other.all("/me/a/").await.contains("DUE:"));
    assert_eq!(app.task("Milk").due_time, None);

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

#[tokio::test(flavor = "multi_thread")]
async fn contacts_go_both_ways_without_losses() {
    let Some(server) = Radicale::start().await else {
        return;
    };
    let network = Network::start(server.port).await;
    let other = Other::new(&server);
    let app = App::start(&network).await;
    app.sync().await;
    assert!(app.database().contact_lists().unwrap().is_empty());
    let lists = |change| app.hub.change_contact_list(app.account, change);
    lists(create("Friends & <family>")).await.unwrap();
    lists(create("Work")).await.unwrap();
    app.sync().await;
    let found = app.database().contact_lists().unwrap();
    let names: Vec<_> = found.iter().map(|list| list.name.as_str()).collect();
    assert_eq!(names, ["Friends & <family>", "Work"]);
    let (friends, work) = (found[0].id, found[1].id);
    // An address book is no calendar and no task list.
    assert!(app.database().calendars().unwrap().is_empty());
    assert!(app.database().task_lists().unwrap().is_empty());
    let id = friends;
    let name = "Friends".to_owned();
    lists(CollectionChange::Rename { id, name }).await.unwrap();

    let path = |id| app.database().contact_list_place(id).unwrap().1.unwrap();
    let (friends_path, work_path) = (path(friends), path(work));
    let anna = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:anna\r\nN:Berg;Anna;;Dr.;\r\n\
        FN:Dr. Anna Berg\r\nX-MINE:yes\r\nTEL;TYPE=CELL:+46 1\r\nEND:VCARD\r\n";
    let anna_path = format!("{friends_path}Anna%20B.vcf");
    let (status, text) = other.send("PUT", &anna_path, anna).await;
    assert!(status.is_success(), "{status} {text}");
    app.sync().await;
    let contacts = || app.database().contacts().unwrap();
    let find = |title: &str| {
        let found = contacts().into_iter().find(|c| c.card.title() == title);
        found.unwrap_or_else(|| panic!("{title} is missing"))
    };
    let save = async |contact: &Contact| {
        app.database().save_contact(contact, now()).unwrap();
        app.pushed().await;
    };

    // Only what was changed is different on the server.
    let mut contact = find("Anna Berg");
    contact.card.emails.push(Detail {
        label: "Boat".into(),
        value: "anna@example.com".into(),
    });
    save(&contact).await;
    let there = other.all(&friends_path).await;
    for line in ["X-MINE:yes", "N:Berg;Anna;;Dr.;", "X-ABLABEL:Boat", "+46 1"] {
        assert!(there.contains(line), "{line}\n{there}");
    }

    // It moves to the other list.
    let mut contact = find("Anna Berg");
    contact.lists = vec![work];
    save(&contact).await;
    app.sync().await;
    app.sync().await;
    assert_eq!(contacts().len(), 1);
    assert_eq!(find("Anna Berg").lists, [work]);
    assert!(!other.all(&friends_path).await.contains("Anna"));

    // Different fields go together, equal ones do not.
    let anna_path = format!("{work_path}Anna%20B.vcf");
    let theirs = anna.replace("END:", "TITLE:Pilot\r\nEND:");
    other.send("PUT", &anna_path, &theirs).await;
    let mut contact = find("Anna Berg");
    contact.card.notes = "Likes boats".into();
    save(&contact).await;
    let mut contact = find("Anna Berg");
    assert_eq!(contact.card.job_title, "Pilot");
    let theirs = theirs.replace("Pilot", "Captain");
    other.send("PUT", &anna_path, &theirs).await;
    contact.card.job_title = "Sailor".into();
    save(&contact).await;
    assert_eq!(find("Anna Berg").card.job_title, "Captain");
    let notices = app.notices();
    assert!(notices.len() == 1 && notices[0].contains("Sailor"));

    // An import keeps what the app does not know, and starts without a connection.
    let file = "BEGIN:VCARD\nVERSION:2.1\nN:Ek;Jonas\nTEL;CELL:+46 2\nX-HOBBY:chess\n\
        PHOTO;ENCODING=BASE64;JPEG:AAAA\nEND:VCARD\n\
        BEGIN:VCARD\nVERSION:3.0\nFN:Bakery\nN:;;;;\nORG:Bakery\nEND:VCARD\n";
    network.set_online(false);
    let imported = app.hub.import_contacts(friends, file).unwrap();
    assert_eq!((imported.added, imported.skipped), (2, 0));
    sleep(Duration::from_millis(500)).await;
    network.set_online(true);
    app.sync().await;
    app.pushed().await;
    app.sync().await;
    let there = other.all(&friends_path).await;
    assert_eq!(there.matches("BEGIN:VCARD").count(), 2, "{there}");
    assert!(there.contains("X-HOBBY:chess") && there.contains("PHOTO"));
    assert_eq!(contacts().len(), 3);
    let again = app.hub.import_contacts(friends, file).unwrap();
    assert_eq!((again.added, again.skipped), (0, 2));
    assert!(app.hub.import_contacts(friends, "nothing").is_err());

    // The file comes from the server.
    let file = app.hub.export_contacts(app.account, Some(friends));
    let file = file.await.unwrap();
    assert_eq!(file.name, "Friends.vcf");
    let file = String::from_utf8(file.content).unwrap();
    assert!(file.contains("X-HOBBY:chess") && !file.contains("Berg"));
    let file = app.hub.export_contacts(app.account, None).await.unwrap();
    let file = String::from_utf8(file.content).unwrap();
    assert_eq!(file.matches("BEGIN:VCARD").count(), 3);

    let id = find("Jonas Ek").id.unwrap();
    app.database().delete_contact(id, now() - 60).unwrap();
    app.pushed().await;
    assert!(!other.all(&friends_path).await.contains("Jonas"));
    other.send("DELETE", &anna_path, "").await;
    app.sync().await;
    assert_eq!(contacts().len(), 1);
    lists(CollectionChange::Delete { id: friends })
        .await
        .unwrap();
    app.sync().await;
    assert!(contacts().is_empty());
    assert_eq!(app.notices(), [""; 0]);
}
