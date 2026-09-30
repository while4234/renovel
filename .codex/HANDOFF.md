# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

Deliver PR-16's complete source-bound long-text workbench and diff review on the verified PR-15 baseline. The parent pipeline owns scoped review and the authorized push.

## Current Position

PR-16 implementation, focused tests, report, and full Rust/UI validation are complete. A single scoped local commit is ready for parent verification; no push, merge, deployment, or history rewrite was performed.

## Recent Actions

- Added the project workspace read model with source/split revision metadata, chapter byte ranges and hashes, summary state, approved scene set, current rewrite pointer, and immutable rewrite history.
- Added five-stage navigation, virtual chapter/status tree, persisted summary controls, chapter-isolated scene review and anchor correction, source-bound rewrite planning/publication, technical and quality retry lanes, and historical/current diff review.
- Added changed-only and previous/next navigation, desktop split/mobile inline diff layout, version/target stats, loading/empty/error/stopping states, accessibility semantics, responsive/reduced-motion/forced-colors CSS, focused UI checks, and the workspace route test.
- Added `docs/pr/PR-16-report.md` with validation outcomes, stale default E2E path, responsive/accessibility smoke evidence, rollback, and risks.

## Changed / Relevant Files

- `apps/server/Cargo.toml`, `Cargo.lock`: sha2 dependency for source-bound chapter hashes.
- `apps/server/src/lib.rs`: workspace read model and source/revision test.
- `apps/ui/src/App.tsx`: route project workspaces to the new workbench.
- `apps/ui/src/workbench.tsx`: five-stage workbench, virtual chapter tree, review/rewrite/retry flow, and diff review.
- `apps/ui/src/styles.css`: workbench desktop/mobile/dark/accessibility styling and virtual diff layout.
- `apps/ui/package.json`, `apps/ui/test/workbench.test.mjs`: focused workbench unit test registration and coverage.
- `docs/pr/PR-16-report.md`, `.codex/HANDOFF.md`, `GIT_NOTES.md`: delivery evidence and handoff maintenance.

## Validation

- Rust fmt `--check`, clippy with `-D warnings`, and full workspace tests: pass, exit 0.
- `npm.cmd run lint`, `typecheck`, `test:contracts`, `build`, and UI unit tests: pass, exit 0.
- Default `npm.cmd run test:e2e`: expected exit 1 because the script targets unavailable `C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe`.
- Configured E2E with `CARGO=C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe` and `RENOVEL_RUST_TOOLCHAIN=stable-x86_64-pc-windows-msvc`: pass, exit 0.
- `git diff --check`: pass, exit 0.

## Blockers / Risks

- No implementation blocker. The stale default E2E path is an environment limitation and is documented in the PR report.
- The large diff renderer uses a bounded estimated row height for virtual positioning; source and rewrite history remain immutable and source-bound.

## Next Steps

1. Parent pipeline reviews the scoped diff and commit.
2. Parent performs the authorized non-force push after mechanical verification.

## Notes For Next Session

- Do not push from this child. Preserve source/split revisions and append-only summary/scene/rewrite history.
- PR-17 and later work are out of scope for this commit.
