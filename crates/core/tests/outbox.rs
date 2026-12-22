//! The outbox against a server that fails on demand.

use std::{collections::VecDeque, sync::Mutex};

use almanacc_core::{
    Error, Result,
    files::Files,
    mime,
    model::{Attachment, Draft, MailChange, Message, NewMessage, ThreadRef, mailbox},
    outbox::{Outgoing, perform},
    provider::{MailCapabilities, MailProvider, Place, Synced},
    storage::Database,
};
use async_trait::async_trait;

/// Takes the next answer for every request, or agrees when there is none.
#[derive(Default)]
struct Server {
    answers: Mutex<VecDeque<Error>>,
    /// Message-IDs in Sent.
    sent: Mutex<Vec<String>>,
    log: Mutex<Vec<String>>,
}

impl Server {
    fn answer(&self, action: String) -> Result<()> {
        self.log.lock().unwrap().push(action);
        self.answers.lock().unwrap().pop_front().map_or(Ok(()), Err)
    }

    fn fail(&self, error: Error) {
        self.answers.lock().unwrap().push_back(error);
    }

    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

#[async_trait]
impl MailProvider for Server {
    fn capabilities(&self) -> MailCapabilities {
        MailCapabilities::default()
    }

    async fn sync(&self, _: &Database, _: i64, _: &(dyn Fn() + Sync)) -> Result<Synced> {
        Ok(Synced::default())
    }

    async fn set_marks(&self, _: &Place, message: &Message) -> Result<()> {
        self.answer(format!("marks {} {}", message.unread, message.starred))
    }

    async fn move_message(
        &self,
        _: &Database,
        message: &Message,
        _: &Place,
        _: &str,
    ) -> Result<Option<Place>> {
        self.answer(format!("move {}", message.mailbox))?;
        Ok(Some((message.mailbox.clone(), 70)))
    }

    async fn delete_message(&self, place: &Place) -> Result<()> {
        self.answer(format!("delete {}/{}", place.0, place.1))
    }

    async fn send(&self, message: &Outgoing) -> Result<()> {
        self.answer(format!("send to {}", message.recipients.join(" ")))
    }

    async fn find(&self, _: &Database, _: i64, _: &str, id: &str) -> Result<Option<Place>> {
        let sent = self.sent.lock().unwrap();
        Ok(sent
            .iter()
            .any(|other| other == id)
            .then(|| ("Sent".into(), 5)))
    }

    async fn store(
        &self,
        _: &Database,
        _: i64,
        mailbox: &str,
        _: &Outgoing,
        _: &str,
    ) -> Result<Option<Place>> {
        self.answer(format!("store {mailbox}"))?;
        Ok(Some((mailbox.into(), 90)))
    }
}

struct Setup {
    database: Database,
    files: Files,
    server: Server,
    account: i64,
    _directory: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("test.sqlite")).unwrap();
        let account = database
            .ensure_account("imap", "Me", "me@example.com", "#000000")
            .unwrap();
        let folders = ["inbox", "archive", "trash", "sent", "drafts"];
        let folders: Vec<_> = folders.map(|name| (name.into(), name.into())).into();
        database.set_remote_folders(account, &folders).unwrap();
        Self {
            files: Files::open(directory.path()).unwrap(),
            server: Server::default(),
            database,
            account,
            _directory: directory,
        }
    }

    fn receive(&self, uid: u32, message_id: &str, references: &[&str]) -> i64 {
        let message = NewMessage {
            message_id: message_id.into(),
            references: references.iter().map(|id| (*id).into()).collect(),
            mailbox: "inbox".into(),
            sender_address: "zoe@example.com".into(),
            subject: message_id.into(),
            received_at: i64::from(uid),
            unread: true,
            ..NewMessage::default()
        };
        self.database
            .add_remote_messages(self.account, "inbox", vec![(uid, message)])
            .unwrap()[0]
    }

    fn change(&self, id: i64, change: MailChange) {
        let message = self.database.message(id).unwrap();
        let thread = ThreadRef {
            account_id: self.account,
            thread_id: message.thread_id,
        };
        self.database
            .change_threads(&[thread], &message.mailbox, &change)
            .unwrap();
    }

    fn move_to(&self, id: i64, mailbox: &str) {
        self.change(
            id,
            MailChange {
                mailbox: Some(mailbox.into()),
                ..MailChange::default()
            },
        );
    }

    fn write(&self) -> i64 {
        let draft = Draft {
            account_id: self.account,
            to: "Ann <ann@example.com>".into(),
            bcc: "boss@example.com".into(),
            subject: "Hi".into(),
            html: "<p>Text</p>".into(),
            ..Draft::default()
        };
        self.database.save_draft(&draft, 0).unwrap()
    }

    /// Performs what is due at `now`. Returns whether the connection worked.
    async fn push(&self, now: i64) -> bool {
        while let Some(operation) = self.database.take_operation(self.account, now).unwrap() {
            let done = perform(
                &self.database,
                &self.files,
                &self.server,
                self.account,
                &operation,
                now,
            );
            if done.await.is_err() {
                return false;
            }
        }
        true
    }

    fn mailbox(&self, id: i64) -> String {
        self.database.message(id).unwrap().mailbox
    }

    fn notices(&self) -> Vec<String> {
        let notices = self.database.take_notices().unwrap();
        notices.into_iter().map(|notice| notice.text).collect()
    }
}

