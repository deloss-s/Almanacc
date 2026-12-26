# Architecture

```text
ui (Svelte) ──commands──► src-tauri ──► crates/providers ──► crates/core ──► SQLite
                              ▲                                    
Android WorkManager ──JNI─────┘   (no Activity, no WebView)
```

- **`crates/core`** owns the data model, the database, the sync engine and the HTML sanitizer. It does
  not depend on Tauri, so it runs without a UI.
- **`crates/providers`** implements the `MailProvider` trait. `Profile` chooses between the real and the
  demo database. `Hub` runs one worker per account: it syncs, waits for news with IDLE and empties the outbox. The
  Android background check uses the same code once, without waiting.
- **`src-tauri`** holds commands, the window and the message frame. The UI may call only the commands
  listed in `src-tauri/capabilities/main.json`. Adding a command means adding it in `build.rs`, in the
  handler and in that file.
  Passwords go from the UI to the system keychain (on Android to `SecretStore.kt`) and never back. They leave it only inside the encrypted file of
  `transfer.rs`, which moves settings and accounts to another device.
- **`ui`** draws what the database holds. It never waits for a provider to show a screen.

## Storage

- SQLite in WAL mode with foreign keys and a 10 second busy timeout, because the app and a background
  worker can open the same file.
- Migrations are the numbered files in `crates/core/migrations`. `PRAGMA user_version` holds the number
  of applied ones. All missing migrations run in one transaction. A database from a newer version is
  refused, not changed.
- New messages and the sync cursor are saved in one transaction, so a crash cannot skip mail.
- `sync_runs` keeps the last 200 runs, with the trigger and whether the UI was running.

## Changes and the outbox

- Every change is saved locally together with an entry in `outbox`, in one transaction. The screen changes
  at once, and the worker does the rest.
- A sync does not overwrite a message that still has a waiting change.
- An entry is marked as taken before it is sent. If the app or the connection dies before the server
  confirms a message, it counts as uncertain. The app then looks for it in Sent. If it is not there, it
  goes back to Drafts with a notice. It is never sent again by itself.
- Lost connections are retried without a limit. After repeated refusals by the server the change is rolled
  back and the user gets a notice.

## IMAP

- `UIDVALIDITY` and UIDs identify messages. CONDSTORE finds changed flags when the server has it.
- Threads come from `Message-ID`, `In-Reply-To` and `References`, in any order of arrival.
- Large messages and older mail load when they are needed.
- Folders change on the server at once, not through the outbox. Meanwhile no sync of that account runs. A deleted
  folder is copied to the trash first. Dovecot may go on listing it while folders are inside, so folders with
  `\HasChildren` are checked with `STATUS`.

## Google

- Sign-in uses the system browser, PKCE and a random port on 127.0.0.1. The refresh token and the client live in
  the system keychain, access tokens only in memory.
- Gmail is read through its API, not IMAP. A cursor of `history.list` brings the changes. When Google has
  forgotten it, everything is compared again.
- Google counts units per user and minute, and a whole message costs 60 of 6000. `Budget` in `google/api.rs` stays
  below that. A long download stops after a while and returns `Synced.more`, so the worker can send changes in
  between. Calendar and tasks sync at the same time.
- Every message gets an own header. After a broken connection the app finds it in Sent by this header, because
  Google may replace the `Message-ID`.
- Calendars use `syncToken`. The window is one year back and two years ahead, with repeating events
  already expanded by Google.
- Tasks use `updatedMin`, with deleted and hidden ones. Everything is compared once a day.

## Calendars

- `CalendarProvider` has `sync` and `push`. A changed event keeps its server version in `events.base`, and is
  sent with `If-Match`. If somebody else was faster, their version stays and a notice shows the user's own.
- A deletion waits 8 seconds before it goes out, so that it can be undone.
- `series.rs` in the providers changes whole series, `storage/series.rs` keeps the queue, and `push_series` sends it.
  `ui/src/calendar/repeat.ts` reads and writes the rules. See decision 63.
- `accounts.calendars_visible` hides a whole account in the calendar and keeps the choice of its calendars.
- `accounts.mail`, `accounts.calendar`, `accounts.tasks` and `accounts.contacts`: `NULL` means that the account does not have the service, 0 off, 1 on.
  A service that is off is hidden and not synced, but keeps its data.

## Tasks

- `TaskProvider`, `storage/remote_tasks.rs` and `tasks.rs` follow the calendar. The API of Google knows no
  `If-Match`, so the server's version is read before each change.
- `tasks.remote_id` is `''` while a new task may already exist on the server. See decision 28.

## Contacts

- `ContactProvider`, `storage/contacts.rs`, `storage/remote_contacts.rs` and `contacts.rs` follow the tasks.
  A contact is one `Card` as JSON, and `contact_members` says in which lists it is. See decision 36.
- Google: `google/contacts.rs` uses the People API with a `syncToken`, kept with the main list. Everything is
  compared after 6 days, because Google forgets tokens after 7. Changes go out 0.8 seconds apart.
- CardDAV: `caldav/contacts.rs` uses the same `dav.rs`, and `vcard.rs` edits vCards in place. `remote_id` is the
  whole path of the file. A move writes the new file first and then deletes the old one.
- `contacts.source` keeps the vCard of an imported contact until the server has it.

## CalDAV

- `crates/providers/src/caldav`: `dav.rs` speaks HTTP, `ics.rs` reads and writes iCalendar, `events.rs` and
  `tasks.rs` implement the traits. The address of the account is `login@host`.
- Discovery goes from the address to the principal and its calendar home, then tries `/.well-known/caldav`.
  Redirects are followed only on the same host, because the password goes with every request.
- A failed `PROPFIND` or `REPORT` is repeated once, because Radicale answers 500 while a collection comes or goes.
- Changes come by `sync-collection`. Without it, a changed ctag leads to a full read.
- A file is changed in place, so that properties which the app does not know survive. Writes use `If-Match`. After
  a conflict fields are merged, and only the same field follows decision 25.
- Repeating events are expanded on the device, in the time zone of the event.

## Calendars and lists as a whole

`change_calendar`, `change_task_list` and `change_contact_list` take a `CollectionChange`: create, rename or delete. They run at once and
not through a queue, as for folders (decision 29). `Calendar::is_main` marks what cannot be deleted.

## Export

`Hub::export_calendar` sends waiting changes and then asks the provider for the whole calendar.
`caldav/export.rs` puts the events into one file and describes time zones that have no `VTIMEZONE`. Google's events
are read again with `singleEvents=false`, which keeps series. See decision 34.

`Hub::export_contacts` takes the vCards of a CardDAV server as they are, and writes those of Google from the
fields of the app.

## Import

`Hub::import_calendar` works online like the export. `caldav/import.rs` makes one part of each `UID`, with its
exceptions and time zones. CalDAV gets the part as a file whose name comes from the `UID`. Google gets it by
`events.import`, and the exceptions by changing the instances. If an exception fails, the series is removed
again. Contacts go through the queue instead. See decision 39.

## Not built yet

Outlook, and calendars of iCloud.
