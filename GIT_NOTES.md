# Git Notes

## Repository Purpose

RENovel is a shared Rust core with Web and Tauri hosts for traceable novel text processing.

## Ignore And Secret Policy

Credentials, `.env` files, private keys, `node_modules`, Rust `target`, and generated build output stay untracked. Neutral fixtures only; no user novels or runtime credentials belong in Git.

## Current Baseline

- Latest committed baseline: PR-09 scoped commit (`feat: add six-step project creation wizard`).
- Working tree: clean after the PR-09 scoped commit; parent pipeline performs mechanical verification and push.
- Validation: workspace Rust tests, fmt, TypeScript checks, contracts, build, unit tests, server E2E, and responsive Chrome smoke pass; workspace clippy is unavailable because the matching cargo-clippy component is not installed.

## Change Log

- PR-08 scoped commit: adds lossless preset/custom chapter splitting, preview/save parity, cancellation and resource limits, append-only split revisions, and Web/native boundaries.
- PR-07: adds lossless TXT decoding, source ingestion ports, immutable working/raw blobs, append-only source dependents, and host boundaries.
- PR-09 local commit: adds persisted six-step project creation drafts, atomic immutable project snapshots, idempotent creation, staging cleanup, Web routes, and responsive wizard UI.
- PR-09 scoped local commit; parent pipeline may push the current HEAD after mechanical verification.

## Rollback Notes

Schema migration 4 is additive and adds source-bound split revision pointers plus immutable node blobs. To roll back behavior, point a project at its prior source or split revision; retain historical blobs and revisions.
Schema migration 5 is additive and adds wizard drafts, hidden draft source staging, and immutable project snapshot rows. Failed creation transactions roll back all project/config rows; source, split, and template blobs remain immutable.