fn offline() -> Error {
    Error::Offline("host".into())
}

#[tokio::test]
async fn a_change_made_offline_arrives_later_and_only_in_its_last_state() {
    let setup = Setup::new();
    let id = setup.receive(1, "a", &[]);
    setup.move_to(id, "archive");
    setup.server.fail(offline());
    assert!(!setup.push(0).await);
    setup.move_to(id, "trash");
    assert!(setup.push(100).await);

    assert_eq!(setup.server.log(), ["move archive", "move trash"]);
    assert_eq!(setup.mailbox(id), "trash");
    let place = setup.database.remote_place(id).unwrap();
    assert_eq!(place, Some(("trash".into(), 70)));
    assert_eq!(
        setup.database.next_operation_at(setup.account).unwrap(),
        None
    );
    assert!(setup.notices().is_empty());
}

#[tokio::test]
async fn a_refused_change_is_undone_and_reported() {
    let setup = Setup::new();
    let id = setup.receive(1, "a", &[]);
    setup.change(
        id,
        MailChange {
            unread: Some(false),
            ..MailChange::default()
        },
    );
    setup.move_to(id, "archive");
    setup.server.fail(Error::Refused("read-only".into()));
    setup.server.fail(Error::Refused("quota".into()));
    assert!(setup.push(0).await);

    let message = setup.database.message(id).unwrap();
    assert_eq!((message.mailbox.as_str(), message.unread), ("inbox", true));
    let notices = setup.notices();
    assert!(notices[0].contains("read-only") && notices[1].contains("quota"));
}

#[tokio::test]
async fn an_unclear_error_ends_in_a_rollback_after_some_attempts() {
    let setup = Setup::new();
    let id = setup.receive(1, "a", &[]);
    setup.move_to(id, "archive");
    for _ in 0..8 {
        setup.server.fail(Error::Provider("busy".into()));
    }
    for hour in 0..7 {
        setup.push(hour * 3600).await;
        assert_eq!(setup.mailbox(id), "archive");
    }
    setup.push(7 * 3600).await;
    assert_eq!(setup.mailbox(id), "inbox");
    assert_eq!(setup.notices().len(), 1);
}

#[tokio::test]
async fn a_message_leaves_once_and_is_kept_in_sent() {
    let setup = Setup::new();
    let id = setup.write();
    setup.push(20).await;
    setup.database.queue_draft(id, "x@y", 30, 40).unwrap();
    assert_eq!(setup.mailbox(id), "outbox");
    setup.push(30).await;
    assert_eq!(setup.server.log(), ["store drafts", "delete drafts/90"]);
    setup.push(40).await;
    assert_eq!(setup.mailbox(id), "sent");
    setup.push(50).await;
    assert_eq!(
        setup.server.log(),
        ["send to ann@example.com boss@example.com", "store sent"]
    );
    setup.push(9999).await;
    assert!(setup.server.log().is_empty());
}

#[tokio::test]
async fn sending_can_be_cancelled_until_it_starts() {
    let setup = Setup::new();
    let id = setup.write();
    setup.database.queue_draft(id, "x@y", 0, 10).unwrap();
    assert!(setup.database.cancel_send(id, 5).unwrap());
    assert_eq!(setup.mailbox(id), "drafts");
    setup.database.queue_draft(id, "x@y", 5, 10).unwrap();
    setup.database.take_operation(setup.account, 10).unwrap();
    assert!(!setup.database.cancel_send(id, 10).unwrap());
}

