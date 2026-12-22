# Almanacc: development specification

You are building a personal mail, calendar and tasks client for one user. This file is the source of truth. Read all of it before writing code, then work milestone by milestone (section 12).

The name is **Almanacc**, always with a double "c": an almanac (calendar) that ends in "cc" (a copy of an email). Keep the display name in one constant. Use `io.github.deloss_s.almanacc` as the bundle/package identifier.

## 1. Goal

One app for macOS, Windows and Android that shows mail, calendars and tasks from Google, Outlook, iCloud, any self-hosted mail server, and CalDAV servers such as Radicale.

Fixed requirements:

- **Client only.** No backend, relay, telemetry or analytics. The app talks directly to the providers.
- **One user.** Not published in any store. No billing, onboarding funnel or app-level accounts.
- **One codebase** for all three platforms.
- **An installed application, not a website.** It has its own window, icon and installer, works without a browser, and opens no local web server for its UI. HTML and CSS are used only inside the Tauri window. The browser opens only for OAuth sign-in and for links the user clicks.
- **One sign-in per account.** Adding a Google account enables its mail, calendar, tasks and contacts together. The same applies to Outlook, and to iCloud for mail and calendar.
- **CalDAV accounts stand alone.** Radicale is added without any mail account.
- **Modern Google look** (Material 3), based on the owner's GFiles project.

Not in scope: iOS, Linux packages, a web version, chat, PGP/S-MIME, AI features, settings sync between devices.

## 2. Account types

| Type | Sign-in | Mail | Calendar | Tasks | Contacts |
|---|---|---|---|---|---|
| Google | OAuth 2.0 | Gmail API | Google Calendar API | Google Tasks API | People API |
| Outlook | OAuth 2.0 | Microsoft Graph | Microsoft Graph | Microsoft To Do (Graph) | No |
| iCloud | Apple ID + app-specific password | IMAP/SMTP | CalDAV | Not available | No |
| Self-hosted mail | Login + password | IMAP/SMTP | Optional CalDAV | Optional CalDAV | Optional CardDAV |
| CalDAV (Radicale) | URL + login + password | None | CalDAV | CalDAV `VTODO` | CardDAV |

Notes:

- **Outlook:** do not send over SMTP. SMTP AUTH is disabled on many new Outlook.com mailboxes. Use Graph for everything.
- **iCloud:** IMAP `imap.mail.me.com:993` (TLS), SMTP `smtp.mail.me.com:587` (STARTTLS), CalDAV `https://caldav.icloud.com`. Modern Apple Reminders are not exposed over CalDAV, so show no task lists for iCloud.
- **Self-hosted:** try autodiscovery (SRV records, Mozilla autoconfig), then allow manual entry of host, port, security and login. Test the connection before saving.
- **CalDAV:** discover the principal, calendar home and collections from the base URL (RFC 6764, RFC 4791). Also accept a direct collection URL.

Each account has a display name, color, per-service on/off switches and a "Remove" action that deletes its local data and secrets.

## 3. Technology

| Part | Choice |
|---|---|
| Shell | Tauri 2 (current stable) |
| Core | Rust, async with Tokio |
| UI | TypeScript, Svelte 5, Vite |
| Storage | SQLite with FTS5, WAL mode, versioned migrations |
| Android native parts | Kotlin, as a Tauri plugin in this repo |

Rules:

- Protocol, sync, parsing and storage logic lives in Rust. The UI only renders state and sends commands.
- Use maintained crates for IMAP, SMTP, MIME, iCalendar, recurrence and HTML sanitizing. Check maintenance status and license before adding one.
- Verify API behavior in current official documentation. Provider rules change, and this spec may be out of date.
- If a choice here proves unworkable, stop, explain why, and propose an alternative before switching.

Suggested layout:

```text
/crates/core         domain model, storage, sync engine, outbox
/crates/providers    google, microsoft, imap_smtp, caldav
/src-tauri           Tauri app, commands, platform glue
/plugins/android     Kotlin plugin: background sync, Keystore, notifications
/ui                  Svelte app
/docs                pages for Google's console only, not part of the app (section 11.3)
/notes               architecture notes and decisions
```

