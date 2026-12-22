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

## Open: app icon

Three variants and a one-colour version are in `src-tauri/icons/variants`. The interface uses variant 1
for now, and the installed app keeps a placeholder until the owner chooses.
