//! Generated data, so that the app can be developed and reviewed without accounts.

use std::sync::{Mutex, PoisonError};

use almanacc_core::{
    Error, Result,
    model::{
        Attachment, Card, Contact, Detail, Event, EventTime, FolderChange, NewMessage, Task,
        mailbox,
    },
    provider::{MailCapabilities, MailProvider, Synced},
    storage::Database,
    sync,
};
use async_trait::async_trait;
use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};

use crate::series;

pub const KIND: &str = "demo";

/// Increase after changing the generated data. Existing demo data is then created again.
const DATA_VERSION: &str = "8";
const VERSION_KEY: &str = "demo_data_version";

const HOUR: i64 = 3600;
/// How many ordinary threads each account starts with.
const THREADS: u64 = 90;

struct DemoAccount {
    name: &'static str,
    address: &'static str,
    color: &'static str,
    folders: &'static [&'static str],
}

const ACCOUNTS: &[DemoAccount] = &[
    DemoAccount {
        name: "Personal",
        address: "alex@example.com",
        color: "#0b57d0",
        folders: &["Receipts", "Travel"],
    },
    DemoAccount {
        name: "Work",
        address: "alex@work.example",
        color: "#1e8e3e",
        folders: &["Projects"],
    },
];

struct Topic {
    sender: (&'static str, &'static str),
    subject: &'static str,
    text: &'static [&'static str],
    folder: Option<&'static str>,
    attachment: Option<(&'static str, u64)>,
}

const PERSONAL: &[Topic] = &[
    Topic {
        sender: ("Maya Lindqvist", "maya@example.com"),
        subject: "Dinner on Friday",
        text: &[
            "Does half past seven still work for you?",
            "I can book the table today.",
        ],
        folder: None,
        attachment: None,
    },
    Topic {
        sender: ("City Library", "notices@library.example"),
        subject: "Your books are due next week",
        text: &[
            "Two items are due on Tuesday.",
            "You can renew them online.",
        ],
        folder: None,
        attachment: None,
    },
    Topic {
        sender: ("Northwind Rail", "tickets@rail.example"),
        subject: "Your ticket to Gothenburg",
        text: &[
            "Coach 4, seat 32.",
            "The platform is announced 20 minutes before departure.",
        ],
        folder: Some("Travel"),
        attachment: Some(("Ticket.pdf", 184_320)),
    },
    Topic {
        sender: ("Анна Смирнова", "anna@example.org"),
        subject: "Фотографии с выходных",
        text: &[
            "Наконец разобрала снимки с озера.",
            "Лучшие отправляю во вложении.",
        ],
        folder: None,
        attachment: Some(("lake.zip", 48_234_496)),
    },
    Topic {
        sender: ("Home Server", "alerts@home.example"),
        subject: "Backup finished",
        text: &[
            "All volumes were copied.",
            "The next backup starts on Sunday at 03:00.",
        ],
        folder: None,
        attachment: None,
    },
    Topic {
        sender: ("Green Grocer", "orders@grocer.example"),
        subject: "Receipt for your order",
        text: &[
            "Thank you for shopping with us.",
            "Your order arrives between 18:00 and 20:00.",
        ],
        folder: Some("Receipts"),
        attachment: Some(("Receipt.pdf", 73_728)),
    },
    Topic {
        sender: ("Jonas Weber", "jonas@example.org"),
        subject: "Bike route for spring",
        text: &[
            "I found a quieter road along the river.",
            "It adds four kilometres, but no hills.",
        ],
        folder: None,
        attachment: None,
    },
];

const WORK: &[Topic] = &[
    Topic {
        sender: ("Priya Nair", "priya@work.example"),
        subject: "Notes from the planning call",
        text: &[
            "Here are the decisions and the open questions from today.",
            "Please add what I missed.",
        ],
        folder: Some("Projects"),
        attachment: Some(("Planning notes.docx", 32_768)),
    },
    Topic {
        sender: ("Tomas Berg", "tomas@work.example"),
        subject: "Draft for review",
        text: &[
            "Could you read section two before Thursday?",
            "The rest can wait until next week.",
        ],
        folder: None,
        attachment: Some(("Draft v3.pdf", 912_384)),
    },
    Topic {
        sender: ("Lena Fischer", "lena@work.example"),
        subject: "New meeting room booking",
        text: &[
            "The small room is closed for repairs until Monday.",
            "I moved us to the third floor.",
        ],
        folder: None,
        attachment: None,
    },
    Topic {
        sender: ("Build Service", "ci@work.example"),
        subject: "Build passed on main",
        text: &["All 214 tests passed.", "The run took six minutes."],
        folder: None,
        attachment: None,
    },
    Topic {
        sender: ("Omar Haddad", "omar@work.example"),
        subject: "Budget for the next quarter",
        text: &[
            "The table has two versions.",
            "I prefer the second one, because it keeps a reserve.",
        ],
        folder: Some("Projects"),
        attachment: Some(("Budget.xlsx", 58_112)),
    },
];

