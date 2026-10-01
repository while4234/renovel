# First-release support matrix

The 2026-10-01 scope decision makes Windows Web, Windows desktop, and Android
the only first-release gates. Evidence is recorded per platform; one platform's
result never substitutes for another's.

| Platform | Gate status | Verified in this checkout | Not run / residual limit |
| --- | --- | --- | --- |
| Windows Web (browser) | **local evidence pass** | `npm.cmd run test:e2e`; secure-router authentication/CSRF/SSRF tests; `npm.cmd run test:pr24-flow`; Web server/UI artifact and checksums | Public HTTPS reverse-proxy deployment, external DNS, and live-provider request require an authorized environment and were not run. |
| Windows desktop | **local evidence pass** | `cargo build --release -p renovel-native`; PR-20 launch, close/reopen, single-instance, directory safety, and Windows credential-store evidence; checksum for `renovel-native.exe` | Tauri installer packaging and code signing were not available on this runner; no signed installer claim is made. |
| Android | **direct artifact evidence; wrapper blocked** | PR-21 direct Gradle arm64 debug APK, emulator install/launch/force-stop/relaunch/trim smoke; checksum when artifact is present | `npx.cmd tauri android build` remains `BLOCKED_PLATFORM` at Windows `jniLibs` symlink creation. SAF picker, Keystore round-trip UI, neutral UI flow, and real hardware were not run. |
| macOS | **deferred** | None | No macOS runner, signing, or device acceptance. |
| Linux | **deferred** | None | No Linux runner, desktop session, or package acceptance. |
| iOS | **deferred** | None | No iOS implementation, signing, simulator, or device acceptance. |

“Local evidence pass” means the available Windows build and provider-free
runtime gates passed. It does not authorize public deployment, purchase,
signing, or a claim that an unavailable platform was tested. The release is
not published by this repository task.
