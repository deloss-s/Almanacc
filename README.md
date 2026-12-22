# Almanacc

A personal mail, calendar and tasks app for macOS, Windows and Android. It talks directly to your
mail and calendar providers. There is no server in between, no telemetry and no app account.

**Status: milestone 2 of 7.** On macOS the app works with real mail accounts over IMAP and SMTP. This was
tested with a local mail server, not yet with iCloud or a server on the internet. Calendar and Tasks
still work only with generated demo data. Android has only the demo so far.

| Light | Dark |
|---|---|
| ![Inbox with an open message](notes/images/mail-light.jpg) | ![The same inbox in the dark theme](notes/images/mail-dark.jpg) |
| ![Week with the tasks panel](notes/images/calendar-light.jpg) | ![The same week in the dark theme](notes/images/calendar-dark.jpg) |
| <img src="notes/images/phone-light.jpg" width="260" alt="Inbox on Android"> | <img src="notes/images/phone-dark.jpg" width="260" alt="Calendar on Android"> |

## 1. Supported accounts

| Account | Mail | Calendar | Tasks | Arrives in |
|---|---|---|---|---|
| iCloud | macOS | planned | not offered by Apple | now, calendar in milestone 3 |
| Self-hosted mail | macOS | planned (CalDAV) | planned (CalDAV) | now, the rest in milestone 3 |
| CalDAV, such as Radicale | none | planned | planned | milestone 3 |
| Google | planned | planned | planned | milestone 4 |
| Outlook | planned | planned | planned | milestone 5 |

## 2. Install and first launch

There are no ready installers yet. Build the app as described in [Development](#11-development).

1. Open the app.
2. Press **Add account** and follow [iCloud](#5-icloud) or [self-hosted mail](#6-self-hosted-mail).
3. To look around first, press **Try the demo**. The app fills with generated mail from two invented
   accounts. To go back, open **Settings** and press **Leave demo**.

The first sync loads the last 90 days of mail. Older mail loads when you scroll down or search. When you
close the window, the app stays in the menu bar and keeps checking for mail. You can turn that off in
**Settings**.

Search understands `from:`, `to:`, `subject:`, `has:attachment`, `is:unread`, `is:starred`, `in:`,
`before:` and `after:`, for example `from:anna has:attachment after:2026-01-31`.

What you can try in the demo:

- **Mail:** read, search, archive, star, move, write, reply and forward. You can undo a move, and undo
  sending for a few seconds. Messages are "sent" only inside the demo.
- **Calendar:** day, week, month and agenda. Click an empty time to add an event, and drag an event to
  move it or to change its length.
- **Tasks:** lists beside the calendar. Tasks with a date also appear in the calendar.
- **On a phone:** swipe a message to archive or delete it. You can change both swipes in **Settings**.
- **Keyboard:** press `?` to see all shortcuts.

Not there yet: repeating events and reminders that ring.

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

## 4. Outlook

Outlook arrives in milestone 5, together with its guide.

## 5. iCloud

iCloud does not accept your normal Apple password in other apps. It needs a password made for Almanacc.

1. Check that two-factor authentication is on for your Apple Account. Without it Apple does not offer
   such passwords.
2. Open <https://account.apple.com> and sign in.
3. Open **Sign-In and Security → App-Specific Passwords**.
4. Create a password, call it `Almanacc`, and copy it.
5. In Almanacc press **Add account**, choose **iCloud**, enter your iCloud address and paste the password.

If iCloud refuses the sign-in, check that you entered an address that ends in `@icloud.com`, `@me.com` or
`@mac.com`. When you change your Apple password, Apple cancels all these passwords. Create a new one then
and enter it under **Settings → Accounts → Edit**.

> Not tested yet with a real iCloud account.

## 6. Self-hosted mail

1. Press **Add account** and choose **Other mail account**.
2. Enter your address and password. The app looks for the servers in the DNS records of your domain and in
   its autoconfig file.
3. Check the servers that were found, or enter them yourself. Common values:

   | | Port | Security |
   |---|---|---|
   | Incoming mail (IMAP) | 993 | TLS |
   | Outgoing mail (SMTP) | 465 | TLS |
   | Outgoing mail (SMTP), alternative | 587 | STARTTLS |

4. Press the button to save. The app first signs in to both servers and saves the account only if that
   works.

**Your own certificate.** If your server has a certificate that the app does not trust, it shows
its fingerprint. Compare it with the real one before you trust it. On the server:

```bash
openssl x509 -in /path/to/certificate.pem -noout -fingerprint -sha256
```

Only this one certificate is trusted, and only for this account. After you renew it, the app asks again.

## 7. CalDAV

Radicale and other CalDAV servers arrive in milestone 3.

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

- `almanacc.sqlite` holds your mail and settings, and `files` holds attachments. `demo.sqlite` and
  `demo-files` hold demo data.
- Passwords are only in the system's keychain: Keychain on macOS, Credential Manager on Windows. The entries
  are called `io.github.deloss-s.almanacc`.
- **The database is not encrypted by the app.** Turn on disk encryption: FileVault on macOS, BitLocker
  or Device encryption on Windows. Android encrypts its storage by itself.
- Android backup is off, so mail is not copied to Google Drive or to a new phone.

To remove everything, first remove your accounts in **Settings**, which also deletes their passwords. Then
delete the app and the folder above. On Android, uninstalling is enough.

## 10. Troubleshooting

| Problem | What to do |
|---|---|
| "The database was created by a newer version of the app" | You started an older build. Install the newer one again. |
| "The sign-in was refused" | Click the message under the account name and enter the password again. iCloud needs an [app-specific password](#5-icloud). |
| "No connection" | Nothing is lost. Changes and mail wait in the app and go out when the server answers. |
| "The certificate of the server is not trusted" | See [Your own certificate](#6-self-hosted-mail). If you did not change the certificate, find out why it changed before you trust it. |
| macOS asks for access to the keychain after an update | The app is not signed by a registered developer, so every new build looks like another app. Allow it, or remove the account and add it again. |
| "The message may or may not have arrived" | The connection broke before the server confirmed it, and the message is not in Sent. The app never repeats it by itself and puts it back in Drafts. Ask the recipient, or send it again. |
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

The test with a real mail server is skipped unless you name the Dovecot program. It uses its own temporary
folder and sends nothing outside your computer. `brew install dovecot` installs it on a Mac:

```bash
ALMANACC_DOVECOT=$(brew --prefix dovecot)/sbin/dovecot cargo test -p almanacc-providers --test server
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
| `crates/providers` | mail and calendar providers: IMAP and SMTP, and the demo |
| `src-tauri` | the Tauri app, its commands and the Android project |
| `plugins/android` | Kotlin code: background sync |
| `ui` | the Svelte interface |
| `notes` | [architecture](notes/architecture.md), [decisions](notes/decisions.md) and the milestone 0 proofs: [background sync](notes/android-background.md), [hostile mail](notes/html-mail.md) |
| `docs` | public web pages for Google's console; the app does not use them, so put nothing else there |
| `SPEC.md` | the development specification |

`/local-files` is for private local files, such as the Google client JSON, and is never committed.