Providers implement shared traits (`MailProvider`, `CalendarProvider`, `TaskProvider`) with capability flags, so that the UI never branches on provider names.

## 4. Interface

### 4.1 Visual reference

Reference: <https://github.com/deloss-s/gfiles>. Study `web/style.css`, `web/app.js` and the screenshots in `docs/`.

- Reuse its design tokens: surfaces, primary colors, selected state (`#c2e7ff` in light theme), shadows, easing, radii, and both themes.
- Keep its character: a tinted window background, a large rounded white content surface, a pill-shaped search bar, a prominent "New" button, pill-shaped selected navigation items.
- Do not copy Gmail's current layout. The owner considers it outdated. Aim for generous spacing, clear hierarchy, few borders and calm motion.
- Do not use Google logos or product icons as the app's branding.
- Wordmark: "Almana" in the normal text color and "cc" in the primary color, in both themes.
- App icon: an original, simple mark that combines an envelope and a calendar page, readable at 16 px. Propose 3 variants in milestone 1 and let the owner choose. Provide a monochrome version for the Android themed icon and the macOS menu bar.
- Fonts: bundle an openly licensed font (check Google Sans Flex first, otherwise Roboto Flex). Load nothing from the network.
- Follow the system theme, with a manual override.

### 4.2 Desktop layout

From left to right:

1. **Rail:** narrow, icons with labels. **Mail**, **Calendar**, **Tasks**, **Contacts**. Accounts and settings at the bottom.
2. **Section panel:** collapsible, content depends on the section.
3. **Main content.**
4. **Tasks panel:** Calendar section only, on the right, collapsible.

Panel widths and collapsed states persist between launches.

### 4.3 Mail

- **Section panel:** "Compose" button; each account as a collapsible group with its Inbox, Starred, Drafts, Sent, Archive, Spam, Trash, folders or labels and unread counts. Collapsed, only the list of accounts remains. The context menu creates, renames and deletes folders.
- **List:** conversations, virtualized, with sender, subject, snippet, date, attachment mark, star, unread state and account color. Date group headers. Compact and comfortable density.
- **Reading pane:** right of the list on wide windows, full width on narrow ones. Older messages in a thread are collapsed, and every message can be.
- **Actions:** archive, trash, spam, read/unread, star, move, label (where supported), reply, reply all, forward. Available through hover buttons, context menu, keyboard and multi-select.
- **Undo** for archive, move and trash.
- **Composer:** rich text, To/Cc/Bcc with suggestions from local mail history, sender account selector, signature per account, attachments by button, drag and drop, and paste, inline images, collapsed quoted text, autosaved drafts synced to the provider.
- **Undo send:** configurable delay, 10 seconds by default.
- **Replies** default to the account that received the message.

### 4.4 Calendar

- **Section panel:** "New event" button, mini month, and calendars grouped by account with checkboxes and colors that the user can change.
- **Export:** save a calendar as an `.ics` file from the settings of its account.
- **Managing calendars:** create, rename and delete calendars in the settings of the account.
- **Views:** Day, Week, Month, Agenda, and three days on phones. A sideways swipe turns the page. "Today" button and a current-time line.
- **Editing:** click or drag to create, drag to move, drag edges to resize, quick popover, and a full editor.
- **Event fields:** title, calendar, start, end, all-day, time zone, repeat, location, description, reminders, guests.
- **Recurring events:** ask whether an edit or deletion applies to this event, this and following, or all.
- **Invitations:** show a card in the message with date, conflicts, and Accept / Maybe / Decline.
- Read-only calendars are marked and cannot be edited.

### 4.5 Tasks

- A section of its own with a card for each list, and a panel beside the calendar.
- Lists from every account that supports tasks, grouped by account. For CalDAV, each collection that supports `VTODO` is a list.
- Create, rename and delete lists. Hide lists with checkboxes. All of this is in the settings of the account.
- Add, edit, complete, reopen, delete, reorder where supported. Completed tasks are collapsed.
- Fields: title, notes, due date, priority and subtasks where supported.
- Hide fields that the provider does not support. For example, the Google Tasks API returns a due date without a time.
- Dated tasks can also appear in the calendar grid (toggle).

