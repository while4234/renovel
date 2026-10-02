# Project Handoff

Last updated: 2026-10-03 01:40 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: source fixes validated; latest Windows build running; Android arm64 APK rebuilt and smoke-tested; committed locally as d13bce2; no push.

## Current goal

Resolve the rewrite failure classification, keep same-TXT projects independent, make the default rewrite target 1,000 characters, and finish the requested Windows and Android acceptance evidence.

## Root cause and fixes

- The observed failure was not a model refusal. Sanitized AI2API logs show HTTP 200 followed by stream has been aborted; the gateway recorded POST /v1/responses 499 with an empty body. The UI then reported an invalid JSON response because it tried to parse that empty/incomplete completion as rewrite JSON.
- crates/providers/src/lib.rs now distinguishes empty, incomplete, refused, and decode failures; retries transient empty/incomplete/decode responses twice with cancellation support; and reads Responses API output_text plus refusal/incomplete fields.
- apps/server/src/lib.rs maps those provider outcomes to explicit API kinds and retries one malformed rewrite JSON response before surfacing a format error.
- apps/ui/src/fleshout-bridge.ts keeps a recovered model protocol when the old page omits it, scopes completed wizard drafts so the same TXT under a new name gets a new source/project, rejects unresolved scene candidates instead of silently creating zero rewrite jobs, and uses 1000 as the default target everywhere.
- crates/application/src/summary.rs sends stable [pN] paragraph labels to identification prompts so scene locations remain source-bound.
- apps/native/src-tauri/src/lib.rs gates desktop-only window commands for Android and returns explicit mobile-safe results.

## Latest Windows build

- EXE: D:\workspace\reNovel\target\release\renovel-native.exe
- Built: 2026-10-03 01:33:11 +08:00; size 20,987,904 bytes.
- SHA-256: F20F47C819857ED5DAB109875A38F43E9661EBE7B7B05803C133E1571016E4B8.
- Running process was verified at the same full path (PID 5680).

## Computer Use evidence

- Native @oai/sky was used for the real Windows file picker, wizard, deletion, restart, and process/window checks. The latest rebuild selected acceptance-safe-unique-10chapters.txt, previewed 10 ordered chapters, and showed 加料字数 1000 in the model page.
- Evidence: artifacts/private/ui-evidence-20261002/final-rebuild-split-10.png, final-rebuild-default-1000.png, unique-fix-deleted-immediate.png, unique-fix-deleted-restart.png.
- Existing A/B evidence remains valid for the original D:\ainovel\novel\test.txt: both projects had independent identifiers, 10 chapters, and 0/10 summaries at creation. Files: final-testtxt-A-split-10.jpg, final-testtxt-A-created-10ch-0of10.jpg, final-testtxt-B-split-10.jpg, final-testtxt-B-created-10ch-0of10.jpg.
- Existing full-flow evidence includes summary completion, scene recognition, rewrite progress, native Save dialog, and exported rewritten TXT artifacts/private/final-ui-unique-fix-20261003.txt (87,681 bytes; SHA-256 71E1628288FE19E550292ED0B236DF4D3DC23A5AB676F38B4493AB1F8C0472E1). The user also confirmed a successful end-to-end export.
- Model connection success was observed at 16,587 ms in model-test-success-final-build.png. No Anthropic call was made.
- The temporary acceptance project ui-final-safe-unique-fix-20261002-2345 was deleted through the UI (9 to 8 projects) and remained absent after restart; existing user projects were preserved.

## Android package

- Rust check passed with the project NDK overrides: cargo check -p renovel-native --target aarch64-linux-android.
- Direct generated-project Gradle package (the standard Tauri Windows symlink step remains privilege-limited): D:\workspace\reNovel\apps\native\src-tauri\gen\android\app\build\outputs\apk\arm64\debug\app-arm64-debug.apk.
- Built: 2026-10-03 01:29:16 +08:00; size 254,826,607 bytes; SHA-256 CBF7D94D5B25C87B8B14B4309AEB22023F24CECBE2B1B78B3C0C3DB750739D3D.
- Installed on emulator-5554, launched, force-stopped/relaunched, sent RUNNING_LOW, and retained a live com.while4234.renovel/.MainActivity with no FATAL EXCEPTION/AndroidRuntime lines. Evidence: artifacts/private/android-arm64-smoke-20261003.json.

## Validation

- Passed: cargo fmt --all -- --check; provider tests 7/7; summary tests 12/12; runtime/server check; UI production build; desktop Tauri release build; git diff --check; Android cross-target check; Gradle APK; emulator install/launch/trim smoke.
- Original D:\ainovel\novel\test.txt was never modified. Private evidence remains ignored. No credentials, cookies, full prompts, or novel text were written here.
- Commit d13bce295df64e03eb4f50dd75915d857ba1ebaf contains the intentional source/docs changes. Leave the latest build running; do not push.
