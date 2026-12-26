# Decisions

Newest last. Each entry says what was decided, why, and what was rejected.

## 1. The identifier is `io.github.deloss-s.almanacc` in the Tauri config

The specification asks for `io.github.deloss_s.almanacc`. Tauri refuses an underscore, because Apple
bundle identifiers allow only letters, digits, hyphens and periods. Android package names allow
underscores but not hyphens. With the hyphen in `tauri.conf.json`, Tauri generates the package name
`io.github.deloss_s.almanacc` for Android, so the Android name is exactly the one in the
specification. Use that one for Google's Android client.

*Rejected:* a name without any separator, because it would match neither the specification nor the
GitHub account.

## 2. "No local web server" applies to the UI only

Desktop OAuth needs a loopback listener (specification, section 8), while section 1 forbids a local
web server for the UI. The release app serves its UI through Tauri's custom protocol. A loopback
listener will exist only while a sign-in is in progress. The Vite server runs only in development.

## 3. Message HTML never reaches the UI code

The UI gets the address of a frame, and Rust serves the cleaned document at that address with its own
Content Security Policy header. See [html-mail.md](html-mail.md).

*Rejected:* `srcdoc`, because such a frame inherits the app's policy. Allowing remote images in one
message would then mean allowing them in the whole app.

## 4. Links in messages are handled outside the frame

The frame has no scripts, so nothing in it can report a click. Links use `target="_blank"`. The window
refuses to open or navigate anywhere and passes `http`, `https` and `mailto` addresses to the system.
The address under the pointer is drawn with CSS.

*Rejected:* `allow-same-origin` with listeners added from the app. It weakens the sandbox.

## 5. Demo data has its own database

Demo mode uses `demo.sqlite`, real data uses `almanacc.sqlite`. Generated and real mail can never mix,
and leaving demo mode deletes nothing.

## 6. Android backup is off

By default Android copies app data to the user's Google Drive and to a new phone. That would send mail
to a party that is not the mail provider, so the manifest turns both off.

## 7. TypeScript stays on 6.x for now

`typescript-eslint` 8.77 does not support TypeScript 7. Revisit when it does.

## 8. The font is Roboto Flex

The specification prefers Google Sans Flex, but its package has no Cyrillic letters, so Russian text
fell back to the system font. Roboto Flex has them. The owner left the choice to us.

## 9. The core keeps the interface settings as text

Theme, density, panel sizes and signatures are one JSON value in the main database. Rust stores it
without reading it, so a new interface setting needs no migration.

## 10. Undo for sending is a delay in the app

Until the delay ends, the message is an ordinary saved draft. If the app closes in that time, nothing is
sent and the draft stays. The outbox in milestone 2 replaces the demo's sending.

## 11. Android Back and system bars are handled in `MainActivity.kt`

Back first asks the interface to close its top layer and leaves the app only when there is none. The
sizes of the system bars come from Android too, because the WebView did not report them reliably.

*Rejected:* browser history entries for open layers. Back closed the app instead of the message.

## 12. Icons are paths from Material Icons

They are copied into `ui/src/lib/icons.ts` and use the Apache License 2.0. Nothing is loaded from the
network.

## 13. The app icon is variant 5

The owner wanted it more colorful, in the style of Google, and chose this one. It keeps the shape of variant 1, an
envelope that is a page of a calendar: a blue flap and three days in green, yellow and red. The other variants stay in `src-tauri/icons/variants`.

## 14. A message without confirmation is never sent again automatically

If the connection breaks after the message was handed over, nobody can tell whether it left. The app
looks in the Sent folder. If the message is not there, it returns to Drafts with a notice, and the user
decides. A second copy would be worse than a question.

## 15. Server discovery asks only the user's own domain

The app reads SRV records and the autoconfig file of the mail domain. *Rejected:* the central database of
Mozilla, because it would tell a third party which mail domain the user has.

## 16. CONDSTORE without QRESYNC

