# Project Handoff

Last updated: 2026-09-30 14:12 Asia/Shanghai
Project root: D:\renovel
Branch: main
Status: done

## Current Goal
Rebuild the novel tool from the supplied Tauri/Rust development contract using the serial PR pipeline.

## Current Position
PR-00 audit is complete. The 50-file contract mirror is tracked under docs/rebuild-plan/; original UI.zip and legacy JSON remain external.

## Recent Actions
- Confirmed the repository baseline and private GitHub remote (`while4234/renovel`, `main`).
- Materialized and audited all 50 embedded contract files under docs/rebuild-plan/.
- Verified external attachment hashes and legacy JSON structure without committing either attachment.
- Recorded available skills, missing dedicated framework skills, toolchain versions, and platform blockers.
- Added PR-00 audit docs, ADRs, requirement trace, and report.

## Changed / Relevant Files
- .gitignore: secret-safe repository rules and ignored pipeline runtime.
- GIT_HISTORY.md: rollback and commit record.
- docs/rebuild-plan/: tracked contract mirror and neutral fixtures.
- docs/audit/: source, skill, toolchain, material, and requirement audit.
- docs/adr/: PR-00 architecture and boundary decisions.
- docs/pr/PR-00-report.md: scoped validation and review record.

## Validation
- `git status --short --branch` / log / remote -> main at `ed087214`; GitHub remote is private and aligned.
- Attachment hash and structure checks -> contract/UI/legacy values match source audit; 25 PNG entries and 13 legacy categories verified.
- Toolchain inspection -> Rust 1.97.1 available by absolute path, Node/npm/pnpm available, Tauri/Android/iOS/Python runners unavailable.
- `git diff --check` and staged diff checks -> pass after PR-00 docs were added.

## Blockers / Risks
- Tauri CLI, Android SDK/ADB, Xcode/iOS toolchain, and a working Python interpreter are not currently available.
- No product code exists yet; contract validation is not product validation.

## Next Steps
1. Start PR-01 from the PR-00 commit and preserve the audit status labels.
2. Resolve or explicitly record Rust PATH, Python, and Tauri CLI availability.
3. Build the shared Rust core and dual-host skeleton with real tests; do not claim mobile support without platform evidence.

## Notes For Next Session
- Use neutral fixtures for tests; do not commit raw UI.zip or the legacy NSFW template.
