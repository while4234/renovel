# Project Handoff

Last updated: 2026-10-27 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: implementation and native acceptance complete

## Current Goal
Chapter expansion budget plus scene minimum/maximum, preserving the previous generation prompt verbatim except numeric targets. Keep the new allocation algorithm for every configuration, including both limits set to zero.

## Current Position
Final source, serial native builds, installed acceptance and full check:ci passed. Accepted packages and exact delivery/CI receipt are under ignored `.codex/acceptance-image/20261027-budget/`. No allocation rollback is intended.

## Recent Actions
- Budget v2 applies minimum150/default and maximum0/unlimited; validates enabled maximum >= minimum; clamps each allocation independently without rescaling to T. Final E drives publication and quality, including E below300/above20000.
- Removed the temporary both-zero legacy allocation branch after the user's correction. Both zero disables clamps only. Restored `rewrite_prompt` and `rewrite_system_prompt` byte-for-byte from e2957ec. Removed “本场景新增字数目标至少为 N 字”; retained “本窗口建议净增字符：N”.
- Actual HTTP provider regression compares full system/user messages to an e2957ec neutral golden, allowing only numeric substitutions. Allocation prompts remain separate from generation.
- Persisted budget snapshots with revisions (schema29); scene reuse requires budget equality. Configuration changes reallocate without repeating summary/identification.
- Fixed Android iframe sizing when IME shrinks visual viewport and desktop configuration-dialog height at960x640.

## Relevant Files
- `crates/application/src/rewrite_budget.rs`, settings/wizard/rewrite/quality, domain/storage migration and revision persistence.
- `apps/server/src/lib.rs`, neutral `rewrite_legacy_prompt_fixture.json`, generated contracts.
- Workbench bridge/React entry points, production budget patch and bundled Vue assets; `docs/rewrite-budget.md`.

## Validation
- Final serial Windows installer -> Android arm64 release -> strict release:check passed; logs `.codex/budget-number-only-{desktop,android,release}.log`.
- Full post-native check:ci passed: UI313 passed/118 optional browser environment skips; skin25; Rust487 passed/1 existing ignored/0 failed; lint/typecheck/contracts/server+UI build passed. Log `.codex/budget-check-ci.log`.
- Installed Windows: both0 gives one model allocation + ten100-character calls/E1000; min150 gives one allocation + ten150-character calls/E1500 without repeating summary/identification; single T1500/max700 gives700. Invalid max<min rejected; cancel/reopen preserved settings; restart retained min150/max0, body and E1500 quality.
- 176 native matrix screenshots cover config/wizard/result under four themes, plus locking, invalid-input, real Android keyboard and restart. Windows requested768x1024 is constrained to actual944x1024 (physical946x1026); other desktop CSS sizes match. Android five sizes plus320x280, DPR1/safe24px (IME bottom0). Receipt: `acceptance-receipt.json`.
- Production patch repeat-build idempotency passed. Packages, runtime DBs, logs and screenshots are ignored. The neutral prompt golden is intentional test source.
- SHA256: NSIS `71ca3cfc32ab71a46b1d41d9140e629bb54f3d3843dc8fbf79983fae68cb34c4`; APK `4c91fb35b075d67409134c6d22438f474c7cb16215fce75e97916275aee81eb1`; portable EXE `15f1e47ecd8a00b04cbafa8f0c9118008db21a23311d63c7125e73c9905674a5`.

## Known Limits
- User's real-project rule mismatch was not reproduced; no project/chapter example supplied. Structural request compatibility is verified; do not claim a proven cause of actual output quality.
- Old schema28 APK startup crash reproduced against schema29 data. Current package starts without clearing data; original user's APK/device cause remains unconfirmed. Do not downgrade or clear their DB.
- Android native layout accepted; actual user-project functionality remains user-owned. Browser skips are not native acceptance.
- `dual-zero-functional-receipt.json` is from an abandoned temporary branch and excluded. Use `number-only-functional-receipt.json`, `floor-final-functional-receipt.json`, `ceiling-functional-receipt.json`.

## Delivery / Cleanup
- Exact pushed commit and terminal remote CI URL/conclusion are recorded in ignored `delivery.json` when publication completes.
- Removed16 task-created project/model/template entities only. Restored Android390x844/density160/dark/hardware-keyboard IME0 and Windows original custom skin; stopped owned simulator/emulator/app. User projects retained.
- Single-agent work only. Development lessons and user correction recorded; dev-finish completed.