### 4.6 Android layout

- Bottom navigation: **Mail**, **Calendar**, **Tasks**, **Contacts**.
- Section panel becomes a drawer. The list and message are separate screens. "Compose" is a floating button.
- Three home screen widgets: month with schedule, a large calendar (schedule, three days, week or month) and tasks with checkboxes. Each has its own choice of calendars and task lists.
- Configurable swipe actions, pull to refresh, correct system Back behavior, edge-to-edge insets, usable with the keyboard open.
- Share target for text and files, and `mailto:` handling.

### 4.7 Search and keyboard

- One search bar per section. Local results appear immediately; a provider-side search can extend mail results.
- Operators: `from:`, `to:`, `subject:`, `has:attachment`, `is:unread`, `is:starred`, `in:`, `before:`, `after:`.
- Desktop shortcuts for navigation, compose, reply, archive, delete, star and search, with a `?` overlay listing them.

### 4.8 Language and accessibility

- English UI. Keep every string in locale files so that Russian can be added without code changes.
- Dates, first day of week and 12/24-hour time follow the system locale.
- Full keyboard access, visible focus, screen-reader labels, WCAG AA contrast, and reduced-motion support.

## 5. Sync and offline

- The local database feeds the UI. The UI never waits for the network to render.
- Every change applies locally first and enters a persistent **outbox**. The outbox retries with exponential backoff and survives restarts.
- An operation that fails permanently is rolled back locally and reported to the user with a reason.
- Never send the same message twice. After an ambiguous send failure, check the Sent folder by `Message-ID` before retrying.
- Initial sync downloads recent mail first (default: 90 days with bodies). Older mail loads on scroll or through search. The period is configurable per account.
- Attachments download on demand and use a size-limited cache.

Incremental sync per provider:

| Provider | Method |
|---|---|
| Gmail | `history.list`; full resync when the history ID has expired |
| Google Calendar | `syncToken`; full resync on HTTP 410 |
| Google Tasks | `updatedMin` with deleted and hidden items included |
| Microsoft Graph | delta queries |
| IMAP | `UIDVALIDITY` and UIDs, with CONDSTORE/QRESYNC when available; IDLE on the inbox while running |
| CalDAV | `sync-collection`; fall back to CTag and ETag comparison |

- Gmail and Graph are polled while the app runs (default: every 60 seconds), because their push systems need a server. Respect `Retry-After` and rate limits.
- CalDAV writes use `If-Match`. On conflict, fetch the server version, keep it, and show the local version to the user so that nothing is lost silently.
- Preserve iCalendar properties the app does not understand when writing an item back.
- Append sent messages to the Sent folder for IMAP accounts only when the server does not already do so. Detect duplicates by `Message-ID`.

Calendar correctness:

- Support `RRULE`, `RDATE`, `EXDATE` and `RECURRENCE-ID` overrides.
- Store the original time zone. Expand recurrences in that zone so that events keep their local time across DST changes.
- Treat all-day events as dates, never as midnight timestamps.

## 6. Background work and notifications

- **Desktop:** closing the window keeps the app in the tray or menu bar (setting). Launch at login is optional and off by default.
- **Android, scheduled mode (default):** WorkManager, 15-minute minimum interval. Explain in the UI that the system may delay checks.
- **Android, persistent mode (optional):** foreground service with a permanent notification, using IDLE for IMAP and short polling for others. Choose the service type according to current Android rules, including time limits.
- Background sync must run in the Rust core without starting the WebView. Prove this in milestone 0.
- Notifications for new mail, event reminders and due tasks. Mail notifications offer Archive, Mark as read and Reply where the platform supports it.
- Per-account switches and quiet hours. Never notify for mail found during initial sync.

## 7. Security and privacy

Email content is untrusted input.

