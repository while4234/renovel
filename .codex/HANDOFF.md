# Project Handoff

Last updated: 2026-10-08 22:45 +08:00
Project root: `D:\workspace\reNovel`
Branch: `main`
Status: ready_for_review

## Current Goal

Keep the approved adult-window rewrite behavior in the existing templates, remove only conflicting legacy category wording from prompt assembly, synchronize the rewritten rules into `通用NSFW-GEMINI`, export both templates, and verify desktop/Android package freshness.

## Current Position

The existing `通用NSFW-GPT` template is revision 91. Its validated common rewrite supplement and the polished lower-body anatomy wording are stored in the template. `apps/server/src/lib.rs` only removes the two legacy category-level directness veto phrases during rewrite and allocation prompt assembly; it does not inject a new runtime supplement or rewrite the system prompt. The user manually accepted the desktop `text2` chapter-1 rewrite test.

## Recent Actions

- Fixed the desktop release build by running `npm.cmd run build:desktop`, which builds `apps/ui/dist` before compiling the Tauri binary.
- Updated `通用NSFW-GEMINI` in place to revision 53 by synchronizing the polished common rewrite rule only. Gemini `systemPrompt`, scene-identification rules, category prompts, and `summaryPrompt` were preserved byte-for-byte in the last update.
- Replaced the two ignored exports in `D:\workspace\reNovel\模板` and verified they match the live API documents exactly.
- Rebuilt Android arm64 release from the current UI/Rust source with `npm.cmd run build:android:release`; the new APK passed `apksigner` v2 verification.

## Changed / Relevant Files

- `apps/server/src/lib.rs` — narrow category conflict cleanup and focused unit test.
- `模板/通用NSFW-GPT.json` — exported live revision 91 (ignored runtime artifact).
- `模板/通用NSFW-GEMINI.json` — exported live revision 53 (ignored runtime artifact).
- `.codex/HANDOFF.md` and `GIT_NOTES.md` — continuation and validation notes.

## Validation

- `cargo fmt --all -- --check` passed.
- `cargo test -p renovel-server` passed (30 library tests and 3 binary tests in the earlier validation run; rerun before final commit).
- Template API invariant passed: the latest update changed only each template's `rewriting.commonPrompt`; `systemPrompt`, identification, `categoryPrompts`, and `summaryPrompt` stayed unchanged.
- Export parse/equality checks passed for both files.
- `npm.cmd run build:desktop` succeeded and produced the current release executable.
- Package audit after rebuild: desktop EXE remains current; Android arm64 APK mtime 22:42 is newer than current server/UI sources and contains the newly built Rust `.so`.

## Blockers / Risks

- Android arm64 release is now current and signed with the project's fixed debug certificate using APK Signature Scheme v2.
- Template exports are ignored artifacts and are intentionally not staged.

## Next Steps

1. Review or distribute the current desktop build, Android arm64 APK, and the two exported templates.

## Notes For Next Session

- Keep directness behavior in the editable template; keep code cleanup limited to legacy category compatibility wording.
- Do not stage `.codex/`, `assets/`, ignored template exports, raw prompt data, or runtime databases.
