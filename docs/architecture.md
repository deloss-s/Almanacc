# Architecture

```text
ui (Svelte) ──commands──► src-tauri ──► crates/providers ──► crates/core ──► SQLite
                              ▲                                    
Android WorkManager ──JNI─────┘   (no Activity, no WebView)
```

- **`crates/core`** owns the data model, the database, the sync engine and the HTML sanitizer. It does
  not depend on Tauri, so it runs without a UI.
- **`crates/providers`** implements the `MailProvider` trait. `Profile` chooses between the real and the
  demo database. `Profile::sync` is the only way to start a sync, from the app and from the background.
- **`src-tauri`** holds commands, the window and the message frame. The UI may call only the commands
  listed in `src-tauri/capabilities/main.json`. Adding a command means adding it in `build.rs`, in the
  handler and in that file.
- **`ui`** draws what the database holds. It never waits for a provider to show a screen.

## Storage

- SQLite in WAL mode with foreign keys and a 10 second busy timeout, because the app and a background
  worker can open the same file.
- Migrations are the numbered files in `crates/core/migrations`. `PRAGMA user_version` holds the number
  of applied ones. All missing migrations run in one transaction. A database from a newer version is
  refused, not changed.
- New messages and the sync cursor are saved in one transaction, so a crash cannot skip mail.
- `sync_runs` keeps the last 200 runs, with the trigger and whether the UI was running.

## Not built yet

The outbox, calendar and task storage, and the `CalendarProvider` and `TaskProvider` traits arrive with
the first milestone that uses them.
