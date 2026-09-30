# Git History

## Repository Policy

- Local Git is used for rollback, review, and bug investigation.
- Secret files, credentials, real novels, and private source attachments are intentionally ignored.
- Remote pushes use the explicitly authorized private GitHub repository.

## Quick Commands

- Status: git status --short
- Recent history: git log --oneline --decorate -n 20
- Inspect a commit: git show <hash>
- Restore a file from a commit: git restore --source <hash> -- <path>

## Change Log

| Date | Commit message | Type | Files | Validation | Notes |
| --- | --- | --- | --- | --- | --- |
| 2026-09-30 | chore: initialize repository history | init | .gitignore, GIT_HISTORY.md | Not run: baseline snapshot | Created secret-safe local history for the rebuild. |
| 2026-09-30 | docs: establish PR-00 audit baseline | docs | docs/rebuild-plan, docs/audit, docs/adr, docs/pr, .codex/HANDOFF.md | Attachment/hash, manifest, material-count, legacy-structure, and staged diff checks passed; product/platform tests not run | Added the 50-file development contract mirror and truthful PR-00 evidence; original UI/legacy JSON remain external. |
| 2026-09-30 | feat: establish shared Rust runtime hosts | feat | Rust workspace, Axum/Tauri hosts, Vite SPA, DTO generator, scripts, CI, PR-01 report | Rust fmt/test/clippy/build, Web e2e, contract checks, UI typecheck/unit/build passed in x64 MSVC environment; Tauri CLI unverified | PR-01 scoped local commit; no push from child agent. |
| 2026-09-30 | feat: establish responsive UI foundation | feat | apps/ui/src/App.tsx, apps/ui/src/styles.css, apps/ui/src/components/ui.tsx, apps/ui/test/ui-baseline.test.mjs, apps/ui/package.json, docs/pr/PR-02-report.md | UI lint/typecheck/unit/build, Rust fmt/test/clippy, contract checks, Web e2e, and production build passed; browser screenshots and automated contrast remain unverified | PR-02 scoped local commit; no push from child agent. |
| 2026-09-30 | feat: add immutable domain storage | feat | crates/domain, crates/storage, Cargo.toml, Cargo.lock, docs/pr/PR-03-report.md | Rust fmt/clippy/test, npm lint/unit/build/e2e passed; 10 storage tests cover migration, constraints, CAS, blobs, and backup/restore | PR-03 scoped local commit; no push from child agent. |
| 2026-09-30 | feat: add provider protocol adapters | feat | crates/providers, Cargo.toml, Cargo.lock, docs/pr/PR-04-report.md | Provider tests, provider/workspace clippy, non-native workspace tests, lint, server/UI build, UI unit, and Web e2e passed; full native workspace test blocked by embed-resource rustc discovery | PR-04 scoped local commit; no push from child agent. |
