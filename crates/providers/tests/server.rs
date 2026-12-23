//! Ordinary mail use with a real IMAP server, including going offline and back.
//!
//! Needs Dovecot: `ALMANACC_DOVECOT=/path/to/dovecot cargo test -p almanacc-providers`. Without
//! the variable, these tests do nothing.

#[allow(dead_code)]
mod support;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use almanacc_core::{
    Error,
    model::{
        Attachment, Draft, FolderChange, MailChange, MailSettings, Security, Server, ThreadRef,
    },
    storage::Database,
};
use almanacc_providers::{
    hub::{AccountInput, Event, Hub},
    profile::{Profile, Store},
    secrets::MemorySecrets,
};
use async_imap::{Client, Session};
use support::{Dovecot, Network, PASSWORD};
use tokio::{net::TcpStream, time::sleep};

/// The user's other mail app, connected directly to the server.
struct Other(Session<TcpStream>);

impl Other {
    async fn connect(port: u16, user: &str) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut client = Client::new(stream);
        client.read_response().await.unwrap();
        let session = client.login(user, PASSWORD).await;
        Self(session.map_err(|(error, _)| error).unwrap())
    }

    async fn put(&mut self, folder: &str, raw: &str) {
        self.0.append(folder, None, None, raw).await.unwrap();
    }

    async fn count(&mut self, folder: &str, criteria: &str) -> usize {
        self.0.select(folder).await.unwrap();
        self.0.uid_search(criteria).await.unwrap().len()
    }

    async fn run(&mut self, folder: &str, command: &str) {
        self.0.select(folder).await.unwrap();
        self.0.run_command_and_check_ok(command).await.unwrap();
    }
}

