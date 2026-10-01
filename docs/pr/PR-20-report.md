# PR-20 · 桌面原生打磨与权限验证

Status: **completed locally; ready for parent mechanical verification**

Commit: see `git rev-parse HEAD` (the final hash is reported to the parent pipeline)

## Scope delivered

- The Tauri host now owns a persistent app-data directory with SQLite/blob storage, a process and OS file lock for single-instance startup, an atomic session marker, and restart recovery through the existing durable runtime service.
- Native directory selection returns a validated existing writable directory. Native export writes only through the existing safe destination implementation, reports cancellation, rejects files and unwritable paths, preserves collision policy, and exposes an explicit “打开目录” action. The WebView talks to an ephemeral loopback Axum API; CORS is limited to the supported Tauri origins.
- Close requests with active UI work are intercepted and surfaced as a confirmation event. Confirming closes through the normal Tauri lifecycle after durable state is retained; cancelling leaves the task active. Unclean session markers are reported on the next launch.
- Provider secret references have native OS keyring commands. The secret value is zeroized after writing and is never included in runtime/status responses or logs. The Windows round-trip test writes, reads, deletes, and verifies absence using a process-scoped neutral reference.
- Capabilities are limited to event/window defaults. No Tauri filesystem or shell permission is granted; directory validation, opening, and credential access stay behind explicit Rust commands. Release metadata and a bundle icon are present in `tauri.conf.json`.

## Platform and smoke evidence

| Platform | Build | Launch/reopen | Real UI/file-picker | Credential store | Status |
| --- | --- | --- | --- | --- | --- |
| Windows (current runner) | `cargo build -p renovel-native --release` PASS | Release executable opened a window, closed with exit 0, and reopened with exit 0; a second concurrent launch exited 0 while the first instance remained open | Directory validation, cancellation semantics, collision and permission paths are covered by Rust tests; this session has no native-app accessibility surface for clicking the OS picker itself | Windows Credential Manager round-trip test PASS | **verified to available depth** |
| macOS | No macOS runner/toolchain available | Not run | Not run | Apple Keychain path is compiled through the keyring feature but not live-tested | **blocked by unavailable platform** |
| Linux | No Linux runner/toolchain/desktop session available | Not run | Not run | Secret Service path is compiled through the keyring feature but not live-tested | **blocked by unavailable platform** |

The Windows smoke scripts used isolated temporary `APPDATA`/`LOCALAPPDATA` roots and did not use user project data. The temporary roots contain no credentials or novel content.

Installer packaging was not claimed: `cargo tauri --version` exits 1 because the Tauri CLI is not installed on this runner. The native release binary build is the available Windows packaging prerequisite; no unsigned installer or fake signature evidence is reported.

## Validation

All commands below were run on the Windows checkout with the installed toolchain (`C:\\Users\\RondleLiu\\.cargo\\bin\\cargo.exe`, `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc`) where noted.

| Command/check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS, exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS, exit 0 |
| `cargo test --workspace --no-fail-fast` | PASS, all workspace tests and doc tests |
| `cargo test -p renovel-native --no-fail-fast` | PASS, 7 native host tests |
| `cargo test -p runtime-core export::tests --no-fail-fast` | PASS, 7 export tests (cancel, collision, traversal, permission-safe writes) |
| `npm.cmd run lint` | PASS |
| `npm.cmd run typecheck` | PASS |
| `npm.cmd run test:contracts` | PASS |
| `npm.cmd run build` | PASS, server build and Vite production bundle |
| `npm.cmd run test:unit` | PASS, workspace Rust tests and 7 UI tests |
| `npm.cmd run test:e2e` | PASS, loopback health smoke |
| `cargo build -p renovel-native --release` | PASS, Windows release native executable |
| Windows release launch/close smoke | PASS, window observed and graceful exit 0 |
| Windows release reopen smoke | PASS, two sequential launches each opened and exited 0 |
| Windows release single-instance smoke | PASS, second process exited 0 while first held the lock |
| `cargo tauri --version` | NOT AVAILABLE, no `cargo-tauri` subcommand installed |
| `git diff --check` | PASS |

## Rollback and remaining limits

Before distributing a release, retain the previous installer together with a backup of the app-data directory (`renovel.db`, `blobs`, and the session/lock files). To roll back behavior, stop new tasks, keep the data directory intact, restore the previous binary, and reopen against the retained database/blob set. The migration and export data remain append-only and can be re-rendered from retained snapshots.

The current evidence covers the Windows runner and the platform-independent safety paths. macOS/Linux GUI, keychain, and installer signing remain explicit release blockers until those runners and their native toolchains are available.