/// A message that tries what hostile mail tries. It is part of the demo so that anyone can see
/// how such mail is shown. `.invalid` addresses never resolve.
const HOSTILE_HTML: &str = r#"<h2>Your mailbox is almost full</h2>
<p style="position:fixed;inset:0;background:url(https://tracker.invalid/css)">
This demo message tries to run scripts, load trackers, submit a form and leave the page.
You should see only plain text and one link.</p>
<script>document.body.innerHTML = "<h1>SCRIPT RAN</h1>"</script>
<img src="x" onerror="document.body.innerHTML = '<h1>HANDLER RAN</h1>'">
<img src="https://tracker.invalid/pixel.png" width="1" height="1" alt="">
<form action="https://phish.invalid"><input name="password" placeholder="Password"><button>Sign in</button></form>
<iframe src="https://phish.invalid"></iframe>
<meta http-equiv="refresh" content="0;url=https://phish.invalid">
<p><a href="https://phish.invalid/login">https://bank.example</a></p>
<p><a href="javascript:alert(1)">Script link</a></p>"#;

struct Page {
    messages: Vec<NewMessage>,
    /// Where the next page starts.
    cursor: String,
}

pub struct DemoMail {
    address: String,
}

impl DemoMail {
    pub fn new(address: &str) -> Self {
        Self {
            address: address.to_owned(),
        }
    }

    fn history(&self) -> Page {
        let now = sync::now();
        // Accounts are shifted against each other, so that the unified inbox mixes them.
        let shift = self.address.len() as i64 * 700;
        let mut messages: Vec<_> = (0..THREADS)
            .flat_map(|number| {
                let age = (THREADS - number) as i64;
                self.past_thread(number, now - age * 7 * HOUR - shift)
            })
            .collect();
        if self.address == ACCOUNTS[0].address {
            messages.push(self.hostile(now - HOUR));
        }
        Page {
            messages,
            cursor: THREADS.to_string(),
        }
    }

    fn topic(&self, number: u64) -> &'static Topic {
        let topics = if self.address == ACCOUNTS[0].address {
            PERSONAL
        } else {
            WORK
        };
        &topics[(number as usize) % topics.len()]
    }

    fn message(&self, number: u64, received_at: i64) -> NewMessage {
        let topic = self.topic(number);
        let (name, address) = topic.sender;
        let paragraphs: String = topic
            .text
            .iter()
            .map(|line| format!("<p>{line}</p>"))
            .collect();
        NewMessage {
            remote_id: number.to_string(),
            thread_id: number.to_string(),
            mailbox: mailbox::INBOX.into(),
            sender_name: name.into(),
            sender_address: address.into(),
            recipients: self.address.clone(),
            subject: topic.subject.into(),
            snippet: topic.text.join(" "),
            body_html: format!(
                "<p>Hi Alex,</p>{paragraphs}<p>Details: <a href=\"https://example.com/\">example.com\
                 </a></p><p>{name}</p>"
            ),
            received_at,
            unread: true,
            starred: false,
            attachments: topic
                .attachment
                .map(|(name, size)| Attachment {
                    name: name.into(),
                    size,
                    ..Attachment::default()
                })
                .into_iter()
                .collect(),
            ..NewMessage::default()
        }
    }

    /// A thread from the past: read, filed or answered in a repeating pattern.
    fn past_thread(&self, number: u64, received_at: i64) -> Vec<NewMessage> {
        let mut first = self.message(number, received_at);
        let age = THREADS - number;
        first.unread = age <= 9 && age % 3 == 1;
        first.starred = age % 8 == 3;
        first.mailbox = match (self.topic(number).folder, age) {
            (_, 0..=12) => mailbox::INBOX.into(),
            (Some(folder), _) => format!("{}{folder}", mailbox::FOLDER),
            (None, _) if age.is_multiple_of(11) => mailbox::TRASH.into(),
            (None, _) if age.is_multiple_of(13) => mailbox::SPAM.into(),
            (None, _) if age.is_multiple_of(3) => mailbox::ARCHIVE.into(),
            _ => mailbox::INBOX.into(),
        };
        if age % 6 != 2 {
            return vec![first];
        }
        // An answered thread: my reply, then theirs.
        let part = |suffix: &str, delay: i64, text: &str| NewMessage {
            remote_id: format!("{number}-{suffix}"),
            snippet: text.into(),
            body_html: format!("<p>{text}</p>"),
            received_at: received_at + delay,
            subject: format!("Re: {}", first.subject),
            attachments: Vec::new(),
            starred: false,
            ..first.clone()
        };
        let mut reply = part(
            "reply",
            HOUR / 2,
            "Thanks, that works for me. I will look at it tonight.",
        );
        reply.sender_name = "Alex".into();
        reply.sender_address.clone_from(&self.address);
        reply.recipients.clone_from(&first.sender_address);
        reply.mailbox = mailbox::SENT.into();
        reply.unread = false;
        let answer = part("answer", HOUR, "Great, talk to you soon!");
        vec![first, reply, answer]
    }

    fn hostile(&self, received_at: i64) -> NewMessage {
        NewMessage {
            remote_id: "hostile".into(),
            thread_id: "hostile".into(),
            mailbox: mailbox::INBOX.into(),
            sender_name: "Mailbox Support".into(),
            sender_address: "support@phish.invalid".into(),
            recipients: self.address.clone(),
            subject: "Hostile message (demo)".into(),
            snippet: "This demo message tries to run scripts and load trackers.".into(),
            body_html: HOSTILE_HTML.into(),
            received_at,
            unread: true,
            ..NewMessage::default()
        }
    }
}