fn mail(id: &str, subject: &str, more: &str, body: &str) -> String {
    // Every message is a little newer than the one before.
    static COUNT: AtomicI64 = AtomicI64::new(0);
    let age = 3600 - COUNT.fetch_add(1, Ordering::SeqCst);
    let date = (chrono::Utc::now() - chrono::TimeDelta::seconds(age)).to_rfc2822();
    format!(
        "From: Zoe <zoe@example.com>\r\nTo: me@example.com\r\nDate: {date}\r\n\
         Message-ID: <{id}@example.com>\r\nSubject: {subject}\r\n{more}\r\n{body}\r\n"
    )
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

struct App {
    hub: Hub,
    store: Arc<Store>,
    events: Arc<Mutex<Vec<Event>>>,
    account: i64,
    _directory: tempfile::TempDir,
}

fn settings(network: &Network, user: &str) -> MailSettings {
    MailSettings {
        login: user.into(),
        incoming: Server {
            host: "localhost".into(),
            port: network.imap,
            security: Security::Tls,
            certificate: None,
        },
        outgoing: Server {
            host: "localhost".into(),
            port: network.smtp,
            security: Security::StartTls,
            certificate: None,
        },
        days: 90,
        ..MailSettings::default()
    }
}

impl App {
    /// Adds an account the way a user with a self-signed server does it.
    async fn start(network: &Network, user: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let profile = Arc::new(Profile::open(directory.path()).unwrap());
        let events = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&events);
        let hub = Hub::new(
            Arc::clone(&profile),
            Arc::new(MemorySecrets::default()),
            Arc::new(move |event| log.lock().unwrap().push(event)),
        );
        let mut input = AccountInput {
            id: None,
            kind: "imap".into(),
            label: String::new(),
            name: "Me".into(),
            address: format!("{user}@example.com"),
            color: "#000000".into(),
            notify: true,
            settings: settings(network, user),
            password: Some("wrong".into()),
        };
        // Neither server is trusted until the user has agreed to its certificate.
        for _ in 0..2 {
            let refused = hub.save_account(input.clone()).await;
            match refused {
                Err(Error::Certificate { fingerprint, .. }) => {
                    input.settings.incoming.certificate = Some(fingerprint);
                }
                Err(Error::SignIn(_)) => break,
                other => panic!("{other:?}"),
            }
        }
        input.password = Some(PASSWORD.into());
        match hub.save_account(input.clone()).await {
            Err(Error::Certificate { fingerprint, .. }) => {
                input.settings.outgoing.certificate = Some(fingerprint);
            }
            other => panic!("{other:?}"),
        }
        assert!(
            profile
                .active()
                .unwrap()
                .database
                .accounts()
                .unwrap()
                .is_empty()
        );
        let account = hub.save_account(input).await.unwrap();
        Self {
            store: Arc::clone(profile.active().unwrap()),
            hub,
            events,
            account,
            _directory: directory,
        }
    }

    fn database(&self) -> &Database {
        &self.store.database
    }

    fn subjects(&self, mailbox: &str) -> Vec<String> {
        let found = self
            .database()
            .conversations(mailbox, None, 200, 0)
            .unwrap();
        found.into_iter().map(|found| found.subject).collect()
    }

    fn id(&self, mailbox: &str, subject: &str) -> i64 {
        let found = self
            .database()
            .conversations(mailbox, None, 200, 0)
            .unwrap();
        let found = found.iter().find(|found| found.subject == subject);
        found.expect(subject).message_id
    }

    fn change(&self, mailbox: &str, subject: &str, change: &MailChange) {
        let message = self.database().message(self.id(mailbox, subject)).unwrap();
        let thread = ThreadRef {
            account_id: self.account,
            thread_id: message.thread_id,
        };
        self.database()
            .change_threads(&[thread], mailbox, change)
            .unwrap();
        self.hub.push();
    }

    fn move_to(&self, mailbox: &str, subject: &str, target: &str) {
        let change = MailChange {
            mailbox: Some(target.into()),
            ..MailChange::default()
        };
        self.change(mailbox, subject, &change);
    }

    async fn idle(&self) {
        eventually("the outbox is empty", || {
            let next = self.database().next_operation_at(self.account).unwrap();
            next.is_none()
        })
        .await;
    }

    fn write(&self, to: &str, subject: &str) -> i64 {
        let draft = Draft {
            account_id: self.account,
            to: to.into(),
            subject: subject.into(),
            html: "<p>Hello</p>".into(),
            ..Draft::default()
        };
        self.database()
            .save_draft(&draft, almanacc_core::sync::now())
            .unwrap()
    }

    fn send(&self, id: i64) {
        let message_id = almanacc_core::outbox::new_message_id("me@example.com");
        let now = almanacc_core::sync::now();
        self.database()
            .queue_draft(id, &message_id, now, now)
            .unwrap();
        self.hub.push();
    }
}