Deleted messages are found by comparing the UIDs of a folder. That works on every server and is cheap at the
size of a personal mailbox. QRESYNC would add a second path that needs its own tests.

## 17. The mail test uses the Dovecot program, not a container

It starts in a second, needs no Docker and can be cut off from the network. On macOS, Dovecot dropped TLS
connections by itself, so the test puts its own TLS proxy in front. Dovecot must
not run as root.

## 18. Sections without a function are hidden for real accounts

Calendar appears when an account uses it. Tasks appear when an account has them. A Google account
that was added before the app knew tasks shows how to allow them.

## 19. Android keeps passwords with a key of the Android Keystore

`SecretStore.kt` encrypts them with AES-256-GCM and saves the result in the private storage of the app. The key
never leaves the Keystore and works while the phone is locked, because the background check needs it. Rust calls
the class directly, since that check has no window and so no Tauri plugin. *Rejected:* `EncryptedSharedPreferences`,
which Google no longer develops.

## 20. All transactions take the write lock at the start

On Android the window and the background check run in one process with separate connections. A transaction
that began with a read failed at once with "database is locked". For the same reason only one of them at a
time prepares the data.

## 21. TLS uses `rustls` with `aws-lc-rs`

It checks certificates against Mozilla's list, which is built into the app (`webpki-roots`), so it behaves the
same on every system. A private authority that is installed only in the system does not count. A certificate that the user trusts is compared by its
fingerprint and is valid for one account only.

## 22. Google came before CalDAV

The owner asked for it. Gmail, Google Calendar and Google Tasks are done, CalDAV followed. The list of
account kinds already shows Microsoft and self-hosted calendars, as the owner wanted, but they cannot be
chosen and say so.

## 23. Accounts are the second page of the settings

They used to have a page of their own above Settings. The owner wanted them in the settings, after General. With all
services of all accounts switched off there is no section to show, so the window leads to this page.

## 24. Google scopes are `mail.google.com`, `calendar`, `tasks` and `contacts`

Only `mail.google.com` allows deleting mail for good, which **Empty trash** does. Accounts from before 0.1.11 have
`gmail.modify`. Everything else works with it, and emptying the trash asks for a new sign-in. *Rejected:* moving the
messages out of the trash one by one, because Gmail has no other way to delete them.

## 25. The other version wins when an event was changed in two places

The user sees a notice with their own version. *Rejected:* overwriting, because guests may already rely on the
other version.

## 26. Side panels are grouped by account, without a common inbox

The owner asked for it. Everything of an account is under its name, and folded up there is only the list of
accounts. Search still covers all of them. *Replaces* the common mailboxes of the specification.

## 27. An account has a name of its own beside the sender name

`accounts.label` is for the user, `accounts.name` goes into the From line. *Rejected:* one field for both,
because "Work" would then be what recipients see.

## 28. A lost answer to a new Google task is resolved by comparing

Google chooses the identifier of a task, so a repeated request would create a second one. After a lost answer
the app looks for an unknown task with the same content. If the user edits the task in that moment, a double
is possible. Fields that were changed in different places are merged, the same field follows decision 25.

## 29. Folder changes are not queued

Creating, renaming and deleting folders needs a connection and reports the result at once. A queued rename would
have to be merged with changes from other devices and with waiting moves. *Rejected:* the outbox, as for messages.

## 30. A calendar's own color stays on the device

`calendars.own_color` hides the color of the provider and survives a sync. *Rejected:* writing it to Google,
which would change the color in every other app of the user.

## 31. iCalendar files are edited in place

`ics.rs` keeps every line that it does not understand, so that alarms, attachments and private fields of other
programs survive. *Rejected:* writing the file anew from the fields of the app.

## 32. A single date of a series is an exception

A changed date becomes an override and a deleted one an exception, as with Google in this app. A single date cannot
move to another calendar. Decision 63 is about all dates and the following ones.

## 33. No invitations over CalDAV

