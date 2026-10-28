# Android host

Mobile UI changes follow the project-wide [mobile adaptation contract](./mobile-adaptation.md): validate vivo X90 Pro, iPhone 18 Pro, and iPhone 18 Pro Max reference widths together before treating a mobile change as complete.

The Android build uses the same Rust runtime and storage service as the desktop host. App data stays under the Tauri app-data directory (`renovel.db` and `blobs`), keyed by the stable package identifier `com.while4234.renovel`; normal APK updates therefore reopen the same catalog. Android uninstall/clear-data still removes app-private data by platform design, so user backups remain necessary before those operations. The Android host does not expose that directory to the user or turn a document-provider URI into a filesystem path.

## Local setup

The repository keeps the Android SDK, NDK, Rustup, Cargo, Gradle and npm caches under `D:\workspace\reNovel\.codex\toolchains`. If a local dependency is missing, install it there; do not redirect the build to a global or `C:` cache. The wrapper also checks that Windows can create symbolic links before invoking the standard Tauri build. Enable Windows Developer Mode (or grant `SeCreateSymbolicLinkPrivilege`) before running it.

From the repository root, build the arm64 Release APK with the standard Tauri pipeline:

```powershell
npm.cmd run build:android:release
```

For a deliberately large, debuggable package use `npm.cmd run build:android:debug`; its Rust `.so` contains debug symbols and can be hundreds of megabytes. Release enables Rust/Android optimization and is the package intended for installation. Both internal variants are signed with the fixed project-local key at `.codex\toolchains\renovel-debug.keystore`, copied once from the existing legacy key at `.codex\toolchains\android-user\debug.keystore`, so an internal Debug → Release update retains the app-private database. A production keystore can be supplied with `RENOVEL_ANDROID_SIGNING_STORE`, `RENOVEL_ANDROID_SIGNING_STORE_PASSWORD`, `RENOVEL_ANDROID_SIGNING_KEY_ALIAS` and `RENOVEL_ANDROID_SIGNING_KEY_PASSWORD`; never commit that key or its credentials.

The build runs `npx tauri android build --apk --split-per-abi --target aarch64 --ci` without skipping the Rust JNI task. It verifies the APK signature, stable application ID `com.while4234.renovel`, and Release manifest after packaging. Android uninstall or clear-data still removes app-private data by platform design, so those operations are not an upgrade path.

Release networking keeps the application-wide cleartext policy disabled and adds a
Release-only Network Security Config exception for `127.0.0.1` and `localhost`.
The Android host exposes its Rust API on an ephemeral loopback port over HTTP; the
exception is therefore required on Android 7–16, while Android 17 and later apply
an implicit localhost exception when no custom policy exists. No LAN or public
HTTP endpoint is enabled by this rule. A normal signed upgrade (`adb install -r`
or the package installer update flow) keeps the database at the stable package
data directory; uninstalling or clearing data removes it by Android design.

The generated `apps/native/src-tauri/gen/` project is build output and is intentionally not committed. The tracked `tauri-plugin-android-bridge` library is copied into that project by its Tauri plugin build script.

## Document and export boundaries

Import uses Android `ACTION_OPEN_DOCUMENT` with a plain-text MIME filter and a persistable read grant. Export uses `ACTION_CREATE_DOCUMENT` for each artifact. The bridge accepts only `content://` URIs, reads and writes through `ContentResolver`, applies a 50 MiB per-document bound, and returns owned bytes or a SHA-256 write result to the Rust/UI boundary. No broad storage permission is requested and no URI is passed to `std::fs`.

## Credentials and lifecycle

Provider secrets are encrypted with an AES-GCM key kept in the Android Keystore. The encrypted values are stored in private app preferences; they are never placed in runtime status or logs. `onPause`/`onStop` and `onResume` emit lifecycle events. Android memory callbacks emit `low_memory`; the Rust lifecycle state records background and low-memory status, while durable pipeline snapshots and restart recovery keep interrupted work resumable.

User-started creation now holds process-owned background-work leases. Android `CreationService` uses the `dataSync` foreground-service type and a partial wake lock; summaries, rewrites, image jobs, image batches and intelligent character merging retain a native worker lease until completion. The workbench also holds a lease across multi-step JavaScript orchestration, and the Android plugin keeps that WebView scheduler resumed while work is active. Completion and cancellation release their own leases without stopping concurrent work or listening. The UI displays lifecycle state and the Settings background-creation card exposes notification and battery-optimization status. Remote mode continues to advertise server-side persistence: closing or backgrounding the Android client does not stop a task that is running on the remote service.


## Screen-off creation limits

The service starts before user-initiated work, never from boot, and uses START_NOT_STICKY. It does not keep the screen on or restart paid requests after process death. Database checkpoints and uncertain image outcomes remain authoritative. The application must remain running; force-stop/reboot/renderer destruction can interrupt the page-owned scheduler, requiring the user to reopen and continue. This is not a headless rewrite scheduler.

For extended screen-off network work, Settings -> 熄屏后台创作 links to Android battery optimization and notification settings. A foreground service alone does not bypass Doze network restrictions. Users should allow unrestricted/background operation on their device. The application does not change those settings automatically. Android 15+ limits dataSync foreground services to six background hours per 24 hours (bringing the app to the foreground resets the timer); onTimeout stops the service promptly and records a visible status message. Existing work is not automatically resubmitted.

References: [Android foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types), [service timeout](https://developer.android.com/develop/background-work/services/fgs/timeout), [Doze and exemptions](https://developer.android.com/training/monitoring-device-state/doze-standby).
