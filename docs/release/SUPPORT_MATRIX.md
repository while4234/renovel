# Platform support matrix

## Current Web parity audit (2026-10-30)

See [the three-platform feature comparison](web-parity-2026-10-30.md) for current
Web fixes, actual HTTPS/browser evidence and native-only exceptions. Windows and
Android 1.0.4 remain delivered; this Web-only change does not replace their
packages. Web configuration import/export and durable credentials now have
equivalent implementations; Web settings use server-managed updates. The table
below is historical first-release evidence, not the current native release status.

## Historical first-release baseline

The 2026-10-01 scope decision makes Windows Web, Windows desktop, and Android
the only first-release gates. Evidence is recorded per platform; one platform's
result never substitutes for another's.

| Platform | Gate status | Verified in this checkout | Not run / residual limit |
| --- | --- | --- | --- |
| Windows Web (browser) | **local evidence pass** | `npm.cmd run test:e2e`; secure-router authentication/CSRF/SSRF tests; `npm.cmd run test:pr24-flow`; Web server/UI artifact and checksums | Public HTTPS reverse-proxy deployment, external DNS, and live-provider request require an authorized environment and were not run. |
| Windows desktop | **local evidence pass** | `npm.cmd run build:desktop`; PR-20 launch, close/reopen, single-instance, directory safety, and Windows credential-store evidence; checksum for `renovel-native.exe` | Portable EXE is available; Tauri installer packaging and code signing remain optional and are not claimed here. |
| Android | **direct artifact evidence; wrapper blocked** | PR-21 direct Gradle arm64 debug APK, emulator install/launch/force-stop/relaunch/trim smoke; checksum when artifact is present | `npx.cmd tauri android build` remains `BLOCKED_PLATFORM` at Windows `jniLibs` symlink creation. SAF picker, Keystore round-trip UI, neutral UI flow, and real hardware were not run. |
| macOS | **deferred** | None | No macOS runner, signing, or device acceptance. |
| Linux | **deferred** | None | No Linux runner, desktop session, or package acceptance. |
| iOS | **deferred** | None | No iOS implementation, signing, simulator, or device acceptance. |

“Local evidence pass” means the available Windows build and provider-free
runtime gates passed. It does not authorize public deployment, purchase,
signing, or a claim that an unavailable platform was tested. The release is
not published by this repository task.
