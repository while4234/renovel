# PR-21 · Android 适配与原生桥接

Status: **completed locally; direct Android APK/device checks pass, with the Tauri wrapper symlink step blocked by Windows privileges**

Commit: see `git rev-parse HEAD` (the final hash is reported to the parent pipeline)

## Scope delivered

- Tauri native startup is split into a shared command entry and platform hosts. Android uses app-private SQLite/blob storage, the same durable runtime service, a session marker, and restart recovery; desktop keeps its existing directory/keyring implementation.
- The Android bridge is a tracked Tauri plugin. `ACTION_OPEN_DOCUMENT` imports TXT through persisted read grants, `ACTION_CREATE_DOCUMENT` saves each export artifact, and the bridge accepts only `content://` URIs. Provider streams are bounded at 50 MiB and never become `std::fs` paths.
- Provider secrets use an AES-GCM key held by Android Keystore and encrypted private preferences. Credential values are not logged or exposed in runtime status. The bridge has no broad storage permission.
- Android pause/resume/stop and memory callbacks emit lifecycle events. The native host records background/low-memory state, the UI shows a recovery notice, and durable snapshots remain the restart boundary. Remote mode explicitly tells users that server-side work continues when the client exits.
- Shared UI adds Android document import/export actions, content-URI byte transfer, safe-area and keyboard viewport handling, 44px touch targets, and mobile input sizing. Desktop directory export and browser export remain separate paths.
- `apps/native/src-tauri/capabilities/mobile.json` grants only core event/window and the bridge's generated command permissions. Android setup and recovery behavior are documented in `docs/platform/android.md`.

## Validation

All local commands ran in the Windows checkout. Rust commands used `C:\Users\RondleLiu\.cargo\bin\cargo.exe` with `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc`; the Android Rust standard target was installed for the bridge-only compile.

| Command/check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| `cargo test --workspace --no-fail-fast` | PASS, all workspace tests and doc tests |
| `cargo check -p renovel-native --all-targets` | PASS |
| `cargo check -p renovel-mobile-bridge` | PASS |
| `cargo check -p renovel-mobile-bridge --target aarch64-linux-android` | PASS (Rust bridge crate; no Android linker required) |
| `npm.cmd run lint` | PASS |
| `npm.cmd run typecheck` | PASS |
| `npm.cmd run test:contracts` | PASS (included by `npm.cmd run lint`) |
| `npm.cmd run build` | PASS, server build and Vite production bundle |
| `npm.cmd run test:unit` | PASS, workspace Rust tests and 7 UI tests |
| `CARGO=C:\Users\RondleLiu\.cargo\bin\cargo.exe npm.cmd run test:e2e` | PASS, configured loopback smoke |
| `git diff --check` | PASS |

The following checks used the project-local environment from `D:\workspace\reNovel\.codex\toolchains\env.ps1` (Rust 1.98.1, Android SDK API 37, NDK 29, Gradle cache, and the `renovel-api37` AVD):

| Android check | Result |
| --- | --- |
| `npx.cmd tauri android init` | PASS; generated `apps/native/src-tauri/gen/android` |
| `cargo check -p renovel-native --target aarch64-linux-android` with NDK clang/linker overrides | PASS; full native crate and mobile bridge checked for `aarch64-linux-android` |
| `npx.cmd tauri android build --debug --target aarch64` | **BLOCKED_PLATFORM** after Rust compilation: Windows denied creation of the CLI's `jniLibs` symlink (`Creation symbolic link is not allowed for this system`; Developer Mode/`SeCreateSymbolicLinkPrivilege` is disabled) |
| `gradlew.bat :app:assembleArm64Debug -x :app:rustBuildArm64Debug --stacktrace` after copying the verified `.so` into `jniLibs/arm64-v8a` | PASS; Kotlin bridge, Tauri Android libraries, resources, signing, and arm64 debug APK packaged successfully |
| `adb devices` | PASS; `emulator-5554` reported `device` for AVD `renovel-api37` |
| `adb install -r .../app-arm64-debug.apk` | PASS; APK installed successfully (213,654,799 bytes) |
| `adb shell monkey -p com.while4234.renovel 1` + resumed-activity/pid/logcat check | PASS; `MainActivity` resumed with a live process and no `FATAL EXCEPTION`/`AndroidRuntime` crash |
| force-stop/relaunch and `adb shell am send-trim-memory com.while4234.renovel RUNNING_LOW` | PASS command/device smoke; process relaunched and remained resumable |
| SAF picker import/export, neutral novel import/process/save, Keystore credential round-trip, and UI lifecycle/recovery notices | NOT RUN through UI automation in this headless acceptance pass; bridge code is compiled and APK launch is verified |

The wrapper symlink failure is a Windows host privilege limitation, not a Rust, Kotlin, or Android SDK compile failure. The direct Gradle path used the same generated project, compiled bridge sources, and a native `.so` produced by the same `aarch64-linux-android` build, so it verifies packaging independently while preserving the exact blocker for a standard CLI run. No real novel, provider secret, token, or external account was used.

## Rollback and remaining limits

The change is additive and keeps existing SQLite/blob data paths. To roll back, stop new Android tasks, preserve the app-data directory, restore the previous native binary, and reopen against the retained database/blob set. SAF grants are provider-owned and can be revoked by the user; a later import/export asks again for a document URI.

No real novel, provider secret, token, or external account was used during validation. No push, merge, deployment, or history rewrite was performed.