Radicale sends none, and the calendar account has no mail address to send them from. The editor says so as soon as
guests are entered.

## 34. An export comes from the server

The device has only one year back and two ahead, with every date of a series on its own. A file made of that would
be incomplete. *Rejected:* exporting the local copy, although it would work without a connection.

## 35. A hidden task list is hidden everywhere

`task_lists.visible` applies to the calendar and to the tasks panel, so that one checkbox means one thing. The switch
of an account still concerns only the calendar.

## 36. A Google label is a contact list

Google's labels and the address books of CardDAV do the same job, so both are lists. A Google contact can be in
several, and "No label" holds the rest, so that every contact is in some list and can be hidden. *Rejected:* one
list per Google account, which would leave nothing to hide or export by itself.

## 37. Photos of contacts are neither loaded nor shown

They would need a download for each contact. The app leaves them on the server, and an import into CardDAV and an
export from there keep them.

## 38. A server without contacts is no problem

Many CalDAV servers have none. Only a clear answer counts as "none": after an error, or if the app already has
contacts of the account, the problem is shown and nothing is deleted.

## 39. An import invites nobody

CalDAV servers are told so with `SCHEDULE-AGENT=NONE`. In Google the guests move to the description, because as
guests they would get mail as soon as the user changes the event. *Rejected:* dropping them silently.

## 40. Google gets a time zone of the same clocks

Google wants an official name for series, but Outlook and others write names of their own. The app takes the first
official zone whose clocks agree for three years after the event begins. *Rejected:* a table of Windows names.

## 41. Accounts move in an encrypted file

The file has passwords and Google sign-ins, so there is no export without a password. The key comes from
PBKDF2-SHA256 with 600,000 rounds, the encryption is AES-256-GCM. Both are in the crypto library that TLS already
uses. An import never changes an account that is there, because the file may be older. *Rejected:* a plain file, a
file without passwords, and sharing the data folder.

## 42. Android signs in to Google with the desktop client

The browser returns to a port of the device, as on a computer, and the app answers while it is in the background.
So one client file serves all devices, and a sign-in moves between them with the settings. The specification planned
a client of the type Android, for which Google allows no such return. *Not tested with the real Google.*

While the browser is on the screen, newer Android versions keep the app away from the network, so it cannot exchange
the code of the sign-in at once. It tries again for five minutes, and the last page leads back to the app with
`almanacc://signed-in`. Any web page can open this address, so it only shows the app.

## 43. Only one hub works at a time on Android

The background check runs in the process of the window. If the window has started its accounts, the check only wakes
them up. If the check came first, the window waits for it. Two at a time could send a message twice.

## 44. The app asks for the local network only when a server is there

Android 17 blocks connections to private addresses for apps that target it, and they only time out. The app looks up
the servers of an account and asks for `ACCESS_LOCAL_NETWORK` when one has a private address: before it saves an
account, after an import, and at the start. *Rejected:* asking everybody, and an older target version, which only
delays the question. Tested on Android 16 with `RESTRICT_LOCAL_NETWORK` and its older permission, not on Android 17.

## 45. An open foldable phone has a layout of its own

The Galaxy Z Fold 8 has about 520 × 820 CSS pixels closed and 1020 × 770 open. Closed it gets the phone layout. With
a touch screen wider than 600 pixels the rail stays, the side panel is a drawer, and from 840 pixels on the list and
the message are side by side. Upright, the tasks have a screen of their own. Opening the phone changes the density
too, so `MainActivity` handles that itself. Otherwise Android would start the window again and lose a draft.

## 46. Exports ask where to save

Every export opens the save dialog of the system: `tauri-plugin-dialog` on computers, `ACTION_CREATE_DOCUMENT` on
Android. Attachments still go to the downloads with one click.

## 47. Collections are managed in the account

Calendars, task lists and contact lists are created, changed, exported, imported and deleted in the settings of their
account, under the switch of the service. The side panels only show, hide or filter. Before, the same menus were
spread over three panels, and a phone reached them only by a long press.

