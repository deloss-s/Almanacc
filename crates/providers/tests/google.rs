//! Ordinary use of a Google account, with a small server in place of Google.

#[path = "fake/google.rs"]
mod fake;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use almanacc_core::{
    Error, Result,
    model::{
        Account, Calendar, CollectionChange, Contact, Draft, Event as Appointment, EventTime,
        FolderChange, MailChange, Task, ThreadRef,
    },
    storage::Database,
    sync::now,
};
use almanacc_providers::{
    hub::{Event, Hub, WantedServices},
    profile::{Profile, Store},
    secrets::MemorySecrets,
    series,
};
use fake::{ADDRESS, CLIENT, Google, group};
use serde_json::json;
use tokio::time::sleep;

struct App {
    hub: Hub,
    store: Arc<Store>,
    events: Arc<Mutex<Vec<Event>>>,
    account: i64,
    _directory: tempfile::TempDir,
}

/// Does what the browser of the user does.
fn browse(url: &str) -> Result<()> {
    let url = url.to_owned();
    // Fails only if it was done before.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    tokio::spawn(async move { reqwest::get(url).await.unwrap() });
    Ok(())
}

fn services(mail: bool, calendar: bool) -> WantedServices {
    WantedServices {
        mail,
        calendar,
        tasks: true,
        contacts: true,
    }
}

async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        sleep(Duration::from_millis(100)).await;
    }
    panic!("this did not happen: {what}");
}

fn letter(number: u32, subject: &str) -> String {
    format!(
        "From: Zoe <zoe@example.com>\r\nTo: {ADDRESS}\r\nMessage-ID: <{number}@example.com>\r\n\
         Subject: {subject}\r\n\r\nText of {subject}\r\n"
    )
}

impl App {
    async fn start(google: &Google) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let profile = Arc::new(Profile::open(directory.path()).unwrap());
        let events = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&events);
        let hub = Hub::new(
            Arc::clone(&profile),
            Arc::new(MemorySecrets::default()),
            Arc::new(move |event| log.lock().unwrap().push(event)),
        )
        .with_google(google.endpoints());
        assert!(!hub.has_google_client().unwrap());
        let early = hub.sign_in_google(None, "#000000", &browse).await;
        assert!(matches!(early, Err(Error::Invalid(_))));
        hub.import_google_client(CLIENT).unwrap();
        let account = hub.sign_in_google(None, "#000000", &browse).await;
        let app = Self {
            hub,
            store: Arc::clone(profile.active().unwrap()),
            events,
            account: account.unwrap().unwrap(),
            _directory: directory,
        };
        app.sync().await;
        app
    }

    fn database(&self) -> &Database {
        &self.store.database
    }

    async fn sync(&self) {
        self.hub.sync_now(true).await;
    }

    /// Makes what waits after a failure due now.
    fn sync_soon(&self) {
        self.database().hurry_task_changes(self.account).unwrap();
        self.hub.push();
    }

    fn subjects(&self, mailbox: &str) -> Vec<String> {
        let list = self
            .database()
            .conversations(mailbox, None, 100, 0)
            .unwrap();
        let mut subjects: Vec<_> = list.into_iter().map(|c| c.subject).collect();
        subjects.sort();
        subjects
    }

    fn thread(&self, mailbox: &str, subject: &str) -> ThreadRef {
        let list = self
            .database()
            .conversations(mailbox, None, 100, 0)
            .unwrap();
        let found = list.into_iter().find(|c| c.subject == subject).unwrap();
        ThreadRef {
            account_id: found.account_id,
            thread_id: found.thread_id,
        }
    }

    fn change(&self, mailbox: &str, subject: &str, change: &MailChange) {
        let thread = self.thread(mailbox, subject);
        let database = self.database();
        database.change_threads(&[thread], mailbox, change).unwrap();
        self.hub.push();
    }

    fn calendar(&self, name: &str) -> Calendar {
        let calendars = self.database().calendars().unwrap();
        calendars.into_iter().find(|c| c.name == name).unwrap()
    }

    fn titles(&self) -> Vec<String> {
        let all = self.all_events();
        all.into_iter().map(|event| event.title).collect()
    }

    fn all_events(&self) -> Vec<Appointment> {
        let far = now() + 10 * 365 * 86_400;
        let dates = ("0000-01-01", "9999-01-01");
        self.database().events((0, far), dates).unwrap()
    }

    fn save(&self, event: &Appointment) -> i64 {
        let id = self.database().save_event(event, now()).unwrap();
        self.hub.push();
        id
    }

    fn problem(&self) -> Option<String> {
        self.database().accounts().unwrap()[0].problem.clone()
    }

    fn notices(&self) -> String {
        let notices = self.database().take_notices().unwrap();
        notices.into_iter().map(|notice| notice.text).collect()
    }
}