/// A server and network of its own for each test, so that they can run at the same time.
async fn servers() -> Option<(Dovecot, Network)> {
    let Some(server) = Dovecot::start().await else {
        eprintln!("skipped: ALMANACC_DOVECOT is not set");
        return None;
    };
    let network = Network::start(server.port).await;
    Some((server, network))
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_and_changing() {
    let Some((server, network)) = servers().await else {
        return;
    };
    let mut other = Other::connect(server.port, "ann").await;
    other.0.create("&BBAEQARFBDgEMg-").await.unwrap();
    for number in 0..60 {
        let id = format!("a{number}");
        other
            .put("INBOX", &mail(&id, &format!("Mail {number}"), "", "Body"))
            .await;
    }
    let reference = "References: <a1@example.com>\r\n";
    other
        .put("INBOX", &mail("r1", "Re: Mail 1", reference, "Answer"))
        .await;

    let app = App::start(&network, "ann").await;
    eventually("the first sync", || app.subjects("inbox").len() == 60).await;
    let folders = app.database().folders().unwrap();
    assert!(folders.is_empty(), "{folders:?}");
    let answered = app
        .database()
        .message(app.id("inbox", "Re: Mail 1"))
        .unwrap();
    let thread = ThreadRef {
        account_id: app.account,
        thread_id: answered.thread_id,
    };
    assert_eq!(app.database().thread(&thread, "inbox").unwrap().len(), 2);
    app.hub.sync_now(true).await;
    let news = |event: &Event| matches!(event, Event::NewMail { .. });
    assert!(!app.events.lock().unwrap().iter().any(news));

    // The server announces new mail by itself.
    sleep(Duration::from_millis(500)).await;
    other.put("INBOX", &mail("n1", "News", "", "Body")).await;
    eventually("new mail arrives without asking", || {
        app.subjects("inbox").contains(&"News".into())
    })
    .await;
    eventually("a notification", || {
        app.events.lock().unwrap().iter().any(news)
    })
    .await;

    // From here to the server. The archive folder has a Russian name.
    let read = MailChange {
        unread: Some(false),
        starred: Some(true),
        ..MailChange::default()
    };
    app.change("inbox", "Mail 5", &read);
    app.move_to("inbox", "Mail 6", "archive");
    app.move_to("inbox", "Mail 7", "trash");
    app.move_to("inbox", "Mail 8", "spam");
    app.idle().await;
    assert_eq!(other.count("INBOX", "SEEN FLAGGED").await, 1);
    assert_eq!(
        other.count("&BBAEQARFBDgEMg-", "SUBJECT \"Mail 6\"").await,
        1
    );
    assert_eq!(other.count("Trash", "ALL").await, 1);
    assert_eq!(other.count("Junk", "ALL").await, 1);
    app.hub.sync_now(true).await;
    assert_eq!(app.subjects("archive"), ["Mail 6"]);

    // Undo right after the move.
    app.move_to("trash", "Mail 7", "inbox");
    app.idle().await;
    assert_eq!(other.count("INBOX", "SUBJECT \"Mail 7\"").await, 1);

    // From the server to here.
    other.run("INBOX", "STORE 1:3 +FLAGS (\\Seen)").await;
    other.run("INBOX", "STORE 10 +FLAGS (\\Deleted)").await;
    other.run("INBOX", "EXPUNGE").await;
    other.run("INBOX", "MOVE 1 Trash").await;
    app.hub.sync_now(true).await;
    let unread = |subject| {
        let id = app.id("inbox", subject);
        app.database().message(id).unwrap().unread
    };
    assert!(!unread("Mail 2") && unread("Mail 20"));
    assert_eq!(app.subjects("trash"), ["Mail 0"]);
    let total = other.count("INBOX", "ALL").await;
    let known = app.database().known_messages(app.account, "INBOX").unwrap();
    assert_eq!(known.len(), total);
    assert!(app.database().take_notices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sending() {
    let Some((server, network)) = servers().await else {
        return;
    };
    let mut other = Other::connect(server.port, "bob").await;
    let app = App::start(&network, "bob").await;
    app.hub.sync_now(true).await;

    // A draft appears on the server, in one version only.
    let id = app.write("ann@example.com", "First");
    app.hub.push();
    app.idle().await;
    let mut draft = app.database().draft(id).unwrap();
    draft.html = "<p>Better</p>".into();
    let file = app
        .store
        .files
        .add_draft_file("f1", b"file content")
        .unwrap();
    draft.attachments = vec![Attachment {
        name: "a.txt".into(),
        size: 12,
        file: Some(file),
        ..Attachment::default()
    }];
    app.database()
        .save_draft(&draft, almanacc_core::sync::now())
        .unwrap();
    app.hub.push();
    app.idle().await;
    assert_eq!(other.count("Drafts", "NOT DELETED").await, 1);
    assert_eq!(other.count("Drafts", "BODY Better").await, 1);

    app.send(id);
    eventually("the message is sent", || app.subjects("sent") == ["First"]).await;
    app.idle().await;
    assert_eq!(other.count("Drafts", "NOT DELETED").await, 0);
    assert_eq!(other.count("Sent Messages", "SEEN SUBJECT First").await, 1);
    app.hub.sync_now(true).await;
    assert_eq!(app.subjects("sent"), ["First"]);
    let (recipients, raw) = network.sink.received.lock().unwrap()[0].clone();
    assert_eq!(recipients, ["ann@example.com"]);
    assert!(raw.contains("Better") && raw.contains("a.txt"));
    let content = app.hub.attachment(id, 0).await.unwrap();
    assert_eq!(content.content, b"file content");

    // A forwarded attachment is taken from the original on the server.
    let multipart = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n";
    let body = "--b\r\nContent-Type: text/plain\r\n\r\nSee file\r\n--b\r\n\
                Content-Type: text/csv\r\nContent-Disposition: attachment; filename=t.csv\r\n\r\n\
                1,2\r\n--b--";
    other
        .put("INBOX", &mail("f1", "Table", multipart, body))
        .await;
    app.hub.sync_now(true).await;
    let original = app.id("inbox", "Table");
    let mut forwarded = app.database().message(original).unwrap().attachments;
    assert_eq!(forwarded[0].name, "t.csv");
    forwarded[0].source = Some(almanacc_core::model::AttachmentSource {
        message: original,
        index: 0,
    });
    let id = app.write("ann@example.com", "Forwarded");
    let mut draft = app.database().draft(id).unwrap();
    draft.attachments = forwarded;
    app.database()
        .save_draft(&draft, almanacc_core::sync::now())
        .unwrap();
    app.send(id);
    eventually("it is sent", || app.subjects("sent").len() == 2).await;
    let (_, raw) = network.sink.received.lock().unwrap()[1].clone();
    assert!(raw.contains("t.csv"));

    // A refused recipient brings the message back.
    let id = app.write("nobody@example.com", "Wrong");
    app.send(id);
    eventually("a notice", || {
        let notices = app.database().take_notices().unwrap();
        notices
            .iter()
            .any(|notice| notice.text.contains("no such user"))
    })
    .await;
    assert_eq!(app.subjects("drafts"), ["Wrong"]);

    // The server takes the message but its answer is lost.
    let before = network.sink.received.lock().unwrap().len();
    network.sink.hang_up.store(true, Ordering::SeqCst);
    let id = app.write("ann@example.com", "Unclear");
    app.send(id);
    eventually("the message is taken", || {
        network.sink.received.lock().unwrap().len() == before + 1
    })
    .await;
    eventually("the user is told", || {
        !app.database().take_notices().unwrap().is_empty()
    })
    .await;
    assert_eq!(network.sink.received.lock().unwrap().len(), before + 1);
    assert_eq!(app.database().message(id).unwrap().mailbox, "drafts");
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_folders() {
    let Some((server, network)) = servers().await else {
        return;
    };
    let mut other = Other::connect(server.port, "kim").await;
    other.0.create("Work").await.unwrap();
    other.0.create("Work/Old").await.unwrap();
    other.0.create("Workshop").await.unwrap();
    other.put("Work", &mail("k1", "Plan", "", "Body")).await;
    other
        .put("Work/Old", &mail("k2", "Report", "", "Body"))
        .await;
    other.put("INBOX", &mail("k3", "Letter", "", "Body")).await;
    let app = App::start(&network, "kim").await;
    eventually("the first sync", || {
        app.subjects("folder:Work/Old") == ["Report"] && app.subjects("folder:Work") == ["Plan"]
    })
    .await;
    app.hub.sync_now(true).await;
    let folders = || -> Vec<String> {
        let folders = app.database().folders().unwrap();
        folders.into_iter().map(|folder| folder.name).collect()
    };
    let change = |change| app.hub.change_folder(app.account, change);

    let create = |name: &str| FolderChange::Create { name: name.into() };
    change(create("Поездки/Рим & Ко")).await.unwrap();
    assert!(folders().contains(&"Поездки/Рим & Ко".into()));
    assert!(change(create("workshop")).await.is_err());
    app.move_to("inbox", "Letter", "folder:Поездки/Рим & Ко");
    app.idle().await;

    // Nothing has to be downloaded again, and a move that waits still arrives.
    let plan = app.id("folder:Work", "Plan");
    app.move_to("folder:Work/Old", "Report", "folder:Work");
    let rename = FolderChange::Rename {
        name: "Work".into(),
        to: "Работа".into(),
    };
    change(rename).await.unwrap();
    let names = folders();
    assert!(names.contains(&"Работа".into()) && names.contains(&"Работа/Old".into()));
    assert!(names.contains(&"Workshop".into()) && !names.contains(&"Work".into()));
    app.idle().await;
    app.hub.sync_now(true).await;
    assert_eq!(app.id("folder:Работа", "Plan"), plan);
    assert_eq!(app.subjects("folder:Работа"), ["Report", "Plan"]);
    assert_eq!(other.count("&BCAEMAQxBD4EQgQw-", "ALL").await, 2);

    // The mail of a deleted folder is in the trash, and the folder inside it stays.
    let delete = FolderChange::Delete {
        name: "Работа".into(),
    };
    change(delete).await.unwrap();
    app.hub.sync_now(true).await;
    let names = folders();
    assert!(
        !names.contains(&"Работа".into()) && names.contains(&"Работа/Old".into()),
        "{names:?}"
    );
    assert_eq!(app.subjects("trash"), ["Report", "Plan"]);
    assert_eq!(other.count("Trash", "ALL").await, 2);
    // An empty one.
    let delete = FolderChange::Delete {
        name: "Workshop".into(),
    };
    change(delete).await.unwrap();
    assert!(!folders().contains(&"Workshop".into()));
    assert_eq!(app.database().accounts().unwrap()[0].problem, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn emptying_the_trash() {
    let Some((server, network)) = servers().await else {
        return;
    };
    let mut other = Other::connect(server.port, "tom").await;
    for (folder, subject) in [("INBOX", "Stays"), ("INBOX", "Goes"), ("Trash", "Old")] {
        other.put(folder, &mail(subject, subject, "", "Body")).await;
    }
    let app = App::start(&network, "tom").await;
    eventually("the first sync", || {
        app.subjects("inbox").len() == 2 && app.subjects("trash").len() == 1
    })
    .await;
    app.hub.sync_now(true).await;
    app.move_to("inbox", "Goes", "trash");
    app.hub.empty_trash(app.account).await.unwrap();
    assert!(app.subjects("trash").is_empty());
    assert_eq!(other.count("Trash", "ALL").await, 0);
    assert_eq!(other.count("INBOX", "ALL").await, 1);
    app.hub.sync_now(true).await;
    app.hub.empty_trash(app.account).await.unwrap();
    assert_eq!(app.subjects("inbox"), ["Stays"]);
    assert!(app.subjects("trash").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn going_offline() {
    let Some((server, network)) = servers().await else {
        return;
    };
    let mut other = Other::connect(server.port, "eve").await;
    for number in 0..5 {
        let id = format!("e{number}");
        other
            .put("INBOX", &mail(&id, &format!("Mail {number}"), "", "Body"))
            .await;
    }
    let app = App::start(&network, "eve").await;
    eventually("the first sync", || app.subjects("inbox").len() == 5).await;
    app.hub.sync_now(true).await;

    network.set_online(false);
    app.move_to("inbox", "Mail 1", "archive");
    let sent = network.sink.received.lock().unwrap().len();
    let id = app.write("ann@example.com", "Written offline");
    app.send(id);
    eventually("the account is offline", || {
        app.database().accounts().unwrap()[0]
            .problem
            .as_ref()
            .is_some_and(|problem| problem.starts_with("offline:"))
    })
    .await;
    assert_eq!(app.subjects("outbox"), ["Written offline"]);
    assert_eq!(app.subjects("archive"), ["Mail 1"]);
    other
        .put("INBOX", &mail("e9", "Meanwhile", "", "Body"))
        .await;

    // The app is started again while there is still no network.
    app.hub.restart().unwrap();
    sleep(Duration::from_millis(500)).await;
    assert_eq!(app.subjects("outbox"), ["Written offline"]);

    network.set_online(true);
    app.hub.sync_now(true).await;
    eventually("everything is sent", || {
        app.subjects("sent") == ["Written offline"]
    })
    .await;
    app.idle().await;
    assert_eq!(network.sink.received.lock().unwrap().len(), sent + 1);
    assert_eq!(other.count("Archive", "ALL").await, 1);
    eventually("missed mail", || {
        app.subjects("inbox").contains(&"Meanwhile".into())
    })
    .await;
    assert_eq!(app.database().accounts().unwrap()[0].problem, None);
    assert!(app.database().take_notices().unwrap().is_empty());

    // A short break. New mail must still arrive without asking.
    sleep(Duration::from_millis(1500)).await;
    network.set_online(false);
    sleep(Duration::from_millis(200)).await;
    network.set_online(true);
    other
        .put("INBOX", &mail("e10", "After the break", "", "Body"))
        .await;
    eventually("new mail after a break", || {
        app.subjects("inbox").contains(&"After the break".into())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn older_mail_and_large_messages() {
    let Some((server, network)) = servers().await else {
        return;
    };
    let mut other = Other::connect(server.port, "ida").await;
    for number in 0..70 {
        let raw = mail(
            &format!("o{number}"),
            &format!("Old {number}"),
            "",
            "Xylophone",
        );
        let old = "\"01-Jan-2020 10:00:00 +0000\"";
        let raw = raw.replace(&chrono::Utc::now().format("%Y").to_string(), "2020");
        other.0.append("INBOX", None, Some(old), raw).await.unwrap();
    }
    let multipart = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n";
    let data = "QUJD".repeat(19).to_owned() + "\r\n";
    let body = format!(
        "--b\r\nContent-Type: text/html\r\n\r\n<p>Big</p>\r\n--b\r\nContent-Type: application/pdf\r\n\
         Content-Transfer-Encoding: base64\r\nContent-Disposition: attachment; \
         filename=\"big.pdf\"\r\n\r\n{}--b\r\nContent-Type: image/png; name=\"second.png\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\nQUJD\r\n--b--",
        data.repeat(15_000)
    );
    other
        .put("INBOX", &mail("big", "Big", multipart, &body))
        .await;

    let app = App::start(&network, "ida").await;
    eventually("recent mail", || app.subjects("inbox") == ["Big"]).await;
    app.hub.sync_now(true).await;
    assert_eq!(app.subjects("inbox"), ["Big"]);
    let id = app.id("inbox", "Big");
    let attachments = app.database().message(id).unwrap().attachments;
    let names: Vec<_> = attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["big.pdf", "second.png"]);
    let expected = 15_000 * 57;
    assert!(attachments[0].size.abs_diff(expected) < 3000);
    let content = app.hub.attachment(id, 0).await.unwrap().content;
    assert_eq!(content.len() as u64, expected);
    assert_eq!(app.hub.attachment(id, 1).await.unwrap().content, b"ABC");

    assert_eq!(app.hub.search("subject:\"Old 12\"").await.unwrap(), 1);
    let found = app.database().search("subject:\"Old 12\"", 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(app.hub.load_older(None, "inbox").await.unwrap(), 50);
    assert_eq!(app.hub.load_older(None, "inbox").await.unwrap(), 19);
    assert_eq!(app.hub.load_older(None, "inbox").await.unwrap(), 0);
    assert_eq!(app.subjects("inbox").len(), 71);

    app.hub.remove_account(app.account).unwrap();
    assert!(app.subjects("inbox").is_empty());
    assert_eq!(other.count("INBOX", "ALL").await, 71);
}
