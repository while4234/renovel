# RENovel release evidence

## Current updater release workflow

Version 0.2.0 adds signed Windows NSIS updates and Android system installation
from the public `while4234/renovel-releases` repository. Follow
[the application update guide](../app-updates.md) for the current build,
acceptance, exact-commit CI, packaging and draft-publication gates.
The older first-release evidence below is historical and does not replace those gates.

## Offline listening distribution policy

The first listening release ships a full Windows/Android package with the default AISHELL3 voice model. All subsequent releases default to lightweight packages unless the user explicitly requests a full package. Lightweight packages retain the native speech engine but exclude model weights. Both variants preserve their application identity/signature and installed models in persistent application data across upgrades. Kokoro remains an optional download. Never infer a request for full packages from a missing local model.

Run `npm.cmd run release:check` from a Windows checkout after building the
server, UI, native executable, and the available Android APK. The command
writes an ignored bundle below `artifacts/private/renovel-<version>/` containing:

- `web/renovel-server.exe` and the Vite `web/ui/` static files;
- `windows-desktop/renovel-native.exe`;
- `android/renovel-arm64.apk` when the direct Gradle arm64 artifact exists;
- `manifest.json` and `SHA256SUMS.txt`, generated from the exact bytes in the
  bundle; and
- the safe Web environment and nginx examples used for deployment review.

The script records the source commit and does not publish, upload, sign, or
modify a remote service. It does not include `renovel.db`, `blobs/`,
`web-auth.json`, provider credentials, or novel text. Keep the artifact bundle
and its checksum file together when moving it between review systems.

The standalone `web/renovel-server.exe` defaults to the same persistent
per-user data directory as the desktop host (`%APPDATA%\com.while4234.renovel`
on Windows). It no longer uses `%TEMP%\renovel-web`; an explicit
`RENOVEL_DATA_DIR` still overrides the default and is resolved to an absolute
path. On first startup, a legacy `%TEMP%\renovel-web` database is copied into
the persistent directory only when that directory has no database, and the
legacy files are left intact.

Build the portable Windows executable with the repository's Tauri wrapper:

```powershell
. .\.codex\toolchains\env.ps1
npm.cmd run build:desktop
```

This runs the UI build automatically and writes
`target/release/renovel-native.exe`. Distribution uses
`npm.cmd run build:desktop:installer` to create a per-user NSIS installation and
a version-bound updater signature using the existing private signing key.

The current first-release support decision is evidence-scoped:

| Platform | Release role | Evidence in this checkout | Claim boundary |
| --- | --- | --- | --- |
| Windows Web | gate | secure loopback Web E2E, clean provider-free Rust flow, server/UI bundle | Public DNS/TLS deployment and live provider smoke were not run. |
| Windows desktop | gate | release executable build and launch/reopen/single-instance evidence | Installer packaging and signing were not run; the executable is unsigned evidence. |
| Android | gate | direct Gradle arm64 debug APK, emulator install/launch/relaunch/trim evidence | Standard Tauri CLI packaging is `BLOCKED_PLATFORM` by Windows symlink privileges; SAF/Keystore UI and real hardware were not run. |
| macOS / Linux | deferred | no first-release runner or signing evidence | Deferred; never call supported or passing. |
| iOS | deferred | no implementation/build/device evidence | Deferred; never call supported or passing. |

These boundaries are repeated in
[`SUPPORT_MATRIX.md`](SUPPORT_MATRIX.md) and the final PR report.