#[tokio::test]
async fn an_unconfirmed_message_is_never_sent_again() {
    // The server got the message, but its answer was lost.
    let setup = Setup::new();
    let id = setup.write();
    setup.database.queue_draft(id, "x@y", 0, 0).unwrap();
    setup.server.fail(Error::Unconfirmed);
    setup.push(0).await;
    assert_eq!(setup.mailbox(id), "outbox");
    setup.server.sent.lock().unwrap().push("x@y".into());
    setup.push(1000).await;
    assert_eq!(setup.mailbox(id), "sent");

    // Nobody knows whether the server got this one.
    let other = setup.write();
    setup.database.queue_draft(other, "z@y", 0, 0).unwrap();
    setup.server.fail(Error::Unconfirmed);
    setup.push(2000).await;
    setup.push(9000).await;
    assert_eq!(setup.mailbox(other), "drafts");
    assert_eq!(setup.notices().len(), 1);

    let log = setup.server.log();
    let sends = log.iter().filter(|line| line.starts_with("send")).count();
    assert_eq!(sends, 2, "{log:?}");
}

#[tokio::test]
async fn a_restart_while_sending_counts_as_unconfirmed() {
    let setup = Setup::new();
    let id = setup.write();
    setup.database.queue_draft(id, "x@y", 0, 0).unwrap();
    let operation = setup
        .database
        .take_operation(setup.account, 0)
        .unwrap()
        .unwrap();
    setup.database.set_uncertain(&operation, true).unwrap();
    setup.database.release_operations(setup.account).unwrap();
    setup.push(1).await;
    assert!(
        !setup
            .server
            .log()
            .iter()
            .any(|line| line.starts_with("send"))
    );
    assert_eq!(setup.mailbox(id), "drafts");
}

#[tokio::test]
async fn an_offline_message_waits_and_a_refused_one_returns_to_drafts() {
    let setup = Setup::new();
    let id = setup.write();
    setup.database.queue_draft(id, "x@y", 0, 0).unwrap();
    setup.server.fail(offline());
    assert!(!setup.push(0).await);
    assert_eq!(setup.mailbox(id), "outbox");
    setup.server.fail(Error::Refused("no such user".into()));
    setup.push(100).await;
    assert_eq!(setup.mailbox(id), "drafts");
    assert!(setup.notices()[0].contains("no such user"));
}

#[test]
fn sync_does_not_overwrite_waiting_changes() {
    let setup = Setup::new();
    let id = setup.receive(1, "a", &[]);
    setup.change(
        id,
        MailChange {
            starred: Some(true),
            ..MailChange::default()
        },
    );
    let mut known = setup
        .database
        .known_messages(setup.account, "inbox")
        .unwrap()[&1];
    known.starred = false;
    assert_eq!(setup.database.apply_remote_marks(&[known]).unwrap(), 0);
    assert!(setup.database.message(id).unwrap().starred);
}

#[test]
fn threads_grow_together_from_references_in_any_order() {
    let setup = Setup::new();
    let first = setup.receive(1, "a", &[]);
    let third = setup.receive(3, "c", &["b"]);
    let thread = |id| setup.database.message(id).unwrap().thread_id;
    assert_ne!(thread(first), thread(third));
    let second = setup.receive(2, "b", &["a"]);
    assert_eq!(thread(first), thread(third));
    assert_eq!(thread(first), thread(second));
    assert_ne!(thread(first), thread(setup.receive(4, "d", &[])));
}

#[test]
fn a_moved_message_is_recognized_and_a_copy_to_oneself_is_not_mixed_up() {
    let setup = Setup::new();
    let id = setup.receive(1, "a", &[]);
    setup.database.set_remote_place(id, None, false).unwrap();
    setup.move_to(id, "archive");
    let copy = |mailbox: &str| NewMessage {
        message_id: "a".into(),
        mailbox: mailbox.into(),
        ..NewMessage::default()
    };
    let add = |path: &str| {
        setup
            .database
            .add_remote_messages(setup.account, path, vec![(9, copy(path))])
            .unwrap()
    };
    assert!(add("archive").is_empty());
    let place = setup.database.remote_place(id).unwrap();
    assert_eq!(place, Some(("archive".into(), 9)));
    assert_eq!(add("sent").len(), 1);
}