## 48. Tasks have a section, and look different from events

Each list is a card of its own. In the calendar a task is an outlined chip with a round box, an event is a filled one.
A click on a task opens a card with the box, the date, the list and the notes, not the form. The colors, the header
and the grid of the calendar follow Google Calendar on the web.

## 49. A message can take the whole window

On an open foldable phone the search field stands only above the list, and the buttons for replies are in the toolbar,
so the message has the full height. A button hides everything else, and Back brings it back.

## 50. A lost connection is repeated before it is shown

One lost request to Google used to say "No connection" until the next sync, up to five minutes later. Now a request
whose connection broke is sent again up to three times within a few seconds, unless a repetition could do something
twice. Connections are not kept from one sync to the next, because after a sleep or in another network they are dead
without notice. The account is shown as offline only when a second sync fails too, with the server and the reason,
and the pause between attempts grows to one minute at most.

## 51. Widgets are drawn in Kotlin from data of the Rust core

`RemoteViews` cannot show a WebView. Kotlin asks the core for calendars, lists, events and tasks as JSON through JNI,
in the process of the window or without one. *Rejected:* reading the database from Kotlin. Android has an SQLite of
its own, older ones do not know `STRICT` tables, and two copies of SQLite in one process break each other's locks.

Each widget keeps its choice of calendars and lists in the preferences of the app. Without a choice it shows what the
app shows. Its scale, from 80 to 180 %, changes the sizes of the layouts one by one, because `RemoteViews`
cannot zoom. The title grows half as much, and a grid without room for the chosen scale takes the largest that fits. A completed task goes the same way as one from the app, and a one-time sync sends it after five seconds.

## 52. Menus instead of "Reload"

Events, tasks, contacts and empty places of the calendar have a context menu. Elsewhere the menu of the WebView is off,
because it had only "Reload", except in text fields, on selected text and in messages. Menus are popovers in the top
layer: inside a dialog they were cut off at its edge. One refresh button at the top right syncs all accounts.

## 53. A task list can have a color of its own

It stays on this device, like the color of a calendar. No server keeps one for task lists in general. Without a
choice the list follows its account.

## 54. A sideways finger moves only its message

The browser scrolls the message list only up and down. The first 6 px decide the direction. From then on the message
keeps the finger: no scrolling, no pulling to refresh, no stretching of the page. A swipe acts after 90 px or a quarter
of the list, or earlier when it is quick. A second finger, a cancelled touch or a quick way back does nothing.

## 55. The time of a Google task is a line in its notes

CalDAV gets the time with the date in `DUE`. The Google Tasks API drops it. At first the time stayed on the device where
it was set, so the owner's computer and phone showed and rang at different times. Now the last line of the notes is
`⏰ 18:30`, always with 24 hours. The app takes it out when it reads a task. The notes and the time are compared apart, so
changes of both on two devices go together. Migration 13 sends the times that only one device knew. If two devices had
different ones, the first to update wins and the other shows a notice. *Rejected:* hiding the time for Google, as the
specification says, because the owner asked for it.

## 56. Dates are YYYY-MM-DD everywhere

In lists, forms, widgets and messages, whatever the language of the system. Native date fields always use the format of the
system, so dates and times have pickers of their own. Times and the names of days and months still follow the system.

## 57. Android tells about new mail after its own checks

`WorkManager` starts a check about every 15 minutes, and what it finds becomes a notification. If the app is still in memory,
its running sync does the same. `news.rs` decides for all systems what is worth telling. The app asks for the permission once,
when there is an account with mail; later only the settings ask. *Rejected:* a service that always keeps a connection open,
because it needs a permanent notification and more battery, and push, because it needs a server.

The buttons of a notification change only the message it is about, not its thread as in the list: nobody sees there what else
would go. A locked phone asks for the owner before **Delete**.

