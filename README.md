# Almanacc

A personal mail, calendar and tasks app for macOS, Windows and Android. It talks directly to your
mail and calendar providers. There is no server in between, no telemetry and no app account.

**Status: milestone 0 of 7.** The app starts on macOS and Android and shows generated demo mail. It
cannot sign in to real accounts yet.

## 1. Supported accounts

| Account | Mail | Calendar | Tasks | Arrives in |
|---|---|---|---|---|
| iCloud | planned | planned | not offered by Apple | milestones 2 and 3 |
| Self-hosted mail | planned | planned (CalDAV) | planned (CalDAV) | milestones 2 and 3 |
| CalDAV, such as Radicale | none | planned | planned | milestone 3 |
| Google | planned | planned | planned | milestone 4 |
| Outlook | planned | planned | planned | milestone 5 |

Screenshots are added in milestone 1, once the design is approved.

## 2. Install and first launch

There are no ready installers yet. Build the app as described in [Development](#11-development).

1. Open the app.
2. Press **Try the demo**. The app fills with generated mail from two invented accounts.
3. Open **Hostile message (demo)** to see how the app treats dangerous mail.
4. To go back, press **Leave demo** at the bottom.

## 3 to 7. Account setup

The setup guides for Google, Outlook, iCloud, self-hosted mail and CalDAV are written together with
the milestones that add them.

> **Google client file.** If you have already downloaded a `client_secret….json` file, keep it in your
> password manager, not in this folder and not in a chat. The app will ask for it in milestone 4.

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
| `docs` | [architecture](docs/architecture.md), [decisions](docs/decisions.md) and the milestone 0 proofs: [background sync](docs/android-background.md), [hostile mail](docs/html-mail.md) |
