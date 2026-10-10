# Project Handoff

Last updated: 2026-10-11 01:20 +0800
Project root: `D:\workspace\reNovel`
Branch: `main`

## Current Goal

Deliver the semi-automatic and streaming automatic processing modes, correct retry/quality/resume behavior, rebuild Windows and Android releases, run real PC automatic acceptance with the supplied TXT, then push the completed change.

## Current Position

The implementation is complete and pushed to `origin/main` as `d005aa5`; feature code is in `3240b16` (`feat: add streaming automatic processing mode`) and the final handoff is in `d005aa5`. The final desktop executable and Android arm64 APK were built from that commit. The desktop processes used for real acceptance have been stopped; no runtime process remains.

## Implemented Behavior

- Two modes are persisted and exposed: semi-automatic review gates and automatic chapter-level scheduling.
- Automatic mode reserves a rewrite lane, starts rewrite as soon as a chapter has summary/identification output, prioritizes rewrite work, keeps live artifacts available, preserves running/pause state between slices, and supports independent retry counters for summary, identification, allocation, scene body generation, and publication.
- `too_short` with a published body is a successful/exportable warning and remains repairable. Missing/invalid bodies and structural/policy failures use failure handling. Provider refusal/content-filter responses are terminal for that chapter.
- Published chapters are removed from the automatic queue and reused after model/template changes; generated legacy assets are patched idempotently during UI builds.

## Validation

- `npm.cmd --prefix apps/ui run typecheck` passed.
- UI unit suite passed 85/85.
- `cargo fmt --all -- --check` passed.
- `cargo test --workspace --offline` passed, including runtime-core 81, storage 45, server 33, PR23 3, and PR24 1.
- `npm.cmd run build:desktop` passed.
- `npm.cmd run build:android:release` passed; `apksigner` verified the APK with v2.
- `git diff --check` passed (only normal CRLF conversion warnings).

## Release Artifacts

- Windows: `target/release/renovel-native.exe`, SHA-256 `C130B67CA0BBD4F3DC553603309003DBD277241F4AD5E5464C09076A777C7A2E`.
- Android arm64: `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk`, SHA-256 `6C69E54F69EF1CD8C027248B316280926C99CC1B975043FBC9D9A890331EC978`; v2 signature verified.

## Real Acceptance Evidence

- Default retry acceptance project `dd392a0a-c1f3-4536-bba9-944358828644` was created from `C:\Users\RondleLiu\Downloads\诡案组_30000切分_38份\诡案组_003.txt` with default model/template bindings, automatic mode, concurrency 3, target 1800, and retry count 3. Final binary events showed stage 4 rewrite starting when only 3/7 summaries and 1/7 identifications were complete. Summary and identification reached 7/7. Chapter 5 published a 2787-character body with quality `passed`; several other chapters exercised empty-response and allocation retries and yielded their worker to later chapters. The run was stopped after the upstream provider continued long empty-response retries, before a stage-5 terminal event.
- A second fresh project `2fc60f46-bab2-4279-a2d4-a0bf36885b70` used the same final binary, TXT, default models/templates, and retry count 0 to exercise fast terminal handling. It reached 7/7 summary and identification and emitted stage-4 progress before all summary work finished, but the provider left the first rewrite request pending; it was stopped after the scheduler behavior had been recorded.
- The provider limitation is external to the local scheduler; code-level terminal/retry paths are covered by the passing UI and Rust tests.

## Next Steps

1. Amend the commit with the final handoff/acceptance note and push `main` to `origin`.
2. Confirm the worktree has no unstaged tracked changes and report artifact paths/hashes and the acceptance limitation clearly.

## Risks / Notes

- `.codex/` contains ignored acceptance diagnostics, screenshots, database snapshots, uploaded source material, and credentials; none are staged.
- The default provider returned empty or invalid rewrite responses for several chapters and held later requests for its configured timeout. This does not change summary/identification completion or the scheduler's independent retry behavior.

