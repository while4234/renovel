# Git Notes

## Repository Purpose

RENovel is a shared Rust core with Web and Tauri hosts for traceable novel text processing.

## Ignore And Secret Policy

Credentials, .env files, private keys, node_modules, Rust target, and generated build output stay untracked. Neutral fixtures only; no user novels or runtime credentials belong in Git.

## Current Baseline

- Latest committed baseline: PR-09 scoped commit (c8f3cf8, feat: add six-step project creation wizard).
- Working tree: PR-10 scheduler implementation is complete in one scoped local commit; parent pipeline owns push.
- Validation: workspace Rust tests, fmt/check, npm lint/typecheck/contracts/build/unit and configured E2E pass. Workspace clippy is available but fails on nine pre-existing crates/text warnings outside PR-10.

## Change Log

- PR-08 scoped commit: adds lossless preset/custom chapter splitting, preview/save parity, cancellation and resource limits, append-only split revisions, and Web/native boundaries.
- PR-07: adds lossless TXT decoding, source ingestion ports, immutable working/raw blobs, append-only source dependents, and host boundaries.
- PR-09 local commit: adds persisted six-step project creation drafts, atomic immutable project snapshots, idempotent creation, staging cleanup, Web routes, and responsive wizard UI.
- PR-10 local commit: adds durable automatic Run/Job/Attempt processing, leases/fences, limits/backoff, project lock, snapshot binding, cancellable workers, restart recovery, event replay, idempotent publication, Web routes and contract parity. No push or deployment performed.

## Rollback Notes

Schema migration 4 is additive and adds source-bound split revision pointers plus immutable node blobs. To roll back behavior, point a project at its prior source or split revision; retain historical blobs and revisions.
Schema migration 5 is additive and adds wizard drafts, hidden draft source staging, and immutable project snapshot rows. Failed creation transactions roll back all project/config rows; source, split and template blobs remain immutable.
Schema migration 6 is additive and adds scheduler tables and indexes. Migration 7 adds immutable run snapshot binding/hash, ordered job positions and the corresponding index. Stop/fence workers and mark active runs interrupted before rollback; retain successful pipeline result rows and blobs.
