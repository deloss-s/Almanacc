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
        Calendar, CollectionChange, Draft, Event as Appointment, EventTime, FolderChange,
        MailChange, Task, ThreadRef,
    },
    storage::Database,
    sync::now,
};
use almanacc_providers::{
    hub::{Event, Hub},
    profile::{Profile, Store},
    secrets::MemorySecrets,
};
use fake::{ADDRESS, CLIENT, Google};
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
        reminder_minutes: Some(10),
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
    assert_eq!(event.reminder_minutes, Some(30));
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

    // Mail off: it is hidden, and nobody asks Google for it.
    app.hub
        .switch_services(app.account, false, true, true)
        .unwrap();
    google.state().requests.clear();
    app.sync().await;
    assert!(app.subjects("inbox").is_empty() && app.titles() == ["Party"]);
    let asked = google.state().requests.clone();
    assert!(!asked.is_empty() && !asked.iter().any(|line| line.contains("/gmail/")));
    app.hub
        .switch_services(app.account, true, false, true)
        .unwrap();
    assert!(app.subjects("inbox") == ["First"] && app.titles().is_empty());

    // The user allows only the calendar.
    google.state().scopes = "openid email https://www.googleapis.com/auth/calendar".into();
    let again = app.hub.sign_in_google(Some(app.account), "", &browse).await;
    again.unwrap();
    let account = &app.database().accounts().unwrap()[0];
    assert_eq!((account.mail, account.calendar), (None, Some(false)));
    assert_eq!(account.tasks, None);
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
