# Project Handoff

Last updated: 2026-10-04 13:44 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: Prompt/window-size investigation completed with read-only live model simulations; no source, template, database, or rewrite result was changed in this turn.

## Current goal

Determine why the generic GPT template produces less explicit adult detail and why Gemini 3.8 Flash often undershoots the requested character increase, while keeping prompts concise and leaving retries user-controlled.

## Findings

- Generic and pairing templates share the same category prompts. The pairing template's materially longer common prompt adds stronger execution requirements for past/incomplete scenes and concrete body/action detail; the generic system also contains broad permission to summarize or fade out. This is the primary prompt-level difference.
- The rewrite bridge already sends one provider request per approved window (`apps/ui/src/workbench-bridge.ts`), not one merged multi-scene request.
- For `test` chapter-0, a 1,000-character chapter target was allocated as windows 939 and 61; a 2,000-character target was allocated as 1,877 and 123. Read-only live GCLI/Gemini simulations showed the larger target produced longer, target-reaching replacements and concrete anatomy/action markers in both windows in that sample. This is evidence for a per-window budget effect, not a guarantee.
- Quality evaluation is chapter-level after patches are merged and uses a 90% lower bound; it does not enforce each window's allocated target. A short window can therefore be masked by another window's surplus.
- Direct simulations used one provider call per variant and did not publish. The existing server's separate invalid-JSON retry was not exercised by these simulations; no word-count retry was added.

## Validation evidence

- Template snapshot used for `test`: generic revision 5, immutable blob `0b91796f...`; pairing comparison revision 3, blob `98c0e6f...`.
- Live target comparison used model `抗截断-gemini-3.8-flash`, chapter-0, identical source/windows/assembler, target totals 1,000 vs 2,000; response statistics and hashes were recorded without retaining raw generated prose in this handoff.
- Parallel word-count analysis confirmed the concise system-rule experiment improved one first draft's net increase but still did not guarantee the target; current backend lower bounds are `ceil(target*0.9)` and user-triggered quality retry remains separate.
- `git status` remains unchanged except for the pre-existing untracked `docs/rebuild-plan/rewrite-quality-prompt-experiment.md`.

## Next step

Before code changes, decide whether to change only prompt assembly, change per-window target allocation (for example a minimum floor), or raise the default chapter target. Any implementation should remain minimal, avoid adult-specific rules outside the template, and add focused tests before rebuilding.

Never place credentials, `.env` values, raw prompts, or generated chapter text in this file.
