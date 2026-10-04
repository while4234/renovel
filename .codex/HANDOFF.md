# Project Handoff

Last updated: 2026-10-04 09:45 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: persistence and quality-gate fixes implemented; exact release-EXE Computer Use acceptance passed

## Current goal

Keep imported templates and rewrite results across packaged desktop/server restarts, and make the quality queue flag only candidates that miss at least 10% of the requested net growth.

## Current position

- The packaged Tauri desktop host already uses `%APPDATA%\\com.while4234.renovel`; a direct release-EXE smoke queried 4 active templates, stopped the process, relaunched it, and queried the same 4 templates.
- The standalone server previously defaulted to `%TEMP%\\renovel-web`. Live machine evidence had an empty template table there, while `%APPDATA%\\com.while4234.renovel\\renovel.db` contained the durable catalog. `apps/server/src/main.rs` now defaults to the same persistent app-data directory, resolves configured paths absolutely, and copies legacy temp data once only when the target has no database; legacy files are never deleted or overwritten.
- The legacy workbench bridge now keeps `too_short` candidates in the rewrite queue, so the existing “重试字数不达标章节” action is visible and targets those chapters. Over-generated candidates are usable and are not placed in the quality retry lane.
- Rust quality evaluation now uses a 90% lower bound (rounded up) and does not emit new `too_long` failures. A target of 1,500 therefore accepts a 2,000-character net increase; old `too_long` rows remain exportable for compatibility.
- Android host storage already uses Tauri app-private `app_data_dir()` with stable package identifier `com.while4234.renovel`; normal APK updates retain the database. Uninstall/clear-data remains platform-defined data removal.
- Exact packaged UI reproduction: closed the existing `renovel-native.exe`, then launched `D:\workspace\reNovel\target\release\renovel-native.exe` through native Computer Use with no command-line arguments or environment overrides. After clicking the prompt-management sidebar icon and waiting for the iframe to finish loading, the screen showed `提示词管理` and `共 4 个模板`; the four active entries were visible. A blank first frame was only the transient iframe load state.

## Relevant files

- `apps/server/src/main.rs`
- `apps/native/src-tauri/src/host.rs`
- `apps/native/src-tauri/src/host_android.rs`
- `apps/ui/src/workbench-bridge.ts`
- `apps/ui/test/workbench.test.mjs`
- `crates/application/src/rewrite_quality.rs`
- `crates/application/src/export.rs`
- `crates/contracts/src/lib.rs`
- `docs/release/README.md`
- `docs/platform/android.md`

## Validation

- `npm.cmd run test:unit` passed: full Rust workspace, including storage/templates/native/server, plus 27 UI tests.
- `npm.cmd run test:contracts` passed.
- `cargo fmt --all -- --check` and `git diff --check` passed.
- `npm.cmd run build:desktop` passed and rebuilt `target/release/renovel-native.exe` from current source; only the existing Cargo PDB filename-collision warning appeared.
- Release desktop EXE launch/query/close/relaunch/query passed; both queries returned 4 active templates.
- Native Computer Use acceptance from the exact release path passed: close, no-argument relaunch, open `提示词管理`, and screenshot confirmed the four-template list.
- `cargo build -p renovel-server --release` passed.
- `cargo check -p renovel-native --target aarch64-linux-android` was not runnable in this shell because the Android NDK compiler `aarch64-linux-android-clang`/`clang.exe` is unavailable. The previously recorded Windows Gradle symlink/JVM-loopback packaging blockers remain; no current-source APK is claimed.

## Risks and next steps

- The old temporary server database is empty on this machine; if a user's only data was created in a different deleted temp directory, automatic recovery cannot infer that path. The new default prevents future writes to cleanup-managed temp storage and preserves the known legacy directory for one-time migration.
- Do not stage the pre-existing unrelated `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`.
- Before final response, run self-evolution `dev-finish`, stage only intentional source/tests/docs/handoff changes, and commit.
