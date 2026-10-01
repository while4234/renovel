# PR-21 · Android 适配与原生桥接

Status: **completed locally; Android platform verification blocked**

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

## BLOCKED_PLATFORM evidence

The Android SDK directory is present but empty of required tools. `adb`, `emulator`, and `sdkmanager` are not on `PATH`; `C:\Users\RondleLiu\AppData\Local\Android\Sdk\platform-tools\adb.exe`, `emulator\emulator.exe`, and `cmdline-tools\latest\bin\sdkmanager.bat` do not exist.

| Android check | Result |
| --- | --- |
| `npx.cmd tauri android init` | BLOCKED_PLATFORM: Tauri found `C:\Users\RondleLiu\AppData\Local\Android/Sdk` but failed to ensure the Android environment and directed manual command-line-tools setup; `gen/android` was not created |
| `npx.cmd tauri android build` | BLOCKED_PLATFORM: `gen/android` does not exist because Android init could not complete |
| `cargo check -p renovel-native --target aarch64-linux-android` | BLOCKED_PLATFORM: `libsqlite3-sys` cannot find `aarch64-linux-android-clang`/`clang.exe`; Android NDK toolchain is unavailable |
| Android Gradle/Kotlin compile, emulator launch, device launch, SAF picker, Keystore round-trip, lifecycle/background/low-memory smoke | NOT RUN; blocked by missing SDK/NDK/emulator/device |

The bridge-only Rust Android target check does not validate Kotlin compilation, Android packaging, SAF provider behavior, Keystore hardware/software backing, or lifecycle callbacks on a device. Those remain explicit platform checks for a runner with SDK command-line tools, NDK, and an emulator or attached device.

## Rollback and remaining limits

The change is additive and keeps existing SQLite/blob data paths. To roll back, stop new Android tasks, preserve the app-data directory, restore the previous native binary, and reopen against the retained database/blob set. SAF grants are provider-owned and can be revoked by the user; a later import/export asks again for a document URI.

No real novel, provider secret, token, or external account was used during validation. No push, merge, deployment, or history rewrite was performed.