#[async_trait]
impl MailProvider for DemoMail {
    fn capabilities(&self) -> MailCapabilities {
        MailCapabilities::default()
    }

    fn is_local(&self) -> bool {
        true
    }

    async fn change_folder(
        &self,
        database: &Database,
        account_id: i64,
        change: &FolderChange,
    ) -> Result<()> {
        database.change_local_folder(account_id, change)
    }

    async fn empty_trash(&self, _database: &Database, _account_id: i64) -> Result<()> {
        Ok(())
    }

    /// Brings one new message.
    async fn sync(
        &self,
        database: &Database,
        account_id: i64,
        _progress: &(dyn Fn() + Sync),
    ) -> Result<Synced> {
        let cursor = database.mail_cursor(account_id)?.unwrap_or_default();
        let number: u64 = cursor
            .parse()
            .map_err(|_| Error::Provider("invalid demo cursor".into()))?;
        let message = self.message(number, sync::now());
        let next = (number + 1).to_string();
        let added = database.apply_mail_changes(account_id, &[message], &next)?;
        Ok(Synced {
            new: database.newest_message(account_id)?.into_iter().collect(),
            added: added as usize,
            changed: true,
            ..Synced::default()
        })
    }
}

/// Creates the demo accounts, mail, calendars, tasks and contacts, unless this version of them already exists.
pub fn prepare(database: &Database) -> Result<()> {
    // On Android the app and its background sync can start at the same moment.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    if database.setting(VERSION_KEY)?.as_deref() == Some(DATA_VERSION) {
        return Ok(());
    }
    database.clear_accounts()?;
    let today = Local::now().date_naive();
    for (index, account) in ACCOUNTS.iter().enumerate() {
        let id = database.ensure_account(KIND, account.name, account.address, account.color)?;
        database.set_services(id, Some(true), Some(true), Some(true), Some(true))?;
        for folder in account.folders {
            database.add_folder(id, folder)?;
        }
        let mail = DemoMail::new(account.address).history();
        database.apply_mail_changes(id, &mail.messages, &mail.cursor)?;
        if index == 0 {
            add_personal_plans(database, id, today)?;
            add_contacts(database, id, true, PERSONAL_CONTACTS)?;
        } else {
            add_work_plans(database, id, today)?;
            add_contacts(database, id, false, WORK_CONTACTS)?;
        }
    }
    database.set_setting(VERSION_KEY, DATA_VERSION)
}

fn date(day: NaiveDate, offset: i64) -> NaiveDate {
    let days = Days::new(offset.unsigned_abs());
    if offset < 0 { day - days } else { day + days }
}

