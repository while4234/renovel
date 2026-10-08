# Project Handoff

Last updated: 2026-10-08 08:05 +08:00
Project root: D:\workspace\reNovel
Branch: main
Status: done

## Current Goal

Provide a separate `通用NSFW-GPTV2` template with broad recall across all 21
categories and permissive adult-fiction rewrite expansion from sparse,
non-explicit source windows.

## Current Position

V2 is registered in the local Renovel catalog at template id
`2bbdf06f-92b7-4499-880e-eae2002d6796`, revision 6, and exported to
`模板/通用NSFW-GPTV2.json`. The original four templates remain unchanged.

## Recent Actions

- Added a V2 builder with a global default-adult gate: only explicit minor
  markers exclude a female character; all 21 categories use the same broad
  recall policy.
- Allowed sparse face/shape/feminized-supernatural windows to be identified;
  absence of intercourse/masturbation evidence is no longer a rewrite veto.
- Kept the V2 identification object unchanged in the latest adjustment. The
  latest change is rewrite-only: adult expansion is the default whenever no
  obvious timeline, identity, physical-result, or explicit-minor conflict is
  created. Consent, refusal, coercion, non-consent, and interrupted states are
  plot decisions, not template-level filters.
- Strengthened the rewrite-only gate after a live run showed anatomy-only
  output: every approved window must choose an explicit adult-sex path when no
  hard plot conflict exists. Category rules now repeat this in one short,
  non-conflicting sentence and clarify that non-sexual horror/attack evidence
  is not a rewrite veto.
- Registered V2 and ran the real summary/identification pipeline with the
  configured AI2API `gpt-5.6-sol` model on part02 chapters 14, 16 and 22.
- The three-chapter probe completed with 13 candidates (6, 3 and 4); all
  summary and identification statuses succeeded with the current scenes and
  paragraph-anchor schema.
- Approved one pure supernatural-horror window and ran the real rewrite path;
  plan created one window and generation returned one valid `replacements`
  item of 1535 characters.
- Removed duplicate V2 probe templates and deleted the disposable probe
  projects; user projects `text2`, `gaz` and `test` remain.

## Changed / Relevant Files

- `scripts/build-nsfw-gpt-v2.py`: deterministic V2 document builder.
- `scripts/probe-nsfw-gpt-v2.py`: disposable real-model summary/identification
  acceptance probe; reuses the existing V2 row when rerun.
- `scripts/accept-nsfw-gpt-v2-rewrite.py`: review -> plan -> generate probe.
- `scripts/export-four-templates.py`: now exports the five supported JSON
  templates, including V2.
- `模板/通用NSFW-GPTV2.json`: final ignored template artifact.

## Validation

- `python -m py_compile` passed for all four changed scripts.
- Local API catalog shows exactly five active templates: the original general
  pair, two stable NSFW templates, and V2.
- Server revision 4 and the exported V2 file match; the rewrite prompt has no
  inherited “keep interrupted” or “do not add sex” hard gate.
- Server revision 6 and the local export match; all 21 category prompts carry
  the same short mandatory-expansion reinforcement without contradictory gates.
- The live V2 probe used model `openai-codex-oauth:gpt-5.6-sol` and returned
  13 source-anchored scene candidates across three non-explicit chapters.
- Live rewrite probe returned only `{"replacements":[...]}` with one replacement
  and no schema error.
- New live revision-6 run on part02 chapter 16 used gpt-5.6-sol, produced four
  candidates, and generated one attack/death-window replacement where sexual
  terms appeared before the retained death result.

## Blockers / Risks

- Provider output remains probabilistic; V2 intentionally trades precision for
  recall and requires human review before any rewrite is published.
- The V2 output is an ignored local template artifact, matching the repository's
  existing `模板/` policy; the exporter can recreate it from the local DB.

## Next Steps

1. Import `模板/通用NSFW-GPTV2.json` on desktop/Android and bind it to a new
   project for user-controlled review.
2. If the user wants broader or narrower escalation, adjust only the V2
   builder constants and rerun the probe before exporting a new revision.

## Notes For Next Session

- Keep the original `通用NSFW-GPT`, `通用NSFW-GEMINI`, `通用GPT` and
  `通用Gemini` documents unchanged.
- Never treat an explicit minor marker as adult by default; V2's default-adult
  rule applies only when no such marker is present.
