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
  Passwords go from the UI to the system keychain and never back.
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

## Not built yet

The `CalendarProvider` and `TaskProvider` traits arrive with milestone 3.
