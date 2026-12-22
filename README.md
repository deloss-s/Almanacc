# Almanacc

A personal mail, calendar and tasks app for macOS, Windows and Android. It talks directly to your
mail and calendar providers. There is no server in between, no telemetry and no app account.

**Status: milestone 1 of 7.** Mail, Calendar and Tasks work on macOS and Android with generated demo
data. The app cannot sign in to real accounts yet, so nothing leaves your device.

| Light | Dark |
|---|---|
| ![Inbox with an open message](notes/images/mail-light.jpg) | ![The same inbox in the dark theme](notes/images/mail-dark.jpg) |
| ![Week with the tasks panel](notes/images/calendar-light.jpg) | ![The same week in the dark theme](notes/images/calendar-dark.jpg) |
| <img src="notes/images/phone-light.jpg" width="260" alt="Inbox on Android"> | <img src="notes/images/phone-dark.jpg" width="260" alt="Calendar on Android"> |

## 1. Supported accounts

| Account | Mail | Calendar | Tasks | Arrives in |
|---|---|---|---|---|
| iCloud | planned | planned | not offered by Apple | milestones 2 and 3 |
| Self-hosted mail | planned | planned (CalDAV) | planned (CalDAV) | milestones 2 and 3 |
| CalDAV, such as Radicale | none | planned | planned | milestone 3 |
| Google | planned | planned | planned | milestone 4 |
| Outlook | planned | planned | planned | milestone 5 |

## 2. Install and first launch

There are no ready installers yet. Build the app as described in [Development](#11-development).

1. Open the app.
2. Press **Try the demo**. The app fills with generated mail from two invented accounts.
3. Open **Hostile message (demo)** to see how the app treats dangerous mail.
4. To go back, open **Settings** and press **Leave demo**.

What you can try in the demo:

- **Mail:** read, search, archive, star, move, write, reply and forward. You can undo a move, and undo
  sending for a few seconds. Messages are "sent" only inside the demo.
- **Calendar:** day, week, month and agenda. Click an empty time to add an event, and drag an event to
  move it or to change its length.
- **Tasks:** lists beside the calendar. Tasks with a date also appear in the calendar.
- **On a phone:** swipe a message to archive or delete it. You can change both swipes in **Settings**.
- **Keyboard:** press `?` to see all shortcuts.

Not there yet: repeating events, reminders that ring, and opening attachments.

## 3. Google setup

Google sign-in arrives in milestone 4, together with the full step-by-step guide.

### Optional: stop the weekly sign-in

While your Google project has the status **Testing**, Google asks you to sign in again every 7 days. To
stop that, publish the project. Google first wants links to a public home page and a privacy policy. The
app itself never uses these pages. They are ready in the `docs` folder.

**Put the pages on the web with GitHub Pages**

1. Open this repository on GitHub. On a free plan it must be **public**.
2. Open **Settings → Pages**.
3. Under **Source**, choose **Deploy from a branch**.
4. Choose the branch `main` and the folder `/docs`.
5. Press **Save** and wait a few minutes.
6. Open <https://deloss-s.github.io/Almanacc/> and check that the page appears.

**Fill in the links**

1. Open <https://console.cloud.google.com/auth/branding> and check that your project is selected at the
   top.
2. Enter these values:

   | Field | Value |
   |---|---|
   | Home page | `https://deloss-s.github.io/Almanacc/` |
   | Privacy policy | `https://deloss-s.github.io/Almanacc/privacy.html` |
   | Terms of service | `https://deloss-s.github.io/Almanacc/terms.html` |
   | Authorized domain | `deloss-s.github.io` |
   | Logo | leave empty, because it triggers verification |

3. Press **Save**.

**Publish**

1. Open **Audience** and press **Publish app**. The status should change to **In production**.
2. In Almanacc, sign in to Google again once. Only a new sign-in gets the long-lived access.

> Not tested yet: whether Google accepts a `github.io` address as an authorized domain. If it does not,
> put the same three files on a domain of your own and enter its addresses instead.

## 4 to 7. Other accounts

The setup guides for Outlook, iCloud, self-hosted mail and CalDAV are written together with
the milestones that add them.

## 8. Android background sync

Android starts Almanacc about every 15 minutes to check for mail, even when the app is closed. The
system decides the exact moment and can wait longer to save battery. If you stop the app with
**Force stop** in the Android settings, checks stop until you open the app again.

## 9. Where data is stored

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/io.github.deloss-s.almanacc` |
| Windows | `%APPDATA%\io.github.deloss-s.almanacc` |
| Android | the app's private storage |

- `almanacc.sqlite` holds your data and settings. `demo.sqlite` holds demo data.
- **The database is not encrypted by the app.** Turn on disk encryption: FileVault on macOS, BitLocker
  or Device encryption on Windows. Android encrypts its storage by itself.
- Android backup is off, so mail is not copied to Google Drive or to a new phone.

To remove everything, delete the app and then the folder above. On Android, uninstalling is enough.

## 10. Troubleshooting

| Problem | What to do |
|---|---|
| "The database was created by a newer version of the app" | You started an older build. Install the newer one again. |
| New demo mail does not appear on Android | Open the app once after installing it. Android starts background checks only after that. |

## 11. Development

### Prerequisites

- [Rust](https://rustup.rs) 1.92 or newer
- [Node.js](https://nodejs.org) 24 or newer
- macOS: Xcode Command Line Tools (`xcode-select --install`)
- Windows: Microsoft C++ Build Tools and WebView2
- Android: JDK 17, Android SDK 36 and 37, and NDK 28, with `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME`
  set

For Android, also add the Rust target once:

```bash
rustup target add aarch64-linux-android
```

### Run

```bash
npm install
```

```bash
npm run tauri dev
```

### Check

CI runs the same commands on every push.

```bash
npm run check && npm run lint && npm test && npm run build
```

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

The hostile mail test opens a window for about 35 seconds and prints `PROBE RESULT`. Run it after every
change to the sanitizer, the message frame or the Tauri version:

```bash
cargo run -p almanacc --features mail-probe
```

### Build

macOS, on a Mac. The app is written to `target/release/bundle/`:

```bash
npm run tauri build
```

Android, for 64-bit phones, signed with the debug key:

```bash
npm run tauri android build -- --debug --apk --target aarch64
```

Windows builds must be made on Windows with `npm run tauri build`. **Nobody has built or started the
Windows version yet.**

### Project structure

| Folder | Contents |
|---|---|
| `crates/core` | data model, storage, sync engine, HTML sanitizer |
| `crates/providers` | mail and calendar providers; for now only the demo |
| `src-tauri` | the Tauri app, its commands and the Android project |
| `plugins/android` | Kotlin code: background sync |
| `ui` | the Svelte interface |
| `notes` | [architecture](notes/architecture.md), [decisions](notes/decisions.md) and the milestone 0 proofs: [background sync](notes/android-background.md), [hostile mail](notes/html-mail.md) |
| `docs` | public web pages for Google's console; the app does not use them, so put nothing else there |
| `SPEC.md` | the development specification |

`/local-files` is for private local files, such as the Google client JSON, and is never committed.
