# Git Notes

## Repository Purpose

RENovel is a shared Rust core with Web and Tauri hosts for traceable novel text processing.

## Ignore And Secret Policy

Credentials, `.env` files, private keys, `node_modules`, Rust `target`, and generated build output stay untracked. Neutral fixtures only; no user novels or runtime credentials belong in Git.

## Current Baseline

- Latest committed baseline: PR-08 scoped commit (`feat: add rich chapter splitting and preview revisions`).
- Working tree: clean after the scoped PR-08 commit; parent pipeline performs mechanical verification and push.
- Validation: workspace Rust tests, fmt, warning-clean check, TypeScript checks, contracts, build, unit tests, and an explicitly configured E2E smoke test pass; workspace clippy is unavailable because the matching cargo-clippy component is not installed.

## Change Log

- PR-08 scoped commit: adds lossless preset/custom chapter splitting, preview/save parity, cancellation and resource limits, append-only split revisions, and Web/native boundaries.
- PR-07: adds lossless TXT decoding, source ingestion ports, immutable working/raw blobs, append-only source dependents, and host boundaries.

## Rollback Notes

Schema migration 4 is additive and adds source-bound split revision pointers plus immutable node blobs. To roll back behavior, point a project at its prior source or split revision; retain historical blobs and revisions.
