# Almanacc

A personal mail, calendar, contacts and tasks app for macOS, Windows and Android. It talks directly to your
providers. There is no server in between, no telemetry and no app account.

**Status: in development.** On macOS the app works with mail over IMAP and SMTP, with calendars,
tasks and contacts over CalDAV and CardDAV, and with Gmail, Google Calendar, Google Tasks and Google Contacts. The sign-in and the download of mail and events were tried with one real Google account. Sending and changing were
tested with a local mail server and a stand-in for Google, and iCloud not at all. Google Tasks
and Google Contacts were tested only with the stand-in, and CalDAV and CardDAV with a local Radicale. On Android, accounts were tried only on an emulator with a local Radicale.

| Light | Dark |
|---|---|
| ![Inbox with an open message](notes/images/mail-light.jpg) | ![The same inbox in the dark theme](notes/images/mail-dark.jpg) |
| ![Week with the tasks panel](notes/images/calendar-light.jpg) | ![The same week in the dark theme](notes/images/calendar-dark.jpg) |
| <img src="notes/images/phone-light.jpg" width="260" alt="Inbox on Android"> | <img src="notes/images/phone-dark.jpg" width="260" alt="Calendar on Android"> |

## 1. Supported accounts

| Account | Mail | Calendar | Tasks | Contacts | Arrives in |
|---|---|---|---|---|---|
| iCloud | macOS | planned | not offered by Apple | not planned | now, calendar in milestone 3 |
| Self-hosted mail | macOS | separate CalDAV account | separate CalDAV account | separate CalDAV account | now |
| CalDAV, such as Radicale | none | macOS | macOS | macOS | now |
| Google | macOS | macOS | macOS | macOS | now |
| Outlook | planned | planned | planned | not planned | milestone 5 |

## 2. Install and first launch

