# Git Notes

## Repository Purpose

RENovel is a shared Rust core with Web and Tauri hosts for traceable novel text processing.

## Ignore And Secret Policy

Credentials, `.env` files, private keys, `node_modules`, Rust `target`, and generated build output stay untracked. Neutral fixtures only; no user novels or runtime credentials belong in Git.

## Current Baseline

- Latest committed baseline: `61b74f0` (`docs: record paused PR-07 handoff`).
- Working tree: PR-07 changes are staged only when the final scoped commit is created.
- Validation: workspace Rust tests, fmt, TypeScript checks, contracts, build, unit tests, and an explicitly configured E2E smoke test pass; workspace clippy is unavailable because the matching cargo-clippy component is not installed.

## Change Log

- PR-07 (current local change): adds lossless TXT decoding, source ingestion ports, immutable working/raw blobs, append-only source dependents, and host boundaries.

## Rollback Notes

Schema migration 3 is additive and backfills working-blob fields from existing source blobs. To roll back behavior, point a project at its prior source revision; retain historical blobs and revisions.
