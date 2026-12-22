# Showing hostile HTML mail

Milestone 0 had to prove that the app can show hostile mail safely. This page describes the protection,
the test and its result.

## Three layers

| Layer | Where | What it does |
|---|---|---|
| Sanitizer | `crates/core/src/sanitize.rs` | Keeps only allowed tags, attributes, link types and CSS. Removes remote images until the user asks for them. |
| Policy | HTTP header of the message document | `default-src 'none'`: no scripts, frames, fonts, media or connections. Images only as `data:`, or also from the web after "Show images". |
| Sandbox | `sandbox` attribute of the frame, repeated in the policy | No scripts, forms or access to the app. A click on a link may leave the frame. |

The window itself refuses to load or open any address outside the app. Links that the user clicks go to
the system browser or mail app, and only if they start with `http:`, `https:` or `mailto:`.

## Why one layer is not enough

- `ammonia`, the sanitizer library, filters CSS property names but not their values. Our own test found
  `width: expression(...)` passing through, so `safe_declarations` checks the values too.
- Tauri treats every custom protocol as part of the app when it decides who may call commands. On Android
  it also adds its scripts to every frame. A script running in the message frame could therefore reach
  the app. The control run below confirms it (`js-tauri-internals`). **The frame must never get
  `allow-scripts`.**

## Phones

Style sheets are removed, and with them the version for phones that many senders include. On a touch screen the
page of the message gets the width of the frame. Below 600 pixels the sanitizer also drops wide fixed columns and
limits spaces (`Layout::Narrow`). The frame cannot tell the app about two fingers, because no scripts run there, so
`MainActivity` watches them and the app zooms the frame.

## Misleading links

If the text of a link shows another domain than its address, the message shows a warning with the
real domain in front of the link.

## The test

`cargo run -p almanacc --features mail-probe` loads hostile documents (`src-tauri/src/probe.html` and two
short ones in `probe.rs`) in the real system WebView. Each run uses different layers. Anything that gets
out reaches a local listener or the window's navigation handlers.

The `control` run has no protection and must get out, otherwise the test would prove nothing.

Results from 22 December 2026, macOS 27.3 (WKWebView) and Android 16 emulator (WebView 133):

| Run | macOS | Android |
|---|---|---|
| All layers | nothing got out | nothing got out |
| All layers, images allowed | only the image | only the image |
| Sanitizer only | nothing got out | nothing got out |
| Policy only | nothing got out | nothing got out |
| Sandbox only | remote content loads, no script runs, no navigation | the same |
| Control | scripts, trackers, popups and navigation all work | the same, plus access to Tauri's internals |

On Android, `sandbox only` also downloads the script file but does not run it.

Unit tests in `crates/core/tests/sanitize.rs` cover 35 known attacks.

To run the test on Android, build with the same feature, install the APK, start the app and read the log:

```bash
npm run tauri android build -- --debug --apk --target aarch64 --features mail-probe
```

```bash
adb logcat -s RustStdoutStderr | grep PROBE
```

## Not covered

- Windows (WebView2) was not tested.
- Old Android WebViews without `DOCUMENT_START_SCRIPT` were not tested. There, Tauri rewrites HTML pages
  and changes their policy so that its own scripts are allowed. The sandbox should still stop them.
  Check this in milestone 6, or require a newer WebView.
- Messages are always shown on white, so that dark mode cannot make them unreadable.