fn appointment(calendar_id: i64, title: &str) -> Appointment {
    let start = now() / 3600 * 3600 + 86_400;
    Appointment {
        id: None,
        calendar_id,
        title: title.into(),
        time: EventTime::Timed {
            starts_at: start,
            ends_at: start + 3600,
        },
        location: String::new(),
        description: String::new(),
        guests: String::new(),
        reminders: vec![10],
        series: None,
        repeat: String::new(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_goes_both_ways() {
    let google = Google::start(0).await;
    let (first, second);
    {
        let mut state = google.state();
        state.labels.insert("Label_1".into(), "Bills".into());
        first = state.put_letter(&["INBOX", "UNREAD"], &letter(1, "First"), now() - 500);
        second = state.put_letter(&["INBOX"], &letter(2, "Second"), now() - 400);
        state.put_letter(&["Label_1"], &letter(3, "Rent"), now() - 300);
        state.put_letter(&["SPAM"], &letter(4, "Prize"), now() - 200);
        let long_ago = now() - 200 * 86_400;
        state.put_letter(&["INBOX"], &letter(5, "Ancient"), long_ago);
    }
    let app = App::start(&google).await;
    assert_eq!(app.subjects("inbox"), ["First", "Second"]);
    assert_eq!(app.subjects("folder:Bills"), ["Rent"]);
    assert_eq!(app.subjects("spam"), ["Prize"]);
    let account = &app.database().accounts().unwrap()[0];
    assert_eq!(
        (account.name.as_str(), account.address.as_str()),
        ("Mia Example", ADDRESS)
    );
    assert_eq!((account.mail, account.calendar), (Some(true), Some(true)));
    let is_news = |event: &Event| matches!(event, Event::NewMail { .. });
    assert!(!app.events.lock().unwrap().iter().any(is_news));

    // Older mail comes when asked for.
    assert_eq!(app.hub.load_older(None, "inbox").await.unwrap(), 1);
    assert_eq!(app.hub.load_older(None, "inbox").await.unwrap(), 0);
    assert_eq!(app.subjects("inbox"), ["Ancient", "First", "Second"]);

    // Changes from here.
    let read = MailChange {
        unread: Some(false),
        starred: Some(true),
        ..MailChange::default()
    };
    app.change("inbox", "First", &read);
    let to = |mailbox: &str| MailChange {
        mailbox: Some(mailbox.into()),
        ..MailChange::default()
    };
    app.change("inbox", "Second", &to("folder:Bills"));
    app.change("folder:Bills", "Rent", &to("archive"));
    eventually("the changes arrive", || {
        let state = google.state();
        state.letters[&first].labels == ["INBOX", "STARRED"]
            && state.letters[&second].labels == ["Label_1"]
            && state.find("Rent")[0].labels.is_empty()
    })
    .await;
    app.sync().await;
    assert_eq!(app.subjects("folder:Bills"), ["Second"]);
    assert_eq!(app.subjects("archive"), ["Rent"]);

    // Changes from elsewhere.
    {
        let mut state = google.state();
        state.labels.insert("Label_1".into(), "Invoices".into());
        state.relabel(&first, &["TRASH"], &["INBOX"]);
        state.drop_letter(&second);
        state.put_letter(&["INBOX", "UNREAD"], &letter(6, "News"), now());
    }
    app.sync().await;
    assert_eq!(app.subjects("inbox"), ["Ancient", "News"]);
    assert_eq!(app.subjects("trash"), ["First"]);
    assert!(app.subjects("folder:Invoices").is_empty());
    assert_eq!(app.database().folders().unwrap()[0].name, "Invoices");
    assert!(app.events.lock().unwrap().iter().any(is_news));

    // Google has forgotten what happened, so everything is compared.
    {
        let mut state = google.state();
        state.relabel(&first, &["INBOX"], &["TRASH"]);
        state.put_letter(&["INBOX"], &letter(7, "Missed"), now());
        state.history_from = u64::MAX;
    }
    app.sync().await;
    assert_eq!(
        app.subjects("inbox"),
        ["Ancient", "First", "Missed", "News"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn folders_are_labels() {
    let google = Google::start(0).await;
    {
        let mut state = google.state();
        state.labels.insert("Label_1".into(), "Work".into());
        state.labels.insert("Label_2".into(), "Work/Old".into());
        state.labels.insert("Label_3".into(), "Workshop".into());
        state.put_letter(&["Label_1"], &letter(1, "Plan"), now() - 300);
        state.put_letter(&["Label_2"], &letter(2, "Report"), now() - 200);
    }
    let app = App::start(&google).await;
    let folders = || -> Vec<String> {
        let folders = app.database().folders().unwrap();
        folders.into_iter().map(|folder| folder.name).collect()
    };
    let change = |change| app.hub.change_folder(app.account, change);
    let create = |name: &str| FolderChange::Create { name: name.into() };

    change(create(" Trips / Rome ")).await.unwrap();
    assert_eq!(folders(), ["Trips/Rome", "Work", "Work/Old", "Workshop"]);
    assert!(change(create("work")).await.is_err());
    assert!(change(create("Trips//Paris")).await.is_err());

    let rename = FolderChange::Rename {
        name: "Work".into(),
        to: "Job".into(),
    };
    change(rename).await.unwrap();
    assert_eq!(folders(), ["Job", "Job/Old", "Trips/Rome", "Workshop"]);
    assert_eq!(app.subjects("folder:Job"), ["Plan"]);
    assert_eq!(app.subjects("folder:Job/Old"), ["Report"]);

    let delete = FolderChange::Delete { name: "Job".into() };
    change(delete.clone()).await.unwrap();
    assert_eq!(folders(), ["Job/Old", "Trips/Rome", "Workshop"]);
    app.sync().await;
    assert_eq!(app.subjects("archive"), ["Plan"]);
    assert_eq!(google.state().letters.len(), 2);
    assert!(change(delete).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn calendars_and_lists_are_managed() {
    let google = Google::start(0).await;
    let app = App::start(&google).await;
    let calendars = || app.database().calendars().unwrap();
    let find = |name: &str| calendars().into_iter().find(|c| c.name == name);
    let change = |change| app.hub.change_calendar(app.account, change);
    let create = |name: &str| CollectionChange::Create {
        name: name.into(),
        color: Some("#d93025".into()),
    };
    let rename = |id, name: &str| CollectionChange::Rename {
        id,
        name: name.into(),
    };
    change(create("Trips")).await.unwrap();
    app.sync().await;
    let trips = find("Trips").unwrap();
    // The chosen color stays, whatever Google picks.
    assert_eq!((trips.color.as_str(), trips.own_color), ("#d93025", true));
    change(rename(trips.id, "Travel")).await.unwrap();
    // A calendar of somebody else gets another name only for the user.
    change(rename(find("Work").unwrap().id, "Job"))
        .await
        .unwrap();
    app.sync().await;
    assert!(find("Travel").is_some() && find("Job").is_some());
    let on_google = |id: &str| {
        let state = google.state();
        state.calendars.iter().find(|c| c["id"] == id).cloned()
    };
    assert_eq!(on_google("work@example.com").unwrap()["summary"], "Work");

    let main = find("Mia").unwrap();
    assert!(main.is_main);
    let delete = |id| CollectionChange::Delete { id };
    assert!(change(delete(main.id)).await.is_err());
    change(delete(trips.id)).await.unwrap();
    change(delete(find("Job").unwrap().id)).await.unwrap();
    app.sync().await;
    assert_eq!(calendars().len(), 2);
    assert_eq!(google.state().calendars.len(), 2);

    let lists = || app.database().task_lists().unwrap();
    let change = |change| app.hub.change_task_list(app.account, change);
    change(create("Books")).await.unwrap();
    change(rename(lists()[1].id, "Food")).await.unwrap();
    app.sync().await;
    let names: Vec<_> = lists().into_iter().map(|list| list.name).collect();
    assert_eq!(names, ["My Tasks", "Food", "Books"]);
    assert!(change(delete(lists()[0].id)).await.is_err());
    change(delete(lists()[1].id)).await.unwrap();
    app.sync().await;
    assert_eq!(lists().len(), 2);
    assert_eq!(google.state().task_lists.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_first_sync_leaves_room_for_everything_else() {
    let google = Google::start(0).await;
    let inbox;
    {
        let mut state = google.state();
        for number in 0..150 {
            let subject = format!("Junk {number}");
            state.put_letter(&["TRASH"], &letter(number, &subject), now() - 100);
        }
        inbox = state.put_letter(&["INBOX"], &letter(500, "Important"), now() - 5000);
        let day = json!({ "summary": "Free day", "start": { "date": "2026-05-01" },
                          "end": { "date": "2026-05-02" } });
        state.put_event(ADDRESS, "free", &day);
    }
    // Google allows only a part of the messages in the first minute.
    let app = App::start(&google).await;
    assert_eq!(app.subjects("inbox"), ["Important"]);
    assert_eq!(app.titles(), ["Free day"]);
    let count = app.subjects("trash").len();
    assert!((10..150).contains(&count), "{count}");
    let left = 151 - 1 - count;
    let is_told =
        |event: &Event| matches!(event, Event::Remaining { messages, .. } if *messages == left);
    assert!(app.events.lock().unwrap().iter().any(is_told));

    let starred = MailChange {
        starred: Some(true),
        ..MailChange::default()
    };
    app.change("inbox", "Important", &starred);
    app.save(&appointment(app.calendar("Mia").id, "Dentist"));
    eventually("changes do not wait for the rest", || {
        let state = google.state();
        state.letters[&inbox].labels.contains(&"STARRED".into()) && state.events.len() == 2
    })
    .await;
    assert_eq!(app.problem(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_sent_once_even_when_the_connection_breaks() {
    let google = Google::start(0).await;
    google
        .state()
        .put_letter(&["INBOX"], &letter(1, "Question"), now() - 500);
    let app = App::start(&google).await;
    let database = app.database();
    let question = database
        .conversations("inbox", None, 1, 0)
        .unwrap()
        .remove(0);
    let mut draft = Draft {
        account_id: app.account,
        to: "zoe@example.com".into(),
        bcc: "secret@example.com".into(),
        subject: "Re: Question".into(),
        html: "<p>Version 1</p>".into(),
        quoted_id: Some(question.message_id),
        ..Draft::default()
    };
    // The draft is uploaded, and its next version replaces the first.
    for version in [1, 2] {
        draft.html = format!("<p>Version {version}</p>");
        let id = database.save_draft(&draft, now() - 60).unwrap();
        draft.id = Some(id);
        app.hub.push();
        eventually("the draft is there", || {
            let state = google.state();
            let drafts = state.find(&format!("Version {version}"));
            state.drafts.len() == 1 && drafts.len() == 1 && drafts[0].thread == question.thread_id
        })
        .await;
    }
    app.sync().await;
    assert_eq!(app.subjects("drafts"), ["Re: Question"]);

    google.state().lose_answer = true;
    let id = draft.id.unwrap();
    database
        .queue_draft(id, "own@example.com", now(), now())
        .unwrap();
    app.hub.push();
    eventually("the message is sent", || {
        let state = google.state();
        state.drafts.is_empty() && state.find("Version 2").len() == 1
    })
    .await;
    // The app tries again, but looks first whether the message has left.
    eventually("the app knows it", || app.subjects("sent").len() == 1).await;
    sleep(Duration::from_secs(6)).await;
    app.sync().await;
    let sent = google.state().find("Version 2");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].labels, ["SENT"]);
    assert!(sent[0].raw.contains("Bcc: ") && sent[0].raw.contains("In-Reply-To: <1@example.com>"));
    assert_eq!(app.subjects("sent"), ["Re: Question"]);
    // Both messages are one conversation, and Google's own Message-ID is known.
    let thread = app.thread("sent", "Re: Question");
    assert_eq!(thread.thread_id, question.thread_id);
    assert_eq!(database.thread(&thread, "inbox").unwrap().len(), 2);
    let (message_id, _) = database.outgoing_headers(id).unwrap();
    assert!(message_id.starts_with("real"), "{message_id}");
    assert_eq!(app.notices(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn events_go_both_ways() {
    let google = Google::start(0).await;
    let start = now() / 3600 * 3600;
    let at = |seconds: i64| {
        let time = chrono::DateTime::from_timestamp(seconds, 0).unwrap();
        json!({ "dateTime": time.to_rfc3339() })
    };
    let lunch = json!({
        "summary": "Lunch", "start": at(start), "end": at(start + 3600), "colorId": "4",
        "attendees": [{ "email": "zoe@example.com", "responseStatus": "accepted" }],
    });
    {
        let mut state = google.state();
        state.put_event(ADDRESS, "lunch", &lunch);
        let day = json!({ "summary": "Free day", "start": { "date": "2026-05-01" },
                          "end": { "date": "2026-05-02" } });
        state.put_event("holidays@example.com", "free", &day);
    }
    let app = App::start(&google).await;
    let names: Vec<_> = app.database().calendars().unwrap();
    let names: Vec<_> = names
        .iter()
        .map(|c| (c.name.as_str(), c.read_only))
        .collect();
    assert_eq!(names, [("Mia", false), ("Work", false), ("Holidays", true)]);
    assert_eq!(app.titles(), ["Free day", "Lunch"]);

    let file = app.hub.export_calendar(app.calendar("Mia").id).await;
    let file = String::from_utf8(file.unwrap().content).unwrap();
    assert!(file.contains("SUMMARY:Lunch") && file.contains("mailto:zoe@example.com"));

    // A new event, an edited one, and one that moves to another calendar.
    let new = app.save(&appointment(app.calendar("Mia").id, "Dentist"));
    let mut event = app.all_events().remove(1);
    assert_eq!(event.reminders, [30]);
    event.title = "Late lunch".into();
    event.guests += ", ben@example.com";
    event.calendar_id = app.calendar("Work").id;
    app.save(&event);
    let on_server = |calendar: &str, title: &str| {
        let state = google.state();
        let found = state.events.iter().find(|((of, _), (_, item))| {
            of == calendar && item["summary"] == title && item["status"] != "cancelled"
        });
        found.map(|(_, (_, item))| item.clone())
    };
    eventually("the events arrive", || {
        on_server(ADDRESS, "Dentist").is_some()
            && on_server("work@example.com", "Late lunch").is_some()
    })
    .await;
    let item = on_server("work@example.com", "Late lunch").unwrap();
    assert_eq!(item["colorId"], "4");
    assert_eq!(item["attendees"][0]["responseStatus"], "accepted");
    assert_eq!(item["attendees"][1]["email"], "ben@example.com");
    assert!(on_server(ADDRESS, "Lunch").is_none());
    app.sync().await;
    assert_eq!(app.titles().len(), 3);

    // Google no longer accepts the token, and an event has gone meanwhile.
    {
        let mut state = google.state();
        state.put_event(
            "work@example.com",
            "lunch",
            &json!({ "status": "cancelled" }),
        );
        state.tokens_from = u64::MAX;
    }
    app.sync().await;
    assert_eq!(app.titles(), ["Free day", "Dentist"]);
    google.state().tokens_from = 0;

    // Somebody else was faster, so that version stays and the user learns of the own one.
    let id = on_server(ADDRESS, "Dentist").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let elsewhere = json!({ "location": "Main street" });
    google.state().put_event(ADDRESS, &id, &elsewhere);
    let mut mine = appointment(app.calendar("Mia").id, "Doctor");
    mine.id = Some(new);
    app.save(&mine);
    eventually("the other version is here", || {
        app.all_events()
            .iter()
            .any(|event| event.location == "Main street")
    })
    .await;
    assert_eq!(app.titles(), ["Free day", "Dentist"]);
    let notice = app.notices();
    assert!(
        notice.contains("somewhere else") && notice.contains("Doctor"),
        "{notice}"
    );

    // A refusal is undone.
    mine.title = "refuse".into();
    app.save(&mine);
    eventually("the title is back", || {
        app.titles() == ["Free day", "Dentist"]
    })
    .await;
    assert!(app.notices().contains("no such title"));

    // A deletion can be undone for a moment. Afterwards it reaches the server.
    let dentist = app.all_events().remove(1);
    app.database().delete_event(new, now()).unwrap();
    assert_eq!(app.titles(), ["Free day"]);
    assert_eq!(app.save(&dentist), new);
    app.sync().await;
    assert!(on_server(ADDRESS, "Dentist").is_some());
    app.database().delete_event(new, now() - 60).unwrap();
    app.hub.push();
    eventually("the event is gone", || {
        on_server(ADDRESS, "Dentist").is_none()
    })
    .await;
    app.sync().await;
    assert_eq!(app.titles(), ["Free day"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn whole_series_are_created_changed_and_deleted() {
    let google = Google::start(0).await;
    let app = App::start(&google).await;
    let masters = || {
        let state = google.state();
        let found = state.events.values().map(|(_, item)| item);
        let found = found.filter(|i| i["status"] != "cancelled" && !i["recurrence"].is_null());
        found.cloned().collect::<Vec<_>>()
    };
    let shown = |title: &str| {
        let mut events = app.all_events();
        events.retain(|event| event.title == title);
        events
    };
    let sent = || {
        let left = app.database().next_event_change_at(app.account).unwrap();
        left.is_none()
    };

    let mut course = appointment(app.calendar("Mia").id, "Course");
    course.repeat = "FREQ=DAILY;COUNT=6".into();
    series::save(app.database(), &course, false, true, now()).unwrap();
    assert_eq!(shown("Course").len(), 6);
    // It is not there yet, so there is nothing that could be changed.
    let early = shown("Course")[2].clone();
    assert!(app.database().save_event(&early, now()).is_err());
    app.hub.push();
    eventually("the series arrives", || masters().len() == 1 && sent()).await;
    app.sync().await;
    let dates = shown("Course");
    assert_eq!(dates.len(), 6);
    assert_eq!(dates[0].repeat, "FREQ=DAILY;COUNT=6");
    assert!(masters()[0]["start"]["timeZone"].is_string());

    // One date is left out, and one gets another title.
    app.database()
        .delete_event(dates[4].id.unwrap(), now() - 60)
        .unwrap();
    let mut exam = dates[1].clone();
    exam.title = "Exam".into();
    app.save(&exam);
    eventually("both arrive", sent).await;
    app.sync().await;
    assert_eq!((shown("Course").len(), shown("Exam").len()), (4, 1));

    // From the fourth on it is somewhere else and an hour later.
    let before = shown("Course")[2].clone();
    let EventTime::Timed { starts_at, ends_at } = before.time else {
        panic!("this is no day");
    };
    let mut after = before.clone();
    after.location = "Room 2".into();
    after.time = EventTime::Timed {
        starts_at: starts_at + 3600,
        ends_at: ends_at + 3600,
    };
    let there = |place: &str| {
        let mut events = app.all_events();
        events.retain(|event| event.location == place);
        events.len()
    };
    series::save(app.database(), &after, true, false, now()).unwrap();
    assert_eq!((there(""), there("Room 2")), (3, 2));
    app.hub.push();
    eventually("the series is cut", || masters().len() == 2 && sent()).await;
    app.sync().await;
    assert_eq!((there(""), there("Room 2")), (3, 2));
    assert!(
        app.all_events()
            .iter()
            .any(|event| event.time == after.time)
    );
    assert_eq!(shown("Exam").len(), 1);

    // All of the first part. A deletion can be undone for a moment.
    let first = shown("Course")[0].id.unwrap();
    let id = series::delete(app.database(), first, false, now()).unwrap();
    assert_eq!((there(""), there("Room 2")), (0, 2));
    app.sync().await;
    assert_eq!((there(""), there("Room 2")), (0, 2));
    assert!(app.database().undo_series(id, now()).unwrap());
    assert_eq!((there(""), there("Room 2")), (3, 2));
    series::delete(app.database(), first, false, now() - 60).unwrap();
    app.hub.push();
    eventually("the series is gone", || masters().len() == 1 && sent()).await;
    app.sync().await;
    assert_eq!((there(""), there("Room 2")), (0, 2));

    // A refusal brings the old dates back.
    let mut refused = shown("Course")[0].clone();
    refused.title = "refuse".into();
    series::save(app.database(), &refused, false, false, now()).unwrap();
    assert_eq!(shown("refuse").len(), 2);
    app.hub.push();
    eventually("the title is back", || shown("Course").len() == 2 && sent()).await;
    assert!(app.notices().contains("no such title"));

    // The series ends, and only the opened date stays.
    let mut single = shown("Course")[1].clone();
    single.repeat = String::new();
    app.sync().await;
    single.id = shown("Course")[1].id;
    series::save(app.database(), &single, false, true, now()).unwrap();
    app.hub.push();
    eventually("the rule is gone", || masters().is_empty() && sent()).await;
    app.sync().await;
    let left = app.all_events();
    assert_eq!((left.len(), left[0].series.as_deref()), (1, None));
    // And it can repeat again.
    let mut again = left[0].clone();
    again.repeat = "FREQ=WEEKLY;COUNT=3".into();
    series::save(app.database(), &again, false, true, now()).unwrap();
    app.hub.push();
    eventually("it repeats", || masters().len() == 1 && sent()).await;
    app.sync().await;
    assert_eq!(app.all_events().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sign_in_can_expire_and_services_can_be_switched_off() {
    let google = Google::start(0).await;
    google
        .state()
        .put_letter(&["INBOX"], &letter(1, "First"), now() - 500);
    let app = App::start(&google).await;

    // Changes wait until the user signs in again. A connection in use does not notice it at once.
    google.state().revoked = true;
    app.save(&appointment(app.calendar("Mia").id, "Party"));
    app.sync().await;
    eventually("the app asks for a sign-in", || {
        app.problem()
            .is_some_and(|problem| problem.starts_with("signIn:"))
    })
    .await;
    assert_eq!(app.subjects("inbox"), ["First"]);
    assert_eq!(app.titles(), ["Party"]);
    google.state().address = "other@example.com".into();
    let other = app.hub.sign_in_google(Some(app.account), "", &browse).await;
    assert!(matches!(other, Err(Error::Invalid(_))));
    google.state().address = ADDRESS.into();
    let same = app.hub.sign_in_google(Some(app.account), "", &browse).await;
    assert_eq!(same.unwrap(), Some(app.account));
    eventually("the event arrives", || !google.state().events.is_empty()).await;
    assert_eq!(app.problem(), None);

    // On a phone the app may be without a network until the user comes back from the browser.
    let slow = |url: &str| {
        let url = url.to_owned();
        let state = std::sync::Arc::clone(&google.state);
        tokio::spawn(async move {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                    // The next thing that Google hears of is the app with its code.
                    state.lock().unwrap().hang_ups = 2;
                    attempt.follow()
                }))
                .build()
                .unwrap()
                .get(url)
                .send()
                .await
                .unwrap()
        });
        Ok(())
    };
    let late = app.hub.sign_in_google(Some(app.account), "", &slow).await;
    assert_eq!(late.unwrap(), Some(app.account));

    // Mail off: it is hidden, and nobody asks Google for it.
    app.hub
        .switch_services(app.account, &services(false, true))
        .unwrap();
    google.state().requests.clear();
    app.sync().await;
    assert!(app.subjects("inbox").is_empty() && app.titles() == ["Party"]);
    let asked = google.state().requests.clone();
    assert!(!asked.is_empty() && !asked.iter().any(|line| line.contains("/gmail/")));
    app.hub
        .switch_services(app.account, &services(true, false))
        .unwrap();
    assert!(app.subjects("inbox") == ["First"] && app.titles().is_empty());

    // The user allows only the calendar.
    google.state().scopes = "openid email https://www.googleapis.com/auth/calendar".into();
    let again = app.hub.sign_in_google(Some(app.account), "", &browse).await;
    again.unwrap();
    let account = &app.database().accounts().unwrap()[0];
    assert_eq!((account.mail, account.calendar), (None, Some(false)));
    assert_eq!((account.tasks, account.contacts), (None, None));
    assert!(app.database().contact_lists().unwrap().is_empty());
    assert!(app.database().task_lists().unwrap().is_empty());

    // A sign-in that nobody finishes can be stopped.
    let nothing = |_: &str| Ok(());
    let (result, ()) = tokio::join!(app.hub.sign_in_google(None, "", &nothing), async {
        sleep(Duration::from_millis(200)).await;
        app.hub.cancel_sign_in();
    });
    assert_eq!(result.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_go_both_ways() {
    let google = Google::start(0).await;
    {
        let mut state = google.state();
        let milk = json!({ "title": "Milk", "due": "2026-05-01T00:00:00.000Z" });
        state.put_task("list2", "milk", &milk);
        for (number, name) in ["Anna", "Ben", "Clara"].iter().enumerate() {
            let person = json!({
                "names": [{ "givenName": name, "familyName": "Example" }],
                "emailAddresses": [{ "value": format!("{name}@example.com"), "type": "home" }],
            });
            state.put_person(&format!("people/c{number}"), &person);
        }
        let old = json!({ "title": "Old", "status": "completed",
                          "completed": "2020-01-01T10:00:00.000Z", "hidden": true });
        state.put_task("list1", "old", &old);
    }
    let app = App::start(&google).await;
    let tasks = || app.database().tasks().unwrap();
    let titles = || -> Vec<String> { tasks().into_iter().map(|task| task.title).collect() };
    let task = |title: &str| {
        let found = tasks().into_iter().find(|task| task.title == title);
        found.unwrap()
    };
    let save = |task: &Task| {
        let id = app.database().save_task(task, now()).unwrap();
        app.hub.push();
        id
    };
    let on_server = |list: &str, title: &str| -> Vec<serde_json::Value> {
        let state = google.state();
        let found = state.tasks.iter().filter(|((of, _), item)| {
            of == list && item["title"] == title && item["deleted"] != true
        });
        found.map(|(_, item)| item.clone()).collect()
    };
    let lists = app.database().task_lists().unwrap();
    let names: Vec<_> = lists.iter().map(|list| list.name.as_str()).collect();
    assert_eq!(names, ["My Tasks", "Shopping"]);
    assert_eq!(titles(), ["Milk"]);
    let mut milk = task("Milk");
    assert_eq!(milk.due_date.as_deref(), Some("2026-05-01"));

    // A new task is created once, although the first answer is lost.
    google.state().lose_answer = true;
    let new = Task {
        id: None,
        list_id: lists[0].id,
        title: "Call Ben".into(),
        notes: "Ask about May".into(),
        due_date: None,
        due_time: None,
        completed: false,
    };
    save(&new);
    eventually("the task arrives", || {
        !on_server("list1", "Call Ben").is_empty()
    })
    .await;
    eventually("the app knows it", || {
        app.sync_soon();
        let due = app.database().next_task_change_at(app.account).unwrap();
        due.is_none()
    })
    .await;
    assert_eq!(on_server("list1", "Call Ben").len(), 1);
    assert_eq!(titles(), ["Call Ben", "Milk"]);

    // Google keeps no time, so it is a line in the notes, where other devices find it.
    let mut timed = task("Call Ben");
    timed.due_date = Some("2026-05-02".into());
    timed.due_time = Some("18:30".into());
    save(&timed);
    eventually("the time arrives", || {
        on_server("list1", "Call Ben").first().is_some_and(|item| {
            item["due"] == "2026-05-02T00:00:00.000Z" && item["notes"] == "Ask about May\n⏰ 18:30"
        })
    })
    .await;
    eventually("the change is done", || {
        let sent = app.database().next_task_change_at(app.account).unwrap();
        sent.is_none() && task("Call Ben").due_time.as_deref() == Some("18:30")
    })
    .await;
    assert_eq!(task("Call Ben").notes, "Ask about May");
    // Another device changes the notes and this one the time.
    let id = on_server("list1", "Call Ben")[0]["id"].clone();
    google.state().put_task(
        "list1",
        id.as_str().unwrap(),
        &json!({ "notes": "Ask about June\n⏰ 18:30" }),
    );
    timed.due_time = Some("19:00".into());
    save(&timed);
    eventually("both changes are there", || {
        on_server("list1", "Call Ben")[0]["notes"] == "Ask about June\n⏰ 19:00"
    })
    .await;
    eventually("both changes are here", || {
        let task = task("Call Ben");
        task.notes == "Ask about June" && task.due_time.as_deref() == Some("19:00")
    })
    .await;
    timed.notes = "Ask about June".into();
    timed.due_date = None;
    timed.due_time = None;
    save(&timed);
    eventually("the date goes", || {
        on_server("list1", "Call Ben")
            .first()
            .is_some_and(|item| item["due"].is_null() && item["notes"] == "Ask about June")
    })
    .await;

    // Completed, without a date and in the other list at once. A new note there stays.
    google
        .state()
        .put_task("list2", "milk", &json!({ "notes": "Two bottles" }));
    milk.list_id = lists[0].id;
    milk.due_date = None;
    milk.completed = true;
    save(&milk);
    eventually("the task moves", || {
        on_server("list1", "Milk")
            .first()
            .is_some_and(|item| item["status"] == "completed" && item["due"].is_null())
    })
    .await;
    eventually("the note arrives", || task("Milk").notes == "Two bottles").await;
    assert!(on_server("list2", "Milk").is_empty());

    // Changes from elsewhere.
    {
        let mut state = google.state();
        state.put_task("list2", "eggs", &json!({ "title": "Eggs" }));
        state.put_task("list1", "milk", &json!({ "deleted": true }));
    }
    app.sync().await;
    assert_eq!(titles(), ["Call Ben", "Eggs"]);

    // The same field was changed there, so that version stays.
    let mut eggs = task("Eggs");
    google
        .state()
        .put_task("list2", "eggs", &json!({ "title": "Ten eggs" }));
    eggs.title = "Six eggs".into();
    save(&eggs);
    eventually("the other title is here", || {
        titles() == ["Call Ben", "Ten eggs"]
    })
    .await;
    let notice = app.notices();
    assert!(notice.contains("somewhere else") && notice.contains("Six eggs"));

    // A refusal is undone.
    eggs.title = "refuse".into();
    save(&eggs);
    eventually("the title is back", || titles() == ["Call Ben", "Ten eggs"]).await;
    assert!(app.notices().contains("no such title"));

    // A deletion can be undone for a moment.
    let ben = task("Call Ben");
    app.database().delete_task(ben.id.unwrap(), now()).unwrap();
    assert_eq!(titles(), ["Ten eggs"]);
    assert_eq!(save(&ben), ben.id.unwrap());
    app.sync().await;
    assert_eq!(on_server("list1", "Call Ben").len(), 1);
    app.database()
        .delete_task(ben.id.unwrap(), now() - 60)
        .unwrap();
    app.hub.push();
    eventually("the task is gone", || {
        on_server("list1", "Call Ben").is_empty()
    })
    .await;
    app.sync().await;
    assert_eq!(titles(), ["Ten eggs"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn contacts_go_both_ways() {
    let google = Google::start(0).await;
    let anna = json!({
        "names": [{ "metadata": {}, "displayName": "Dr. Anna Berg", "honorificPrefix": "Dr.",
                    "givenName": "Anna", "familyName": "Berg" }],
        "emailAddresses": [
            { "metadata": {}, "value": "anna@example.com", "type": "home", "displayName": "A" },
            { "metadata": {}, "value": "berg@example.com", "type": "work" },
        ],
        "birthdays": [{ "date": { "month": 2, "day": 29 } }],
        "memberships": [group("myContacts"), group("starred"), group("family")],
    });
    google.state().put_person("people/c1", &anna);
    let app = App::start(&google).await;
    app.sync().await;
    let contacts = || app.database().contacts().unwrap();
    let find = |title: &str| {
        let found = contacts().into_iter().find(|c| c.card.title() == title);
        found.unwrap_or_else(|| panic!("{title} is missing"))
    };
    let list = |name: &str| {
        let lists = app.database().contact_lists().unwrap();
        lists.iter().find(|list| list.name == name).unwrap().id
    };
    let save = |contact: &Contact| {
        app.database().save_contact(contact, now()).unwrap();
        app.hub.push();
    };
    let on_google = |id: &str| google.state().people[id].1.clone();
    let settled = async || {
        eventually("all changes are sent", || {
            let next = app.database().next_contact_change_at(app.account);
            next.unwrap().is_none()
        })
        .await;
    };
    let mut anna = find("Anna Berg");
    assert_eq!(anna.lists, [list("Family")]);
    assert_eq!(anna.card.birthday.as_deref(), Some("--02-29"));

    // Only what was changed is different, and the marks of Google stay.
    anna.card.emails[1].value = "a.berg@example.com".into();
    anna.card.family_name = "Holm".into();
    anna.lists = vec![list("Work")];
    // Meanwhile somebody else adds a number.
    let phones = json!([{ "value": "+46 1", "type": "mobile" }]);
    let phones = json!({ "phoneNumbers": phones });
    google.state().put_person("people/c1", &phones);
    save(&anna);
    settled().await;
    let there = on_google("people/c1");
    assert_eq!(
        there["names"],
        json!([{ "honorificPrefix": "Dr.", "givenName": "Anna", "familyName": "Holm" }])
    );
    assert_eq!(there["emailAddresses"][0]["displayName"], "A");
    assert_eq!(there["emailAddresses"][1]["value"], "a.berg@example.com");
    let groups = json!([group("myContacts"), group("starred"), group("work")]);
    assert_eq!(there["memberships"], groups);
    let anna = find("Anna Holm");
    assert_eq!(anna.card.phones[0].label, "mobile");
    assert_eq!(anna.lists, [list("Work")]);

    // The same field changed in two places: the other version stays.
    let mut mine = anna.clone();
    mine.card.phones[0].value = "+46 2".into();
    let theirs = json!({ "phoneNumbers": [{ "value": "+46 3", "type": "mobile" }] });
    google.state().put_person("people/c1", &theirs);
    save(&mine);
    settled().await;
    assert_eq!(find("Anna Holm").card.phones[0].value, "+46 3");
    assert!(app.notices().contains("+46 2"));

    // An import, whose first answer is lost.
    google.state().lose_answer = true;
    let file = "BEGIN:VCARD\nVERSION:3.0\nN:Ek;Jonas;;;\nFN:Jonas Ek\nBDAY:1990-05-01\n\
                ADR;TYPE=HOME:;;Main street 1;Lund;;222;Sweden\nNOTE:Hi\nEND:VCARD\n\
                BEGIN:VCARD\nVERSION:3.0\nFN:Bakery\nORG:Bakery\nEND:VCARD\n";
    let imported = app.hub.import_contacts(list("No label"), file).unwrap();
    assert_eq!((imported.added, imported.skipped), (2, 0));
    eventually("the second one arrives", || {
        google.state().people.len() == 3
    })
    .await;
    app.database().hurry_contact_changes(app.account).unwrap();
    app.hub.push();
    settled().await;
    app.sync().await;
    assert_eq!((google.state().people.len(), contacts().len()), (3, 3));
    let again = app.hub.import_contacts(list("No label"), file).unwrap();
    assert_eq!((again.added, again.skipped), (0, 2));
    let jonas = find("Jonas Ek");
    assert_eq!(jonas.card.birthday.as_deref(), Some("1990-05-01"));
    assert_eq!(jonas.card.addresses[0].city, "Lund");

    let file = app.hub.export_contacts(app.account, None).await.unwrap();
    assert_eq!(file.name, format!("{ADDRESS}.vcf"));
    let file = String::from_utf8(file.content).unwrap();
    assert_eq!(file.matches("BEGIN:VCARD").count(), 3);
    let file = app.hub.export_contacts(app.account, Some(list("Work")));
    let file = String::from_utf8(file.await.unwrap().content).unwrap();
    assert!(file.contains("FN:Anna Holm") && !file.contains("Jonas"));

    // Labels. The contacts of a deleted one stay.
    let change = |change| app.hub.change_contact_list(app.account, change);
    let create = |name: &str| CollectionChange::Create {
        name: name.into(),
        color: None,
    };
    change(create("Club")).await.unwrap();
    assert!(change(create("Club")).await.is_err());
    let id = list("Work");
    let name = "Job".to_owned();
    change(CollectionChange::Rename { id, name }).await.unwrap();
    let id = list("Job");
    change(CollectionChange::Delete { id }).await.unwrap();
    let id = list("No label");
    assert!(change(CollectionChange::Delete { id }).await.is_err());
    app.sync().await;
    assert_eq!(find("Anna Holm").lists, [list("No label")]);

    // Deleted here, deleted there, and a version that Google has forgotten.
    let id = jonas.id.unwrap();
    app.database().delete_contact(id, now() - 60).unwrap();
    app.hub.push();
    settled().await;
    {
        let mut state = google.state();
        let deleted = json!({ "metadata": { "deleted": true } });
        state.put_person("people/c1", &deleted);
        state.tokens_from = u64::MAX;
    }
    app.sync().await;
    let left: Vec<_> = contacts().iter().map(|c| c.card.title()).collect();
    assert_eq!(left, ["Bakery"]);
    assert_eq!((app.problem(), app.notices()), (None, String::new()));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_order_of_numbers_is_kept() {
    let google = Google::start(0).await;
    let number = |value: &str| json!({ "value": value, "type": "mobile", "metadata": {} });
    let mut main = number("+46 2");
    main["metadata"]["primary"] = json!(true);
    let names = json!([{ "givenName": "Anna" }]);
    let anna = json!({ "names": names, "phoneNumbers": [number("+46 1"), main, number("+46 3")] });
    google.state().put_person("people/c1", &anna);
    let app = App::start(&google).await;
    app.sync().await;
    let contact = || app.database().contacts().unwrap().remove(0);
    let numbers = || -> Vec<String> {
        let phones = contact().card.phones.into_iter();
        phones.map(|phone| phone.value).collect()
    };
    assert_eq!(numbers(), ["+46 2", "+46 1", "+46 3"]);

    let mut changed = contact();
    changed.card.phones.rotate_right(1);
    app.database().save_contact(&changed, now()).unwrap();
    app.hub.push();
    eventually("the order is sent", || {
        let next = app.database().next_contact_change_at(app.account);
        next.unwrap().is_none()
    })
    .await;
    let there = google.state().people["people/c1"].1["phoneNumbers"].clone();
    let there: Vec<_> = there.as_array().unwrap().clone();
    let first = json!({ "value": "+46 3", "type": "mobile",
        "metadata": { "sourcePrimary": true, "primary": true } });
    assert_eq!(there[0], first);
    assert_eq!(
        (&there[1]["value"], &there[2]["value"]),
        (&json!("+46 2"), &json!("+46 1"))
    );
    assert!(there[1]["metadata"].is_null());
    app.sync().await;
    assert_eq!(numbers(), ["+46 3", "+46 2", "+46 1"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_trash_is_emptied_for_good() {
    let google = Google::start(0).await;
    {
        let mut state = google.state();
        state.put_letter(&["INBOX"], &letter(1, "Stays"), now() - 500);
        state.put_letter(&["INBOX"], &letter(2, "Just thrown away"), now() - 400);
        state.put_letter(&["TRASH"], &letter(3, "In the trash"), now() - 300);
        // Too old to be here.
        state.put_letter(&["TRASH"], &letter(4, "Ancient"), now() - 400 * 86_400);
        state.old_sign_in = true;
    }
    let app = App::start(&google).await;
    app.sync().await;
    let refused = app.hub.empty_trash(app.account).await;
    assert!(matches!(refused, Err(Error::SignIn(_))), "{refused:?}");
    assert_eq!((app.subjects("trash").len(), app.problem()), (1, None));

    google.state().old_sign_in = false;
    let throw_away = MailChange {
        mailbox: Some("trash".into()),
        ..MailChange::default()
    };
    app.change("inbox", "Just thrown away", &throw_away);
    app.hub.empty_trash(app.account).await.unwrap();
    app.sync().await;
    assert_eq!(
        (app.subjects("trash").len(), app.subjects("inbox")),
        (0, vec!["Stays".into()])
    );
    assert_eq!(google.state().letters.len(), 1);
    // Nothing is left to delete.
    app.hub.empty_trash(app.account).await.unwrap();
    assert_eq!(app.problem(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_file_is_imported() {
    let google = Google::start(0).await;
    let app = App::start(&google).await;
    app.sync().await;
    let day = |days: i64| {
        let day = chrono::Utc::now() + chrono::TimeDelta::days(days);
        day.format("%Y%m%d").to_string()
    };
    let (first, second, third) = (day(3), day(4), day(5));
    let file = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:My clock\r\n\
         BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0530\r\n\
         TZOFFSETTO:+0530\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
         BEGIN:VEVENT\r\nUID:yoga\r\nSUMMARY:Yoga\r\nDTSTART;TZID=My clock:{first}T090000\r\n\
         DURATION:PT1H\r\nRRULE:FREQ=DAILY;COUNT=4\r\nEXDATE;TZID=My clock:{third}T090000\r\n\
         ATTENDEE:mailto:zoe@example.com\r\nEND:VEVENT\r\n\
         BEGIN:VEVENT\r\nUID:yoga\r\nSUMMARY:Late yoga\r\n\
         RECURRENCE-ID;TZID=My clock:{second}T090000\r\nDTSTART;TZID=My clock:{second}T110000\r\n\
         DTEND;TZID=My clock:{second}T120000\r\nEND:VEVENT\r\n\
         BEGIN:VEVENT\r\nUID:trip\r\nSUMMARY:Trip\r\nDTSTART;VALUE=DATE:{first}\r\n\
         DTEND;VALUE=DATE:{third}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    let id = app.calendar("Mia").id;
    let imported = app.hub.import_calendar(id, &file).await.unwrap();
    assert_eq!((imported.added, imported.skipped), (2, 0));
    let items: Vec<_> = {
        let state = google.state();
        state
            .events
            .values()
            .map(|(_, item)| item.clone())
            .collect()
    };
    let find = |title: &str| items.iter().find(|item| item["summary"] == title).unwrap();
    let series = items.iter().find(|item| item["iCalUID"] == "yoga").unwrap();
    // A zone that only the file knows gets the name of one with the same clocks.
    let zone = series["start"]["timeZone"].as_str().unwrap();
    assert!(zone.starts_with("Asia/"), "{zone}");
    let rules = json!([
        "RRULE:FREQ=DAILY;COUNT=4",
        format!("EXDATE;TZID={zone}:{third}T090000")
    ]);
    assert_eq!(series["recurrence"], rules);
    // Nobody is invited, now or later.
    assert_eq!(series["attendees"], serde_json::Value::Null);
    assert_eq!(series["description"], "Guests: zoe@example.com");
    let late = find("Late yoga");
    assert_eq!(late["recurringEventId"], series["id"]);
    assert_ne!(
        late["start"]["dateTime"],
        late["originalStartTime"]["dateTime"]
    );
    assert_eq!(
        find("Trip")["start"]["date"]
            .as_str()
            .unwrap()
            .replace('-', ""),
        first
    );
    app.sync().await;
    assert!(app.titles().contains(&"Late yoga".to_owned()));

    let again = app.hub.import_calendar(id, &file).await.unwrap();
    assert_eq!((again.added, again.skipped), (0, 2));
    assert!(app.hub.import_calendar(id, "nothing").await.is_err());
    let holidays = app.calendar("Holidays").id;
    assert!(app.hub.import_calendar(holidays, &file).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn accounts_move_to_another_device() {
    const PASSWORD: &str = "correct horse battery";
    let google = Google::start(0).await;
    let app = App::start(&google).await;
    app.database()
        .set_calendars_visible(app.account, false)
        .unwrap();
    app.database()
        .update_account(app.account, "Work", "Mia", "#123456", false)
        .unwrap();
    let file = app.hub.export_settings(PASSWORD).unwrap();
    let file = String::from_utf8(file.content).unwrap();
    assert!(!file.contains(ADDRESS));

    let directory = tempfile::tempdir().unwrap();
    let profile = Arc::new(Profile::open(directory.path()).unwrap());
    let secrets = Arc::new(MemorySecrets::default());
    let hub = Hub::new(Arc::clone(&profile), secrets, Arc::new(|_| ()));
    let hub = hub.with_google(google.endpoints());
    assert!(hub.import_settings(&file, "wrong password").is_err());
    assert!(!hub.has_google_client().unwrap());
    let imported = hub.import_settings(&file, PASSWORD).unwrap();
    assert_eq!((imported.added, imported.skipped), (1, 0));
    // It works without a new sign-in.
    hub.sync_now(true).await;
    let database = &profile.active().unwrap().database;
    let accounts = database.accounts().unwrap();
    let old = &app.database().accounts().unwrap()[0];
    let expected = Account {
        id: accounts[0].id,
        ..old.clone()
    };
    assert_eq!(accounts, [expected]);
    assert_eq!(accounts[0].label, "Work");
    let calendars = |database: &Database| database.calendars().unwrap().len();
    assert!(calendars(database) > 0);
    assert_eq!(calendars(database), calendars(app.database()));

    // What is here already is not touched.
    let id = accounts[0].id;
    database
        .update_account(id, "Mine", "Mia", "#000000", true)
        .unwrap();
    let again = hub.import_settings(&file, PASSWORD).unwrap();
    assert_eq!((again.added, again.skipped), (0, 1));
    assert_eq!(database.accounts().unwrap()[0].label, "Mine");
}

/// Not a test: keeps the server running, to try the app by hand. See the README.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs until it is stopped"]
async fn serve() {
    let google = Google::start(48_123).await;
    {
        let mut state = google.state();
        state.labels.insert("Label_1".into(), "Bills".into());
        for number in 1..=30 {
            let labels: &[&str] = match number % 6 {
                0 => &["Label_1"],
                1 => &["INBOX", "UNREAD"],
                _ => &["INBOX"],
            };
            let date = now() - i64::from(number) * 9000;
            state.put_letter(labels, &letter(number, &format!("Letter {number}")), date);
        }
        for number in 0..5_i64 {
            let start = now() / 3600 * 3600 + (number - 1) * 86_400;
            let time = |at: i64| {
                let time = chrono::DateTime::from_timestamp(at, 0).unwrap();
                json!({ "dateTime": time.to_rfc3339() })
            };
            let event = json!({ "summary": format!("Meeting {number}"), "start": time(start),
                                "end": time(start + 3600) });
            state.put_event(ADDRESS, &format!("meeting{number}"), &event);
        }
        let today = chrono::Utc::now()
            .format("%Y-%m-%dT00:00:00.000Z")
            .to_string();
        state.put_task(
            "list1",
            "call",
            &json!({ "title": "Call Ben", "due": today }),
        );
        let milk = json!({ "title": "Milk", "notes": "Two bottles" });
        state.put_task("list2", "milk", &milk);
    }
    println!("{}", google.base);
    std::future::pending::<()>().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_short_break_goes_unnoticed_and_a_long_one_is_shown() {
    let google = Google::start(0).await;
    let app = App::start(&google).await;
    let saw_problem = || {
        let events = app.events.lock().unwrap();
        events.contains(&Event::AccountsChanged)
    };

    // Each request has several attempts, so the sync does not fail at all.
    app.events.lock().unwrap().clear();
    google.state().hang_ups = 3;
    google
        .state()
        .put_letter(&["INBOX"], &letter(1, "First"), now() - 500);
    app.sync().await;
    assert_eq!(google.state().hang_ups, 0);
    assert_eq!(app.subjects("inbox"), ["First"]);
    assert_eq!((app.problem(), saw_problem()), (None, false));

    google.state().hang_ups = usize::MAX;
    app.sync().await;
    assert_eq!(app.problem(), None);
    eventually("the account is offline", || {
        app.problem()
            .is_some_and(|problem| problem == "offline:127.0.0.1 (the connection broke)")
    })
    .await;

    // Nobody has to ask for the next attempt.
    google.state().hang_ups = 0;
    google
        .state()
        .put_letter(&["INBOX"], &letter(2, "Second"), now() - 400);
    eventually("the mail arrives", || {
        app.subjects("inbox") == ["First", "Second"] && app.problem().is_none()
    })
    .await;
}