#[test]
fn search_understands_operators() {
    let setup = Setup::new();
    setup.receive(1, "alpha", &[]);
    let starred = setup.receive(2, "beta", &[]);
    setup.change(
        starred,
        MailChange {
            starred: Some(true),
            unread: Some(false),
            ..MailChange::default()
        },
    );
    let trashed = setup.receive(3, "gamma", &[]);
    setup.move_to(trashed, "trash");
    for (query, count) in [
        ("from:zoe", 2),
        ("from:alpha", 0),
        ("subject:alp", 1),
        ("is:unread", 1),
        ("is:starred from:zoe", 1),
        ("in:trash", 1),
        ("in:inbox", 2),
        ("before:2000-01-01", 2),
        ("after:2000-01-01", 0),
        ("has:attachment", 0),
        ("subject:\"beta\" is:read", 1),
    ] {
        let found = setup.database.search(query, 10).unwrap();
        assert_eq!(found.len(), count, "{query}");
    }
}

#[test]
fn a_composed_message_reads_back_the_same() {
    let setup = Setup::new();
    let question = setup.receive(1, "question@x", &["root@x"]);
    let file = setup.files.add_draft_file("abc", b"content").unwrap();
    let pixel = "iVBORw0KGgo=";
    let draft = Draft {
        account_id: setup.account,
        to: "Анна Иванова <anna@example.com>, bob@example.com".into(),
        bcc: "boss@example.com".into(),
        subject: "Счёт №5\r\nBcc: evil@example.com".into(),
        html: format!(
            "<p>Привет &amp; пока</p><img src=\"data:image/png;base64,{pixel}\"><p>2</p>"
        ),
        attachments: vec![Attachment {
            name: "отчёт.pdf".into(),
            size: 7,
            file: Some(file),
            ..Attachment::default()
        }],
        quoted_id: Some(question),
        ..Draft::default()
    };
    let id = setup.database.save_draft(&draft, 1_700_000_000).unwrap();
    setup
        .database
        .queue_draft(id, "new@x", 1_700_000_000, 0)
        .unwrap();
    let outgoing = mime::compose(&setup.database, &setup.files, id).unwrap();
    assert_eq!(outgoing.recipients.len(), 3);
    assert!(!String::from_utf8_lossy(&outgoing.raw).contains("boss@"));

    let parsed = mime::parse(&outgoing.raw).unwrap();
    assert_eq!(parsed.message_id, "new@x");
    assert_eq!(parsed.references, ["root@x", "question@x"]);
    assert_eq!(
        parsed.recipients,
        "Анна Иванова <anna@example.com>, bob@example.com"
    );
    assert!(parsed.subject.starts_with("Счёт №5"));
    assert_eq!(parsed.received_at, 1_700_000_000);
    assert!(parsed.body_html.contains("Привет &amp; пока"));
    assert_eq!(parsed.attachments.len(), 2);
    let image = parsed.attachments[0].content_id.as_deref().unwrap();
    assert!(parsed.body_html.contains(&format!("cid:{image}")));
    let image = mime::inline_image(&outgoing.raw, image).unwrap();
    assert_eq!((image.kind.as_str(), image.content.len()), ("image/png", 8));
    assert_eq!(parsed.attachments[1].name, "отчёт.pdf");
    let content = mime::attachment_content(&outgoing.raw, &parsed.attachments[1], 1).unwrap();
    assert_eq!(content.content, b"content");
    assert_eq!(
        mime::parse(&outgoing.own_copy).unwrap().bcc,
        "boss@example.com"
    );
    assert_eq!(setup.mailbox(id), mailbox::OUTBOX);

    // The copy for Sent has the same links and the quote only once.
    let account = setup.account;
    let operation = setup.database.take_operation(account, 1_700_000_000);
    let operation = operation.unwrap().unwrap();
    setup
        .database
        .mark_delivered(account, &operation, 1_700_000_001)
        .unwrap();
    let copy = mime::compose(&setup.database, &setup.files, id).unwrap();
    let copy = mime::parse(&copy.own_copy).unwrap();
    assert_eq!(copy.references, parsed.references);
    assert_eq!(copy.body_html.matches("<blockquote>").count(), 1);
}