fn event(calendar_id: i64, title: &str, time: EventTime, location: &str) -> Event {
    Event {
        id: None,
        calendar_id,
        title: title.into(),
        time,
        location: location.into(),
        description: String::new(),
        guests: String::new(),
        reminders: vec![10],
        series: None,
        repeat: String::new(),
    }
}

const WEEKLY: &str = "FREQ=WEEKLY";

fn add_series(database: &Database, event: Event, repeat: &str) -> Result<()> {
    let event = Event {
        repeat: repeat.into(),
        ..event
    };
    series::save(database, &event, false, true, sync::now()).map(|_| ())
}

fn timed(day: NaiveDate, (hour, minute): (u32, u32), minutes: i64) -> EventTime {
    let start = day
        .and_hms_opt(hour, minute, 0)
        .expect("demo times are valid");
    // A time skipped by a clock change moves with the day instead of failing.
    let starts_at = Local
        .from_local_datetime(&start)
        .earliest()
        .map_or(start.and_utc().timestamp(), |time| time.timestamp());
    EventTime::Timed {
        starts_at,
        ends_at: starts_at + minutes * 60,
    }
}

fn all_day(start: NaiveDate, end: NaiveDate) -> EventTime {
    EventTime::AllDay {
        start_date: start.to_string(),
        end_date: end.to_string(),
    }
}

