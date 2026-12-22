# Background sync on Android

Milestone 0 had to prove that Android can run the Rust sync while the UI is closed, without starting the
WebView.

## How it works

1. When the app starts, `BackgroundPlugin.kt` registers periodic work with WorkManager: every 15 minutes,
   only with a network. The work survives closing the app and restarting the phone.
2. Android starts the process and calls `SyncWorker`. There is no Activity.
3. `NativeSync.kt` loads the same Rust library as the app and calls one function through JNI.
4. `src-tauri/src/android.rs` opens the database and calls `Profile::sync`, the same function the app uses.
   Tauri itself is not started.

Errors become a Java exception, and WorkManager then retries with increasing delays. A Rust panic also
becomes an exception instead of a crash.

## The proof

22 December 2026, Android 16 emulator (arm64), debug build:

1. The app was opened, demo mode turned on, and the app left with the Home button.
2. Its process was killed with `kill -9`, as happens when memory runs out. No process remained.
3. Nothing was touched for 12 minutes. The run was **not** forced.

```text
16:23:50.818 ActivityManager: Start proc 6660:io.github.deloss_s.almanacc/u0a214 for service {…SystemJobService}
16:23:51.123 AlmanaccSync: Background sync finished, new messages: 2
```

The database afterwards:

| Trigger | UI started in this process | New messages |
|---|---|---|
| app | yes | 242 |
| background | **no** | 2 |

The worker's process logged nothing from the WebView and showed no Activity. The run took 0.3 seconds
from the start of the process.

## Things to know when testing

- `adb shell cmd jobscheduler run -f` does not help: WorkManager refuses to run periodic work before its
  time. Wait for the interval.
- After `adb shell am kill`, Android 16 reports that the user stopped the app. WorkManager then
  reschedules the work and skips one run. Use `kill -9` through `run-as` to imitate low memory.
- After **Force stop** in the settings nothing runs until the app is opened. This is Android's rule.

## Not covered

- A real phone. Manufacturers add their own battery limits. The final check is in milestone 6.
- Network access from the worker. The demo provider makes no requests. TLS with the system's
  certificates needs Android's context on the Rust side, so check it first in milestone 2.
- A release build in this proof. It removes unused code; `consumer-rules.pro` keeps the class that Rust needs, but this
  was not run.