## 58. Emptying the trash deletes at once

It asks before, needs a connection and does not wait in the outbox: a deletion that cannot be undone should not happen
hours later. Messages with a waiting move out of the trash stay.

## 59. The pages of the calendar lie side by side

The previous and the next page are really there, so they follow the finger, and arrows and keys use the same movement.
Moves change only `transform`, not the state of Svelte, and a released page keeps the speed of the finger.

Two fingers apart or together, up and down, change the height of the hours, and the time between them stays in place.
Sideways, and in the month view, they step through month, week, three days and day. On Android the activity takes two
fingers for itself only while a message is open, because its frame has no scripts.

## 60. The first number is the main one

The list shows it, and its order can be changed by dragging in the editor, so that nothing moves by accident while
looking. Google does not promise to keep an order, but it keeps a
primary number and a primary address. The app writes the first one there and reads it back as the first. The order of the
others is sent too, but Google may change it. In a vCard the `PREF` mark moves with the first one.

## 61. Addresses in events are links

The place, the description and the title of an event, and the notes of a task in the calendar, show addresses as links.
The system opens them in the app that it has for them, or in the browser. An invitation can come from anybody, so only
web, mail and phone addresses and a few meeting apps work; the list is in `links.ts` and `app.rs`. Google's descriptions
are HTML: the app writes the address of a link after its words, because it shows them as plain text. The script of the
opener plugin is off, because it stopped every click on a link in the window. macOS and Android ask about a clicked link
as a navigation, and Windows as a new window, so both places open links.

## 62. Reminders ring on Android

`reminders.rs` decides what is due and when the next one comes; `Reminders.kt` shows it and sets one exact alarm for the
next. It looks again after each change, sync, restart, app update and clock change. What was shown is remembered by its
key until it is over, so nothing rings twice, and a phone that was off catches up. Several reminders of one event share
a notification: the later one takes the place of the earlier one and rings again. `USE_EXACT_ALARM` is meant for
calendars and needs no question. Computers do not ring yet.

An event has a list of reminders in minutes before the start, at most five because of Google. For whole days they count
from midnight. 0 means the morning of the day, at the time in the settings. CalDAV gets `PT9H` for it, as phones write
it. Google's API knows no time after midnight, so its own apps ring at midnight. Google does not tell either what whole
days ring with when they use the default of the calendar; the app rings in the morning if the calendar reminds at all.
Reminders by mail stay as they are on the server.

The reminders for new events are a setting of the app, not of the calendar on the server. Events from elsewhere without
reminders stay silent.

## 63. A series changes on the server, and the app reads it again

Every date stays a row of its own in `events`. A change of all dates, or of one and the following, goes into the queue
`series_changes`. Until the server has it, the app shows rows of its own (`made_by`) and hides the old ones
(`hidden_by`). A refusal or "Undo" brings those back. After success the calendar is read completely, and the server's
dates take the place of the app's. *Rejected:* working out every row on the device, because the server decides about
exceptions.

"This and following" ends the old series before that date and begins a new one, as Google does. A mark in the new
one (`X-ALMANACC-CHANGE`, or a private property at Google) keeps a repeated attempt from making it twice. When a
Google series is cut, later dates that had been changed on their own lose those changes; deleted ones stay deleted.
With CalDAV both are kept.

A date cannot be edited while its series is on the way. A series moves only within its account. Rules that the form
does not know are shown as "own rule" and stay as they are. If the event moves to another day, a rule that names the day
moves with it.

## 64. No checks on the git server

The owner had the Forgejo workflow removed. Every one of its runs had failed, and each built everything from nothing.
The same checks run on the Mac before a release. This departs from `SPEC.md`, which asks for CI.

## 65. A week begins with Monday

In the calendar, in the choice of a date, in the rules of repeating events and in the widgets, whatever the language of
the system. The owner asked for it, and it departs from `SPEC.md`. Rules in iCalendar count weeks from Monday too.