- Sanitize HTML in Rust with an allowlist. Render it in a sandboxed iframe without scripts, forms, top navigation or access to Tauri commands.
- Apply a strict Content Security Policy to the app and the message frame.
- Block remote images by default, with "Show images" per message and "Always show from this sender".
- Links open in the system browser. Show the real destination on hover, and warn when the visible text is a different domain.
- Dark theme must not make message text unreadable. Provide "Show original colors".
- Store tokens and passwords only in the macOS Keychain, Windows Credential Manager, or storage protected by Android Keystore. Never in SQLite, config files or logs. The one exception is the file that the user exports to move settings and accounts to another device: it is always encrypted with a password of the user.
- Verify TLS certificates. For self-hosted servers, allow the user to trust one specific certificate or CA. Do not offer a global "ignore errors" switch.
- Warn before allowing an unencrypted connection.
- Logs exclude message content, addresses, tokens and full URLs with credentials.
- Give the WebView only the Tauri capabilities it needs.
- The local database is not encrypted by the app. State this in the README and recommend disk encryption.

## 8. OAuth

General:

- Authorization Code flow with PKCE in the **system browser**, never in an embedded WebView.
- Desktop uses a loopback redirect on `127.0.0.1` with a random port, and validates `state`.
- Client credentials are the owner's own. They are imported in Settings and kept in secure storage. They are never compiled in or committed.
- Add `client_secret*.json`, `.env*` and signing keys to `.gitignore` in the first commit.

Google:

- Settings has "Import Google client JSON", which accepts the file downloaded from Google Cloud and validates that it is a Desktop client.
- Request `gmail.modify`, `calendar`, `tasks`, plus `openid` and `email`. Request offline access so that a refresh token is issued.
- The user can decline individual scopes. Check what was granted and enable only those services.
- In Google's **Testing** status, authorization expires after 7 days. On `invalid_grant`, show "Sign in again" for that account. Keep its local data and outbox.
- Android needs a separate OAuth client bound to the package name and signing certificate SHA-1. Loopback redirects and custom URI schemes are restricted there, so check Google's current guidance before choosing the method. It must support several Google accounts and background token refresh.

Microsoft:

- Public client with PKCE. The user enters only the Client ID.
- Request `offline_access`, `User.Read`, `Mail.ReadWrite`, `Mail.Send`, `Calendars.ReadWrite`, `Tasks.ReadWrite`.
- Support both personal and work accounts. Show a clear message when an organization requires admin consent.

## 9. Performance targets

Measured with 100,000 messages in the database:

- Cold start to a usable inbox: under 2 seconds on desktop, under 3 seconds on a mid-range Android phone.
- Opening a downloaded message: under 150 ms.
- Local search: first results under 200 ms.
- Scrolling stays smooth in lists of any length.

## 10. Quality

- Unit tests: MIME parsing, sanitizer (including known XSS samples), threading, recurrence, DST, time zones, ICS round trips, outbox state machine.
- Integration tests against disposable containers: an IMAP/SMTP server and Radicale.
- Google and Microsoft clients are tested against recorded, anonymized responses. Real credentials never enter the repository or CI.
- UI tests for core flows with a mock provider.
- A **demo mode** with generated data, so that the UI can be developed and reviewed without accounts.
- `cargo fmt`, `clippy` with warnings denied, TypeScript strict mode, linting and tests run in CI.
- Actions in CI are Forgejo-compatible and placed in `.forgejo/workflows/`. macOS builds need a Mac, so provide a documented local build command.

Never claim that something works on a platform where it was not run. List what still needs a manual check on a real account or device.

## 11. README

The README is a deliverable with the same priority as code. Write it in English, for the owner: someone comfortable with a computer who has never used Google Cloud. Use short numbered steps, one action per step, exact button names and direct links. Explain a term the first time it appears.

Sections, in order:

1. What the app is, screenshots in both themes, supported accounts table.
2. Install and first launch on each platform, including the warnings shown for unsigned apps.
3. **Google setup** (11.1).
4. **Outlook setup** (11.2).
5. iCloud: how to create an app-specific password.
6. Self-hosted mail.
7. Radicale/CalDAV, including the fact that a home server must be reachable from outside, directly or by VPN, to sync away from home.
8. Android background modes and battery settings.
9. Where data and secrets are stored, and how to remove everything.
10. Troubleshooting.
11. Development: prerequisites, run, test, build for each platform, project structure.