/// Title, notes, the day with the time if it has one, and whether it is completed.
type DemoTask = (
    &'static str,
    &'static str,
    Option<(i64, &'static str)>,
    bool,
);

fn add_tasks(
    database: &Database,
    list_id: i64,
    today: NaiveDate,
    tasks: &[DemoTask],
) -> Result<()> {
    for (title, notes, due, completed) in tasks {
        let task = Task {
            id: None,
            list_id,
            title: (*title).into(),
            notes: (*notes).into(),
            due_date: due.map(|(offset, _)| date(today, offset).to_string()),
            due_time: due
                .map(|(_, time)| time.to_owned())
                .filter(|time| !time.is_empty()),
            completed: *completed,
        };
        database.save_task(&task, 0)?;
    }
    Ok(())
}

/// Name, family name, company, phone, birthday and lists.
type DemoContact = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

/// The empty list name stands for contacts without a label.
const PERSONAL_CONTACTS: &[DemoContact] = &[
    (
        "Maya",
        "Lind",
        "",
        "+46 70 555 01 12",
        "1991-04-17",
        &["Friends", "Sport"],
    ),
    (
        "Elsa",
        "Berg",
        "",
        "+46 70 555 01 34",
        "--12-24",
        &["Family"],
    ),
    (
        "Oskar",
        "Berg",
        "",
        "+46 70 555 01 35",
        "1958-09-02",
        &["Family"],
    ),
    ("Jonas", "Ek", "", "+46 70 555 01 78", "", &["Friends"]),
    (
        "Nora",
        "Dahl",
        "City pool",
        "+46 40 555 02 10",
        "",
        &["Sport"],
    ),
    ("", "", "Trattoria Lago", "+46 40 555 02 44", "", &[""]),
    (
        "Dr. Karin",
        "Holm",
        "Dental practice",
        "+46 40 555 02 61",
        "",
        &[""],
    ),
];
const WORK_CONTACTS: &[DemoContact] = &[
    (
        "Priya",
        "Nair",
        "Nordlicht Studio",
        "+49 30 555 03 11",
        "",
        &["Colleagues"],
    ),
    (
        "Omar",
        "Haddad",
        "Nordlicht Studio",
        "+49 30 555 03 12",
        "",
        &["Colleagues"],
    ),
    (
        "Tomas",
        "Novak",
        "Nordlicht Studio",
        "+49 30 555 03 13",
        "",
        &["Colleagues"],
    ),
    (
        "Lena",
        "Fischer",
        "Fischer Print",
        "+49 30 555 04 20",
        "",
        &["Suppliers"],
    ),
    (
        "Hugo",
        "Martin",
        "Atelier Martin",
        "+33 1 55 55 05 30",
        "",
        &["Suppliers"],
    ),
];

fn add_contacts(
    database: &Database,
    account_id: i64,
    has_labels: bool,
    contacts: &[DemoContact],
) -> Result<()> {
    let mut lists: Vec<(&str, i64)> = Vec::new();
    if has_labels {
        lists.push(("", database.add_contact_list(account_id, "No label", true)?));
    }
    for (given, family, company, phone, birthday, wanted) in contacts {
        for name in *wanted {
            if lists.iter().all(|(known, _)| known != name) {
                lists.push((name, database.add_contact_list(account_id, name, false)?));
            }
        }
        let detail = |label: &str, value: String| Detail {
            label: label.into(),
            value,
        };
        let is_person = !family.is_empty();
        let host = if has_labels {
            "example.com"
        } else {
            "work.example"
        };
        let user = if is_person { given } else { company };
        let user = user.rsplit(' ').next().unwrap_or_default().to_lowercase();
        let card = Card {
            given_name: (*given).into(),
            family_name: (*family).into(),
            company: (*company).into(),
            emails: vec![detail(
                if company.is_empty() { "home" } else { "work" },
                format!("{user}@{host}"),
            )],
            phones: vec![detail(
                if is_person { "mobile" } else { "work" },
                (*phone).into(),
            )],
            birthday: Some((*birthday).to_owned()).filter(|day| !day.is_empty()),
            ..Card::default()
        };
        // Somebody with several numbers, to try their order.
        let mut card = card;
        if *family == "Lind" {
            card.phones.push(detail("home", "+46 40 555 07 70".into()));
            card.phones.push(detail("work", "+46 40 555 08 80".into()));
            card.emails.push(detail("work", format!("lind@{host}")));
        }
        let in_lists = lists
            .iter()
            .filter(|(name, _)| wanted.contains(name))
            .map(|(_, id)| *id)
            .collect();
        let contact = Contact {
            id: None,
            account_id,
            lists: in_lists,
            card,
        };
        database.save_contact(&contact, 0)?;
    }
    Ok(())
}

fn add_personal_plans(database: &Database, account: i64, today: NaiveDate) -> Result<()> {
    let home = database.add_calendar(account, "Home", "#0b57d0", false)?;
    let sport = database.add_calendar(account, "Sport", "#e37400", false)?;
    let holidays = database.add_calendar(account, "Holidays", "#8430ce", true)?;
    let monday = date(today, -i64::from(today.weekday().num_days_from_monday()));
    let day = |weekday: i64| date(monday, -28 + weekday);
    for (calendar, title, time, location) in [
        (sport, "Swimming", timed(day(1), (18, 30), 60), "City pool"),
        (sport, "Running", timed(day(5), (9, 0), 45), "River park"),
        (home, "Call with parents", timed(day(6), (17, 0), 30), ""),
    ] {
        add_series(database, event(calendar, title, time, location), WEEKLY)?;
    }
    let mut dinner = event(
        home,
        "Dinner with Maya",
        timed(date(monday, 4), (19, 30), 120),
        "Trattoria Lago",
    );
    dinner.guests = "maya@example.com".into();
    database.import_event(&dinner)?;
    let mut dentist = event(
        home,
        "Dentist",
        timed(today, (8, 30), 45),
        "https://example.com/visits",
    );
    dentist.description = "Main street 12. The way there: example.com/map".into();
    database.import_event(&dentist)?;
    let trip = all_day(date(monday, 10), date(monday, 13));
    database.import_event(&event(home, "Trip to Gothenburg", trip, ""))?;
    let new_year = |year| NaiveDate::from_ymd_opt(year, 1, 1).expect("1 January exists");
    for year in today.year()..=today.year() + 1 {
        let day = new_year(year);
        database.import_event(&event(holidays, "New Year's Day", all_day(day, day), ""))?;
    }
    let free = date(monday, 2);
    database.import_event(&event(holidays, "Founders' Day", all_day(free, free), ""))?;

    let list = database.add_task_list(account, "Home")?;
    add_tasks(
        database,
        list,
        today,
        &[
            ("Renew library books", "Two items", Some((1, "")), false),
            ("Buy train snacks", "", Some((9, "18:00")), false),
            ("Water the plants", "", Some((-1, "")), false),
            ("Sort lake photos", "", None, false),
            ("Pay the electricity bill", "", Some((-3, "")), true),
        ],
    )
}

fn add_work_plans(database: &Database, account: i64, today: NaiveDate) -> Result<()> {
    let work = database.add_calendar(account, "Work", "#1e8e3e", false)?;
    let team = database.add_calendar(account, "Team", "#d01884", false)?;
    let monday = date(today, -i64::from(today.weekday().num_days_from_monday()));
    let day = |weekday: i64| date(monday, -28 + weekday);
    let check_in = event(
        team,
        "Daily check-in",
        timed(day(0), (9, 30), 15),
        "Video call",
    );
    add_series(database, check_in, "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR")?;
    let mut planning = event(work, "Planning", timed(day(0), (11, 0), 90), "Room 3.2");
    planning.guests = "priya@work.example, omar@work.example".into();
    planning.description = "Decide what goes into the next release.".into();
    add_series(database, planning, WEEKLY)?;
    let time = timed(day(2), (12, 30), 60);
    add_series(database, event(team, "Team lunch", time, "Canteen"), WEEKLY)?;
    let time = timed(day(3), (14, 0), 60);
    add_series(database, event(work, "Review with Tomas", time, ""), WEEKLY)?;
    let time = timed(day(3), (14, 30), 120);
    add_series(database, event(work, "Focus time", time, ""), WEEKLY)?;
    database.import_event(&event(
        work,
        "Budget draft",
        timed(today, (15, 0), 75),
        "Room 1.1",
    ))?;

    let list = database.add_task_list(account, "Work")?;
    add_tasks(
        database,
        list,
        today,
        &[
            (
                "Read section two",
                "Tomas needs comments",
                Some((0, "16:30")),
                false,
            ),
            (
                "Send the budget table",
                "Second version",
                Some((2, "")),
                false,
            ),
            ("Book a meeting room", "", None, false),
            ("Update the build image", "", Some((-2, "")), true),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * HOUR;

    #[tokio::test]
    async fn mailboxes_are_filled_and_a_sync_adds_new_mail() {
        let database = Database::open_in_memory().unwrap();
        prepare(&database).unwrap();
        for place in [
            "inbox",
            "sent",
            "archive",
            "spam",
            "trash",
            "starred",
            "folder:Travel",
        ] {
            assert!(
                !database
                    .conversations(place, None, 5, 0)
                    .unwrap()
                    .is_empty(),
                "{place}"
            );
        }
        let account = &database.accounts().unwrap()[0];
        let provider = DemoMail::new(&account.address);
        let synced = provider.sync(&database, account.id, &|| {}).await.unwrap();
        assert_eq!((synced.added, synced.new.len()), (1, 1));
    }

    #[tokio::test]
    async fn folders_change_without_a_server() {
        let database = Database::open_in_memory().unwrap();
        prepare(&database).unwrap();
        let id = database.accounts().unwrap()[0].id;
        let provider = DemoMail::new("mia@example.com");
        let count = |place: &str| {
            let found = database.conversations(place, Some(id), 200, 0).unwrap();
            found.len()
        };
        let (travel, trash) = (count("folder:Travel"), count("trash"));
        for change in [
            FolderChange::Create {
                name: "Travel/Rome".into(),
            },
            FolderChange::Rename {
                name: "Travel".into(),
                to: "Trips".into(),
            },
        ] {
            let result = provider.change_folder(&database, id, &change).await;
            result.unwrap();
        }
        let folders = database.folders().unwrap();
        assert!(folders.iter().any(|folder| folder.name == "Trips/Rome"));
        assert_eq!((count("folder:Travel"), count("folder:Trips")), (0, travel));
        let delete = FolderChange::Delete {
            name: "Trips".into(),
        };
        let result = provider.change_folder(&database, id, &delete).await;
        result.unwrap();
        assert!(count("folder:Trips") == 0 && count("trash") > trash);
    }

    #[test]
    fn preparing_twice_keeps_what_the_user_changed() {
        let database = Database::open_in_memory().unwrap();
        prepare(&database).unwrap();
        let tasks = database.tasks().unwrap();
        database.delete_task(tasks[0].id.unwrap(), 0).unwrap();
        prepare(&database).unwrap();
        assert_eq!(database.tasks().unwrap().len(), tasks.len() - 1);
        assert_eq!(database.accounts().unwrap().len(), ACCOUNTS.len());
    }

    #[test]
    fn this_week_has_events() {
        let database = Database::open_in_memory().unwrap();
        prepare(&database).unwrap();
        let now = sync::now();
        let today = Local::now().date_naive();
        let found = database
            .events(
                (now - 7 * DAY, now + 7 * DAY),
                (&date(today, -7).to_string(), &date(today, 7).to_string()),
            )
            .unwrap();
        assert!(found.len() > 20);
        assert!(
            found
                .iter()
                .any(|event| matches!(event.time, EventTime::AllDay { .. }))
        );
    }
}
