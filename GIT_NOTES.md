# Git Notes

## Repository Purpose

RENovel is a shared Rust core with Web and Tauri hosts for traceable novel text processing.

## Ignore And Secret Policy

Credentials, .env files, private keys, node_modules, Rust target, and generated build output stay untracked. Neutral fixtures only; no user novels or runtime credentials belong in Git.

## Current Baseline

- Latest committed baseline before PR-12: PR-11 scoped commit `03098b8`.
- Working tree: PR-12 scene review and source-anchor implementation is complete in the current local commit; run `git rev-parse HEAD` for its hash. Parent pipeline owns push.
- Validation: Rust fmt/workspace tests, npm lint/typecheck/contracts/build/unit and configured E2E pass. Workspace clippy remains red on pre-existing text/storage warnings.

## Change Log

- PR-12 local commit (current `HEAD`): adds additive migration 9 for source-bound ApprovedSceneSet revisions and chapter-summary revision joins; deterministic paragraph/quote scene candidates and highlights; explicit approve/reject/category/range review with partial-review accumulation, overlap merging, source/split/regeneration invalidation, planning fences, HTTP routes, bulk review UI, and Rust/JSON/TypeScript contract parity. No push or deployment performed.
- PR-11 local commit: adds additive summary migration 8, independent summary and source-scene identification tasks, characters/keyEvents/plot schema validation, long-chapter chunk coverage and ordered merge, one format repair, failed-subtask-only retry, response classification, source paragraph/quote byte evidence, append-only history, regeneration rollback, HTTP controls, summary workspace UI and contract parity. No push or deployment performed.
- PR-10 local commit: adds durable automatic Run/Job/Attempt processing, leases/fences, limits/backoff, project lock, snapshot binding, cancellable workers, restart recovery, event replay, idempotent publication, Web routes and contract parity. No push or deployment performed.
- PR-09 local commit: adds persisted six-step project creation drafts, atomic immutable project snapshots, idempotent creation, staging cleanup, Web routes, and responsive wizard UI.
- PR-08 scoped commit: adds lossless preset/custom chapter splitting, preview/save parity, cancellation and resource limits, append-only split revisions, and Web/native boundaries.
- PR-07: adds lossless TXT decoding, source ingestion ports, immutable working/raw blobs, append-only source dependents, and host boundaries.

## Rollback Notes

Schema migration 4 is additive and adds source-bound split revision pointers plus immutable node blobs. To roll back behavior, point a project at its prior source or split revision; retain historical blobs and revisions.
Schema migration 5 is additive and adds wizard drafts, hidden draft source staging, and immutable project snapshot rows. Failed creation transactions roll back all project/config rows; source, split and template blobs remain immutable.
Schema migration 6 is additive and adds scheduler tables and indexes. Migration 7 adds immutable run snapshot binding/hash, ordered job positions and the corresponding index. Stop/fence workers and mark active runs interrupted before rollback; retain successful pipeline result rows and blobs.
Schema migration 8 is additive and adds summary runs, ordered chapter tasks, append-only summary revisions, and per-stage attempts. Stop summary processing and retain the prior current revision if a new result fails; source and snapshot hashes keep evidence bound to the same immutable inputs.
Schema migration 9 is additive and adds append-only approved scene sets plus chapter-to-summary-revision joins. Source, split, and reviewed-chapter changes mark current sets stale while preserving history. To roll back behavior, explicitly append the desired same-source historical decisions as a new revision.

## Validation Notes

- PR-11 focused application/storage/server tests pass (19/23/9) and the full workspace Rust plus UI unit suite passes.
- `npm.cmd run lint`, `npm.cmd run typecheck`, `npm.cmd run test:contracts`, `npm.cmd run build`, and configured `CARGO` E2E pass.
- Required workspace clippy exits 1 on nine existing `crates/text` warnings and two existing `crates/storage` warnings in pre-PR-11 code. New summary code has no clippy warning.
- Default E2E exits 1 because the repository script hardcodes unavailable `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe`; the installed Cargo override passes.
- PR-12 focused scene-review tests (8), full workspace Rust tests, UI checks, contract generation, production build, and configured E2E pass. Default E2E still exits 1 on the repository's unavailable hardcoded Cargo path. Workspace clippy still exits 1 on the pre-existing nine `crates/text` and two `crates/storage` warnings; no PR-12 warning was reported.