Download the file for your system from [Releases](https://github.com/deloss-s/Almanacc/releases/latest).

| File | For | State |
|---|---|---|
| `Almanacc-<version>-macOS.dmg` | Macs with an Apple chip | works |
| `Almanacc-<version>-Windows-setup.exe` | 64-bit Windows | builds, but has never been started on Windows |
| `Almanacc-<version>-Android.apk` | 64-bit phones | new: accounts work, but were tried only on an emulator |

The files are not signed by a registered developer, so the system warns when you open them. On macOS, try to open
the app once, then choose **System Settings → Privacy & Security → Open Anyway**. On Windows choose **More info →
Run anyway**. On Android allow the installation from this source.

1. Open the app.
2. Choose the kind of account and follow [Google](#3-google-setup), [iCloud](#5-icloud),
   [self-hosted mail](#6-self-hosted-mail) or [CalDAV](#7-caldav).
3. To look around first, press **Try the demo**. The app fills with generated mail from two invented
   accounts. To go back, open **Settings → Accounts** and press **Leave demo**.

**Settings → Accounts** lists what is connected. Open an account to change it, or to switch its mail,
calendar, tasks or contacts on or off. **Account name** is what the app calls the account. Recipients see **Your name**. What is already on the computer stays there while a service is off.

In the side panels, a click on an account folds up everything that belongs to it. The switch beside an account
in the calendar hides all of its calendars at once, together with its tasks in the calendar.

Click an account or a folder with the right button or with two fingers, or hold it on Android, to create, rename
or delete folders. These changes need a connection. The mail of a deleted folder goes to the trash. In Gmail,
folders are labels, so the mail stays in the archive. The menu of a message moves it to a
folder, among other things. Archive is one of these folders.

Calendars, task lists and contact lists are managed in the account: open **Settings → Accounts** and the account, or press
**Manage in accounts** in a side panel. Under each service you see what belongs to it. Untick an entry to hide it on
this device. The button with three dots beside it edits, exports, imports or deletes it, as far as the provider
allows. The color that you choose is only for this device, the provider never sees it. These changes need a
connection, and a deletion cannot be undone:

- **Google:** a calendar of yours disappears for everybody who uses it. A calendar of somebody else only leaves
  your list. The main calendar and the first task list cannot be deleted.
- **CalDAV:** everything in the collection is deleted on the server. If it holds both events and tasks, both go.

The side panel of the calendar only shows and hides calendars. A hidden task list disappears from the calendar and
from the tasks, but stays on the server.

**Export calendar** in the same menu saves the whole calendar as an `.ics` file where you choose. Other calendar
programs can import it. Repeating events stay repeating events. The export asks the server, so it needs a
connection. Tasks are not part of the file.

**Import events** in the same menu adds the events of an `.ics` file to a calendar, for example one that Google
or Apple has exported. Repeating events stay repeating events, with their exceptions. Events that are there
already are skipped, so you can repeat an import that was interrupted. Nobody is invited: in Google, the guests of
an imported event stand in its description. Tasks in the file are left out. The import needs a connection.

In a conversation, a click on the top line of a message opens or closes it. With all of them closed you see the
beginning of each.

The first sync loads the last 90 days of mail. Older mail loads when you scroll down or search. When you
close the window, the app stays in the menu bar and keeps checking for mail. You can turn that off in
**Settings**.

Search understands `from:`, `to:`, `subject:`, `has:attachment`, `is:unread`, `is:starred`, `in:`,
`before:` and `after:`, for example `from:anna has:attachment after:2026-01-31`.

What you can try in the demo:

- **Mail:** read, search, archive, star, move, write, reply and forward. You can undo a move, and undo
  sending for a few seconds. Messages are "sent" only inside the demo. **Empty trash** above the trash deletes
  everything in it for good, on the server too.
- **Calendar:** day, week, month and agenda, on a phone also three days. Swipe sideways, or use two fingers on a
  trackpad, to turn the pages. Spread or pinch two fingers up and down to change how many hours fit, and sideways to
  see fewer or more days: month, week, three days, day. Click an empty time to add an event, and drag an event to
  move it or to change its length.
- **Tasks:** a section of their own with a card for each list. They can also stand beside the calendar. Tasks with a
  date appear in the calendar with a round box. A click on the box completes the task, a click on the title opens it.
  A task can have a time and then stands at its hour.
- **Contacts:** the people of all accounts in one list, with a search by name, company, address or number.
  The list shows the first number. To put the numbers or addresses of a contact in another order, press
  **Edit** and drag one by its dots. The first one is the main one, in Google Contacts too. Google may change the order of the others.

**Contact lists.** Choose a list in the side panel to see only its contacts. You manage the lists in the account.

- **Google:** the lists are the labels of Google Contacts, and a contact can have several. **No label** holds the
  others. If you delete a label, its contacts stay.
- **CardDAV:** the lists are address books, and a contact is in one of them. If you delete one, its contacts are
  deleted on the server too.

**Export contacts** saves a list, or all contacts of an account, as a `.vcf` file where you choose. From CardDAV
the file has everything that the server has, including photos. From Google it has the fields that the app
shows. **Import contacts** adds the contacts of a `.vcf` file to a list and skips those that are the same there
already. The app does not show photos, but they stay on the server. Google accepts imported contacts one after
another, so a thousand take about a quarter of an hour. You can use the app meanwhile.
- **On a phone:** swipe a message to the right to archive it, or to the left to delete it. **Settings → Mail → Swipes on
  messages** has other actions for each direction: read or unread, star, spam, move to a folder or nothing.
- **Menu of an event, a task or a contact:** click it with the right button or with two fingers, or hold it on a
  touch screen, to edit or delete it. Events and tasks can also be duplicated. On an empty place of the calendar the menu creates something new.
- **Refresh:** the button at the top right of every section asks all accounts for news.
- **Keyboard:** press `?` to see all shortcuts.

- **Repeating events:** choose under **Repeat** in an event how often it comes back, or **Custom…** for a rule of your own: every
  two weeks on certain days, until a date or a number of times. When you change, drag or delete a date of a series, the app
  asks whether you mean this event, this and the following ones, or all.

Not there yet: reminders that ring on a computer. Google gives apps only the day of a task, not its
time. Almanacc therefore writes the time into the notes as a line like `⏰ 18:00`. Your other devices with Almanacc read
it and hide the line; Google Tasks shows it. You can also write such a line in Google Tasks yourself. A time that you set
there in the usual way does not reach Almanacc.
Subtasks appear as ordinary tasks, and completed tasks disappear from the app after 90 days.

## 3. Google setup

*Checked with Google's documentation: December 2026.*

Google Cloud is Google's site for developers. A project there is a registration card for this app. It holds
no mail and no code. The client file from that project tells Google which app is asking. It gives no
access until you sign in and allow it. All of this is free and needs no payment card. You do it
once. Adding an account afterwards takes about a minute.

### Part A: required setup

1. Create a project: <https://console.cloud.google.com/projectcreate>.
2. Check that the new project is selected at the top of the page.
3. Open these four pages and press **Enable** on each:
   [Gmail API](https://console.cloud.google.com/apis/library/gmail.googleapis.com),
   [Google Calendar API](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com),
   [Google Tasks API](https://console.cloud.google.com/apis/library/tasks.googleapis.com) and
   [People API](https://console.cloud.google.com/apis/library/people.googleapis.com), which is for contacts.
   Google then says that you may need to create credentials. That is a hint, not an error. Do not press
   **Create credentials** there.
4. Open <https://console.cloud.google.com/auth/overview> and press **Get started**. Enter the app name
   `Almanacc` and your email address, choose the audience **External**, enter a contact address, accept
   the policy and press **Create**.
5. Open **Audience**. Under **Test users**, press **Add users**, enter every Google address that you want to
   connect, and press **Save**.
6. Open **Clients** and press **Create client**. Choose the type **Desktop app**, call it `Almanacc` and
   press **Create**. Download the JSON file at once, because Google shows the secret only this one time.
7. Keep the file in your password manager. Do not send it to anyone and do not commit it.
8. In Almanacc open **Settings → Accounts → Add account → Google account** and press **Choose the client file…**.

This is enough to use the app. Google will ask you to sign in again every 7 days. Part B removes that.

> Google also offers the audience **Personal**. It has no 7-day limit, but only the one account that
> created the project can sign in, and the choice cannot be changed later. Not tested with Almanacc.

### Part B: optional, stop the weekly sign-in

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

1. Open **Audience**, press **Publish app** and confirm. The status should change to **In production**.
2. In Almanacc open **Settings → Accounts**, choose the account and press **Sign in again**. Only a new sign-in gets the
   long-lived access.

You do not need to send the app for verification while fewer than 100 people use it. Google then keeps
showing the warning about an unverified app, which is expected.

> Not tested yet: whether Google accepts a `github.io` address as an authorized domain. If it does not,
> put the same three files on a domain of your own and enter its addresses instead.

### Part C: Android

Android uses the same client file as your computer. The easiest way is to
[bring your accounts from there](#move-to-another-device), so that you need no new sign-in. You can also copy the
client file to the phone and sign in as in part D. When the browser says that Almanacc has the answer, go back to
the app.

> The sign-in on Android was not tested with the real Google yet.

### Part D: add an account

Follow these steps for the first account and for every further one. The client file is needed only once on each
device, so for a second account Almanacc does not ask for it again.

While the project has the status **Testing**, first allow the new address: open
<https://console.cloud.google.com/auth/audience> with the Google account that owns the project, press
**Add users** under **Test users**, enter the address and save. Otherwise Google answers "Access blocked".

1. In Almanacc open **Settings → Accounts → Add account → Google account** and press **Sign in with Google**. Your
   browser opens.
2. Choose the account and sign in. Almanacc never sees the password.
3. On "Google hasn't verified this app" choose **Advanced → Go to Almanacc**. This is right for a client that
   you created yourself. Do not do it for apps that you do not know.
4. Tick the boxes for Gmail, Calendar, Tasks and Contacts, and continue.
5. On a phone press **Open Almanacc** if the app does not come back by itself. The account appears under **Settings → Accounts**. Open it there to give it a name, or
   to switch **Mail**, **Calendar**, **Tasks** or **Contacts** on or off.

Accounts do not move between your devices by themselves. Sign in on each device, or
[export them from one device and import them on the other](#move-to-another-device). The import adds only accounts that
are missing there. To take the access back, open
<https://myaccount.google.com/connections>.

### Part E: when something does not work

| Problem | What to do |
|---|---|
| "Access blocked" or `access_denied` | Add the address under **Audience → Test users**. |
| Tasks or contacts are missing for an account that you added earlier | Enable the Google Tasks API or the People API from Part A, step 3. Then open the account, press **Sign in again** and tick the boxes. |
| **Empty trash** asks for a new sign-in | The Google account was added before version 0.1.11, without the permission to delete for good. Press **Sign in again** and tick all boxes. |
| “No connection” stays | The app tries again at least once a minute. Open the account to see which server does not answer. |
| You have to sign in every week | The project still has the status **Testing**. Follow Part B. |
| **Publish app** cannot be pressed | Fill in all links under **Branding**, as in Part B. |
| "API has not been used in project" or "is disabled" | Enable the API from Part A, step 3, and wait a few minutes. |
| Mail, calendar, tasks or contacts are missing | Its box was not ticked. Open the account and press **Sign in again**. |
| The first download takes long | Google allows about 80 messages a minute. The inbox comes first, spam and trash last, and calendar and tasks at the same time. You can use the app meanwhile. |
| The client secret is lost | Create a new client of the type **Desktop app** and choose its file in the sign-in window. |
| `redirect_uri_mismatch`, or the app refuses the file | The client has the wrong type. Create one of the type **Desktop app**. |
| The sign-in ends after a password change | Google cancels access to mail then. Press **Sign in again**. |

> With a real account, only the sign-in and the download of mail and events have been tried so far.

## 4. Outlook

Outlook arrives in milestone 5, together with its guide.

## 5. iCloud

iCloud does not accept your normal Apple password in other apps. It needs a password made for Almanacc.

1. Check that two-factor authentication is on for your Apple Account. Without it Apple does not offer
   such passwords.
2. Open <https://account.apple.com> and sign in.
3. Open **Sign-In and Security → App-Specific Passwords**.
4. Create a password, call it `Almanacc`, and copy it.
5. In Almanacc press **Add account**, choose **iCloud account**, enter your iCloud address and paste the password.

If iCloud refuses the sign-in, check that you entered an address that ends in `@icloud.com`, `@me.com` or
`@mac.com`. When you change your Apple password, Apple cancels all these passwords. Create a new one then
and enter it under **Settings → Accounts**.

> Not tested yet with a real iCloud account.

## 6. Self-hosted mail

1. Press **Add account** and choose **Selfhosted Mail Account**.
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

CalDAV is a common language for calendars and tasks, and CardDAV the one for contacts. Radicale, a small server for your own computer, speaks both.

1. Press **Add account** and choose **Selfhosted Calendar Account**.
2. Enter the address of the server, for example `https://radicale.example.com`. The app finds all calendars,
   task lists and address books of the user. The address of a single calendar works too.
3. Enter the user name and password of that server, and save. The app signs in first and saves the account
   only if that works.

If the server has its own certificate, see [Your own certificate](#6-self-hosted-mail). An address that starts
with `http://` is not encrypted, so the app asks before it sends your password.

**Away from home.** The app talks directly to the server. A server at home must be reachable from outside,
either directly or through a VPN. Until then your changes wait in the app and go out when the server answers.

Good to know:

- A server without address books is fine. Create the first one under **Contacts**.
- A collection that holds events and tasks appears both as a calendar and as a task list.
- A repeating event can move to another calendar only as a whole, and only within its account.
- Guests are saved, but the app sends them no invitations.
- When you complete a repeating task, it moves on to its next date.
- Tasks that were completed more than 90 days ago stay on the server and are not shown.

> Tested with Radicale 3.9 on the same computer, not with other servers.

## 8. Android widgets and background sync

Hold an empty place of the home screen, choose **Widgets** and then **Almanacc**. There are three:

- **Month and schedule:** the days of the month beside the next events. Tap a day to see its events.
- **Calendar:** a schedule, three days, a week or a month. Before Android 12 only the schedule and the month.
- **Tasks:** your lists with checkboxes. A completed task stays for ten minutes, so that you can take it back.

Each widget has settings of its own: which calendars and task lists it shows, a light or a black background
and, from Android 12, the scale from 80 to 180 %. They open when you add the widget. Later, hold the widget and tap the pencil; before
Android 12, add it again. A widget changes when you leave the app, after each background check and at midnight.

Android starts Almanacc about every 15 minutes to check for mail, even when the app is closed. The
system decides the exact moment and can wait longer to save battery. If you stop the app with
**Force stop** in the Android settings, checks stop until you open the app again.

New mail appears in the notifications of the phone; tap one to open the message, or use
**Delete**, **Mark as read** and **Reply** below it. **Delete** moves the message to the trash. Android 13 and later ask
once whether Almanacc may show them. Because of the 15 minutes, a notification can come later than the
mail. To keep Android from delaying the checks even more, press **Allow** below **Settings → General →
Notifications**. Quiet hours are there too. The notifications themselves are switched in **Settings → Mail**, and each
account has a switch of its own in **Settings → Accounts**.

Events and tasks ring to the minute, also when the app is closed and after the phone restarts. Hidden calendars and
lists stay silent. In quiet hours these notifications come without a sound. Something new in your calendar has to reach
the phone first, with one of the checks.

- **An event** can have up to five notifications. Add and remove them on its card: click the event.
- **New events** begin with the ones that you choose in **Settings → Calendar & tasks**, separately for whole days.
  Events that exist already keep theirs.
- **A task** rings at its time, or earlier if you want that. Whole days and tasks without a time ring at 9:00; you can
  change this too. **Mark as done** in the notification completes the task.

## 9. Where data is stored

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/io.github.deloss-s.almanacc` |
| Windows | `%APPDATA%\io.github.deloss-s.almanacc` |
| Android | the app's private storage |

- `almanacc.sqlite` holds your mail, calendars and settings, and `files` holds attachments. `demo.sqlite` and
  `demo-files` hold demo data.
- Passwords, the Google sign-in and the Google client file are only in the system's keychain (and in a file that you [export](#move-to-another-device)): Keychain on macOS, Credential Manager on Windows. The entries
  are called `io.github.deloss-s.almanacc`. On Android they are in the app's private storage, encrypted with a key
  that never leaves the Android Keystore.
- **The database is not encrypted by the app.** Turn on disk encryption: FileVault on macOS, BitLocker
  or Device encryption on Windows. Android encrypts its storage by itself.
- Android backup is off, so mail is not copied to Google Drive or to a new phone.

- **Do not share this folder between devices** with Syncthing, iCloud Drive or similar programs. They copy a
  database that is in use only in part and can damage it. Mail, calendars and tasks come from your providers
  on every device anyway.

### Move to another device

1. Open **Settings → General → Move to another device → Export** and choose a password for the file. The app saves
   `almanacc-settings.json` where you choose.
2. Copy the file to the other device. There choose **Import** in the same place, or **Import settings and accounts
   from another device** on the first screen, and enter the password.

The file has the settings, the accounts with their passwords and Google sign-ins, and the Google client. It is
encrypted, but whoever knows its password can read your mail, so choose a long one and delete the file afterwards.
An import adds accounts and replaces the settings. Accounts that are there already stay as they are. Mail, calendars
and contacts come from the servers. Which calendars are hidden, and colors you gave them, do not move.

To remove everything, first remove your accounts in **Settings → Accounts**, which also deletes their passwords. Then
delete the app and the folder above. On Android, uninstalling is enough.

## 10. Troubleshooting

| Problem | What to do |
|---|---|
| "The database was created by a newer version of the app" | You started an older build. Install the newer one again. |
| "The sign-in was refused" | Click the message under the account name and enter the password again. iCloud needs an [app-specific password](#5-icloud). |
| "Google asks you to sign in again" | Open the account and press **Sign in again**. If it happens every week, see [Part B](#part-b-optional-stop-the-weekly-sign-in). |
| "No connection" | Nothing is lost. Changes and mail wait in the app and go out when the server answers. |
| "The certificate of the server is not trusted" | See [Your own certificate](#6-self-hosted-mail). If you did not change the certificate, find out why it changed before you trust it. |
| macOS asks for access to the keychain after an update | The app is not signed by a registered developer, so every new build looks like another app. Allow it, or remove the account and add it again. |
| "The message may or may not have arrived" | The connection broke before the server confirmed it, and the message is not in Sent. The app never repeats it by itself and puts it back in Drafts. Ask the recipient, or send it again. |
| Android says "No connection" for a server at home | Android 17 lets apps use your own network only with your permission. Allow **Nearby devices** in the Android settings under **Apps → Almanacc → Permissions**. Outside your home you also need your VPN. |
| No notifications on Android | Open **Settings → General** in the app and press every **Allow** that you see there. On a Samsung phone, also check in the Android settings under **Apps → Almanacc → Battery** that it says **Unrestricted**. |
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

Nothing runs these on a server, so run them on your computer before a release.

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

The CalDAV test needs [Radicale](https://radicale.org), for example from `python3 -m venv` and
`pip install radicale`, and starts its own server in a temporary folder:

```bash
ALMANACC_RADICALE=/path/to/bin/radicale cargo test -p almanacc-providers --test radicale
```

The Google tests use a small stand-in for Google that runs on your computer. You can also try the app with it.
Start the stand-in, then a debug build that points to it. Sign in with any client file of the type
"Desktop app" whose secret is `made-up`:

```bash
cargo test -p almanacc-providers --test google serve -- --ignored --nocapture
```

```bash
ALMANACC_GOOGLE=http://127.0.0.1:48123 npm run tauri dev -- --config '{"identifier":"io.github.deloss-s.almanacc-test"}'
```

The other identifier keeps your real mail and passwords apart from the test.

The hostile mail test opens a window for about 35 seconds and prints `PROBE RESULT`. Run it after every
change to the sanitizer, the message frame or the Tauri version:

```bash
cargo run -p almanacc --features mail-probe
```

### Build

One command on a Mac builds the installers of all systems and puts them into `/installers`. The folder is not committed.

```bash
ci-cd-exec/build.sh
```

It installs the tools that are missing, **deletes the old build first**, builds a new one from `main` and cleans up after itself. Downloaded packages and compiled libraries stay for the next build.

| File | For |
|---|---|
| `Almanacc-<version>-macOS.dmg` | Macs with an Apple chip |
| `Almanacc-<version>-Windows-setup.exe` | 64-bit Windows |
| `Almanacc-<version>-Android.apk` | 64-bit phones |

To build only one of them, add its name: `ci-cd-exec/build.sh windows`, `macos` or `android`.

- **The Windows installer has never been started on Windows yet.**
- The APK is signed with the debug key of your computer, `~/.android/debug.keystore`. A phone accepts updates only
  with the same key.
- None of the installers is signed by a registered developer, so the systems warn when you open them.

### Release

Raise `version` in `src-tauri/tauri.conf.json`, commit, then:

```sh
ci-cd-exec/push.sh             # or: ci-cd-exec/push.sh "Notes"
```

It pushes `main` and publishes the three files as release `v<version>` on both git servers, `origin` (Forgejo) and `origin-gh` (GitHub). If `installers/` has no build of this commit, it builds first. Without new notes, the message of the commit that set the version is used. If the version is out already and the app has not changed, only the code is pushed. It needs `jq` and a signed-in `gh`.

Forgejo and this Mac keep only the latest release, GitHub keeps all of them.

### Project structure

| Folder | Contents |
|---|---|
| `crates/core` | data model, storage, sync engine, HTML sanitizer |
| `crates/providers` | mail and calendar providers: IMAP and SMTP, Google, and the demo |
| `src-tauri` | the Tauri app, its commands and the Android project |
| `plugins/android` | Kotlin code: background sync and widgets |
| `ui` | the Svelte interface |
| `scripts` | building the installers |
| `notes` | [architecture](notes/architecture.md), [decisions](notes/decisions.md) and the milestone 0 proofs: [background sync](notes/android-background.md), [hostile mail](notes/html-mail.md) |
| `docs` | public web pages for Google's console; the app does not use them, so put nothing else there |
| `SPEC.md` | the development specification |

`/local-files` is for private local files, such as the Google client JSON, and is never committed.
