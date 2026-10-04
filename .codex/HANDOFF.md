# Project Handoff

Last updated: 2026-10-04 09:45 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Windows desktop persistence fix implemented, tested, rebuilt, and accepted through Explorer right-click/Open

## Current goal

Keep existing templates and all future imports/edits across packaged desktop
restarts and rebuilds without changing template content. Preserve the earlier
quality-gate behavior that only treats a net increase below 90% of the target
as too short.

## Root cause and fix

- Explorer-launched `renovel-native.exe` inherited a Windows AppData
  virtualization/filesystem view that could not see all blobs referenced by
  `%APPDATA%\\com.while4234.renovel\\renovel.db`; one missing blob made
  `/api/templates` fail and the UI displayed zero templates. This was not a
  command-line argument problem.
- Windows native and standalone hosts now use the stable per-user directory
  `%USERPROFILE%\\.renovel-data`, outside that virtualization boundary.
  `RENOVEL_DATA_DIR` remains an explicit standalone-server override.
- First-run migration copies missing database/WAL/SHM/auth/blob files from the
  former AppData and legacy temporary locations without deleting or
  overwriting either source or existing target files. Later imports and
  revisions write directly to `.renovel-data`; rebuilding the EXE does not
  touch it.
- Android remains on Tauri app-private `app_data_dir()` storage. Normal APK
  updates retain it; uninstall/clear-data remains platform-defined removal.

## Relevant changes

- `apps/native/src-tauri/src/host.rs`: stable Windows data-root selection,
  non-destructive legacy migration, and migration overwrite regression test.
- `apps/server/src/main.rs`: matching Windows default, legacy-directory
  discovery/migration, and AppData-virtualization regression test.
- `crates/storage/src/lib.rs`: neutral create/import + edit + close/reopen
  persistence test that checks both revisions and blobs.
- `docs/operations/migration-backup-recovery.md`: Windows data layout and
  migration/backup guidance.

## Validation

- `npm.cmd run test:unit` passed: full Rust workspace plus 27 UI tests.
- `npm.cmd run test:contracts` passed.
- `cargo fmt --all -- --check` and `git diff --check` passed.
- Targeted native/server/storage persistence tests passed.
- `cargo build -p renovel-server --release` passed.
- `npm.cmd run build:desktop` passed after closing the running EXE; only the
  existing Cargo PDB filename-collision warning appeared.
- Exact release acceptance: the EXE was closed, rebuilt, launched twice via
  Explorer's real right-click → `打开` path with no arguments, and the second
  launch visibly showed `提示词管理` / `共 4 个模板` with all four original
  names. The process parent was `explorer.exe`; its command line had no
  overrides. The active database was
  `C:\Users\RondleLiu\\.renovel-data\\renovel.db` with 163 blobs, instance
  lock, and session marker.
- The independent neutral storage fixture verified a new template, a renamed
  second revision, both revision blobs, and reopening the database.
- Current-source Android APK packaging is not claimed: the shell still lacks
  the Android NDK compiler and the recorded Windows Gradle symlink/JVM-loopback
  blockers remain.

## Risks and next steps

- The old AppData and temporary sources are intentionally preserved. If data
  only existed in a cleanup-deleted temp directory, no migration can infer it.
- Do not stage the pre-existing unrelated
  `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`.
- Before the final response, run self-evolution `dev-finish`, stage only
  intentional changes, and commit.