### 11.1 Google setup section

This section must be complete enough to follow without outside help. Before writing it, check the current console wording in official documentation, and date the section ("Checked: month year").

**Introduction, in plain words**

- Google Cloud Console is Google's site for developers. A project there is a registration card for this app. It holds no mail and no code.
- The Client ID tells Google which app is asking. It gives no access until the user signs in and allows it.
- It is free for this use. No payment card or Free Trial is needed.
- The setup is done once. Adding each account afterwards takes about a minute.

**Part A: required setup**

1. Create a project: <https://console.cloud.google.com/projectcreate>.
2. Check that the new project is selected at the top of the page.
3. Open <https://console.cloud.google.com/apis/library> and enable **Gmail API**, **Google Calendar API** and **Google Tasks API**.
4. Explain that the message "To call this API from your own applications, you may need to create credentials" is a hint, not an error, and that "Create credentials" should not be pressed there.
5. Open <https://console.cloud.google.com/auth/overview>, press **Get started**, and fill in the app name, support email, audience **External** and contact email.
6. In **Audience → Test users**, add every Google address that will be connected.
7. In **Clients → Create client**, choose **Desktop app** and download the JSON immediately, because the secret may not be shown again.
8. Store the file in a password manager. Do not commit it or send it to anyone.
9. In Almanacc, open **Settings → Google → Import client JSON**.

State clearly at the end of Part A: "This is enough to use the app. Google will ask you to sign in again every 7 days. Part B removes that."

**Part B: optional, stop the weekly sign-in**

- Explain why a website appears here: the app does not need one, but Google's console asks for links to a home page and a privacy policy before it allows **Publish app**. Without them the button can stay disabled with "you must complete your configuration on the Branding page", even though the fields look optional.
- Say that the pages are already in the repository, in `/docs`, and that the reader only switches on GitHub Pages.
- Give click-by-click steps: open **Settings → Pages** of this repository, choose **Deploy from a branch**, branch `main`, folder `/docs`, save, wait, and open the address to check it. Note that on a free GitHub plan this needs a public repository.
- Give the exact values for **Branding**:
  - Application home page: `https://deloss-s.github.io/Almanacc/`
  - Privacy policy: `https://deloss-s.github.io/Almanacc/privacy.html`
  - Terms of service: `https://deloss-s.github.io/Almanacc/terms.html`
  - Authorized domain: `deloss-s.github.io`
  - App logo: leave empty, because uploading one triggers verification.
- Give the same values for the case where the pages are on the owner's own domain.
- Then: **Audience → Publish app → Confirm**. The status should be **In production**.
- Explain that verification is not needed for personal use under 100 users, and that the "unverified app" warning is therefore expected.
- Tell the reader to sign in again once after publishing, so that a new long-lived token is issued.
- GitHub Pages addresses have not been confirmed to be accepted as an authorized domain. Test this if possible, otherwise say so and give the own-domain route as the fallback.

**Part C: Android**

- Not needed as built: Android uses the desktop client, see decision 42 in `/notes`. The plan was: create a second client of type **Android** in the same project.
- Give the package name and the exact command that prints the SHA-1 of the signing certificate, for both debug and release builds.
- Describe any extra console setting that the chosen sign-in method needs.

**Part D: adding an account**

1. **Add account → Google** opens the system browser.
2. Choose the account and sign in. The app never sees the password.
3. On "Google hasn't verified this app", choose **Advanced → Go to Almanacc**. Explain why this is expected for one's own app, and that it should not be done for unknown apps.
4. Tick all requested permissions.
5. Return to the app. The account appears in Mail, Calendar and Tasks.

Also explain that sign-in is separate on each device, and how to revoke access at <https://myaccount.google.com/connections>.

**Part E: Google troubleshooting table**

Cover at least:

- access blocked or `access_denied`: the address is not in Test users;
- sign-in lost every week: the status is still Testing;
- **Publish app** disabled: Branding is incomplete;
- "API has not been used in project" or "is disabled": an API was not enabled;
- calendar or tasks missing: a permission was not ticked;
- lost client secret: create a new one or a new client, then import it again;
- `redirect_uri_mismatch`: wrong client type.

### 11.2 Outlook setup section

Same style. Cover registering an app in Microsoft Entra, account types (personal and work), the "Mobile and desktop applications" platform with the redirect URI the app uses, required delegated permissions, copying the Client ID, and common errors. Check whether a personal Microsoft account can currently register an app without a directory, and document the working route.

### 11.3 Pages for Google's console

The first version of these files is already in the repository, because the owner publishes them before development starts. Keep them at the same paths. In milestone 4, check them against what the app really does and update them yourself. The owner should not have to edit them. `/docs` is published on the web, so put nothing else there.

- `/docs/index.html`: what Almanacc is, that it is a personal app not offered to the public, which Google data it uses (Gmail, Calendar, Tasks) and why. Link to the other two pages.
- `/docs/privacy.html`: what data is accessed, how it is used, that it stays on the user's devices and goes only to the connected providers, where tokens are stored, no sale, advertising or AI training, how to delete data and revoke access, and a statement of compliance with the Google API Services User Data Policy, including Limited Use. Include the date of the last update.
- `/docs/terms.html`: personal non-commercial app, provided as is, no warranty.

Rules:

- Static HTML with inline CSS, no scripts, trackers or external files. Match the app's style in both themes.
- Use relative links, so that the pages work on any address.
- Every statement must match what the app really does. Review the pages whenever scopes, storage or data flow change.
- For contact, link to `https://github.com/deloss-s`. Do not publish the owner's email address.
- The app does not bundle, open or depend on these pages, and they are not needed to build or run it.

The repository is <https://github.com/deloss-s/Almanacc>.

## 12. Milestones

Finish each milestone, run its checks, update the README, commit, and summarize what works, what is untested and what needs the owner. Wait for the owner's confirmation before starting the next one.

**0. Foundation and risk check**
Repository, CI, Tauri app on desktop and Android, database migrations, demo mode. Prove two risky points: Rust sync running from Android WorkManager with the UI closed, and safe rendering of hostile HTML mail.
*Done when:* the app starts on macOS and Android, and both proofs are documented in `/notes`.

**1. UI shell**
Rail, panels, Mail and Calendar screens, tasks panel, settings, both themes, mobile layout, all on demo data.
*Done when:* the owner has approved the look.

**2. IMAP mail**
iCloud and self-hosted accounts, unified inbox, reading, composing, actions, outbox, search, desktop notifications.
*Done when:* a day of normal mail use works, including going offline and back.

**3. CalDAV calendar and tasks**
Radicale and iCloud calendars, tasks from Radicale, recurrence, reminders.
*Done when:* changes round-trip with Radicale and other clients without losing data.

**4. Google**
OAuth, Gmail, Calendar, Tasks, README section 11.1 in full, and a review of the pages from section 11.3.
*Done when:* the owner has connected an account by following only the README.

**5. Outlook**
Graph mail, calendar, To Do, and README section 11.2.
*Done when:* the owner has connected an account by following only the README.

**6. Android**
Native sign-in, both background modes, notifications, sharing, signed APK.
*Done when:* new mail arrives with the app closed and the phone locked.

**7. Polish**
Invitations, snooze (local to the device, labeled as such), simple local rules, performance targets, Windows and macOS packages, final README review.
*Done when:* section 9 targets are measured and met, or the gaps are reported.

## 13. How to work

- Start by replying with a short plan for milestone 0 and any contradictions you found here. Ask only questions that block that milestone.
- Record notable decisions in `/notes/decisions.md`: what, why, and what was rejected.
- Never ask the owner to paste passwords, tokens or the client JSON into the chat.
- Never delete or send real mail in tests. Use a dedicated test account or containers.
- Prefer a small working feature over a broad unfinished one. Leave no fake buttons outside demo mode.
