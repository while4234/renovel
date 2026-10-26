# Illustration prompt rules and evidence

The illustration draft rules are original, versioned application instructions in
`apps/server/src/illustration_prompts.rs` (`illustration-draft-v5`). Its built-in task
rules remain independent of chapter-summary and identification templates; the
selected template's rewriting rules are now an explicit generation context layer
for both text-to-image and image-to-image described below.
The four text-to-image styles are `photorealistic`, `japanese_game_cg`,
`japanese_anime`, and `korean_manhwa`. Image-to-image has no style selector and
preserves the supplied references' style. Mixed known reference styles are
rejected by the illustration application boundary.

Both platforms default to portrait 2:3 (1024x1536). Template v5 includes the user's
selected dimensions and reduced numeric aspect ratio in the text-model request and
requires the resulting prompt to retain both. The same size is also sent as the
image API parameter. Changing size requires drafting again; it is included in the
v5 context hash. Actual decoded dimensions remain recorded and displayed even when
the upstream model returns a different size; such differences are informational
under the latest user acceptance criteria and never trigger automatic regeneration.

Template v5 retains the strengthened 3D rules introduced after real output review
and now targets the tested Chinese fantasy donghua 3D direction. The style is a
general anchor for character portraits, pairs/groups, action scenes, environments,
architecture, props and covers. It uses stylized-realistic East Asian facial
forms and modeled hair when characters appear; PBR cloth, metal, leather, gem,
stone, wood and energy materials apply to whatever the scene contains.
Foreground, subject, background and lighting share one 3D scene space with soft
subsurface scattering, rim light, environment reflections, contact shadows,
moderate volumetric fog, cinematic depth of field and soft glow. It preserves the
user's subject, identity, action, setting and composition while changing only the
shared render language, and rejects photography, flat 2D linework, cel shading
and plastic-toy surfaces. The other three style presets are unchanged.

All drafting modes explicitly preserve the user's current clothing, body type,
person count, props and actions in the final prompt. Current visual requirements
take precedence over conflicting older material while confirmed participants and
reference bindings remain authoritative. A profession never implies a uniform.
These rules guide drafting; original-image inspection is still required to verify
that a generated image actually follows them. Existing v1-v3 drafts and outputs keep
their recorded version and are not automatically regenerated. Their history remains
readable, while a new task using obsolete pre-v4 context requires a new draft.
The optional template snapshot added in v5 does not invalidate v4 draft history.

The text drafting model receives text and reference metadata only. Its instructions
explicitly distinguish prior generation intent from observed image contents and
do not claim that it examined image pixels. Actual reference image bytes go only
to the image-edit endpoint when the user starts image generation.

Image-to-image changes only what the user explicitly requests. Unspecified setting,
action, props and composition remain those of the references. Scene expressions are
handled separately: when plot evidence or user instructions provide an expression,
the scene prompt describes it even if the reference expression differs. Novel context
may clarify identity but must not introduce a new plot or replace the original scene.
For example, a request to soften morning light changes only light. Undescribed
reference details are expressed as "preserve the reference", never invented.

The complete serialized text-model request has a 16,000-character budget. The
host first reserves the full v5 system prefix/suffix, built-in style/task rules,
JSON-escaped user requirements and every ordered reference binding. Only then
does it assign the remaining 512–12,000 JSON-escaped characters to source material.
This prevents a newly selected system template from overflowing an otherwise
valid character request. Extreme fixed system/user input fails explicitly; it is
never silently cut.

Request material uses deterministic, extractive selection. Every participant's
identity/revision and every numbered reference are reserved before optional
content. Character descriptions are split into distinct source clauses, with
age, build, appearance, clothing and identity facts prioritized; aliases and
remaining clauses receive fair per-character limits. Chapter samples are spread
from the beginning through the end of the available material, at most 12 for a
character or 24 for a cover. Source descriptions, aliases and chapter summaries
remain intact in storage. No extra model is called for this selection.

New contexts freeze `materialBudget` and `materialCoverage` (available/included
chapters, alias/fact counts per character, and `compacted`). Saving or generating
from a draft rebuilds material with its frozen budget. Old v4/v5 contexts without
these optional fields keep their original reconstruction rules and remain usable.

## Drawing prompt default template

`provider.defaults.illustrationPromptTemplateId` optionally selects a separate
default template for illustration prompt drafting. An unset field uses only the
built-in drawing rules. A selected missing, deleted or invalid template causes an
explicit error, without falling back to another template.

The existing V1/V2 parser normalizes legacy `breakthroughTemplate` and optional
`breakthroughTemplateAfter` into `systemPrompt` and `systemPromptAfter`. Summary,
identification and extension fields stay out of drawing prompts. For scene and
character drafting, the selected template's `rewriting.commonPrompt` and nonempty
`rewriting.categoryPrompts` are frozen as `rewriteContext`. Both text-to-image and
image-to-image requests compose that context before the generation requirement; an
empty generation requirement therefore still has the template rules, while a user
supplement is appended after them. The resulting `userInstructions` is the
highest-priority visual constraint and overrides conflicting plot or scene
settings. When the supplement and template rules conflict, the supplement takes
precedence. For
image-to-image, reference images provide the bound characters' appearance, while
the final prompt omits facial features, hairstyle, skin tone, body shape and other
appearance descriptions for those bound characters. Unbound incidental characters
such as passersby may still receive appearance descriptions from the plot. Clothing,
action, setting, props and composition come from the plot material and these
higher-priority requirements. The prompt must not say that clothing remains consistent
with the reference image. For image-to-image character portraits, the reference
expression is kept by default and is not repeated in the prompt. For image-to-image
scene illustrations, expression is a scene state rather than reference appearance:
an expression supported by the plot or user instructions must be described even when
the reference is expressionless. Template rewrite rules and user supplements may
change or prohibit an expression; the model handles the conflict and omits a
prohibited expression instead of replacing it with another specific expression. The
system prefix precedes
the built-in drawing rules; a nonempty suffix is a final system message. Provider
adapters retain these system sections using their supported protocol layout.
Built-in purpose, participant, size, style and image-edit constraints remain in
force. No selected template is created or modified by this process.

The prompt task and resulting draft freeze `context.promptTemplate` with the
selected local template `id`, `revision`, `hash`, `systemPrompt`,
`systemPromptAfter` and optional `rewriteContext`. The hash is SHA-256 of
canonical JSON containing `snapshotVersion: "illustration-system-template-v2"`,
the two exact system strings and `rewriteContext`. An old snapshot without the
new field remains readable through the v1 hash compatibility path. Changes to
summary or identification fields do not enter this snapshot.
This embedded snapshot needs no chapter template snapshot or summary execution.
All system sections count toward the existing 16,000-character request limit;
oversized selected templates fail rather than truncating user instructions.

## Model selection

Cover, character and scene drafts all use the single dedicated text-model binding
`provider.defaults.illustrationPromptModelId`. Recorded context uses model scope
`illustration_prompt_default`. Missing, invalid, deleted, image-only or uncredentialed
models fail explicitly. There is no fallback to the global summary model, project
summary or rewrite model, a legacy shared project model, or the default catalog
entry. Selection is read-only; it does not create settings rows, template snapshots,
or summary runs. Historical tasks retain their original recorded model and scope.

The dedicated selector deliberately does not invoke project role resolution,
the wizard's fallback-to-first-model behavior or
`SettingsService::execution_snapshot`, which creates template snapshots.

## Draft task history

Every draft attempt persists a separate `illustration_prompt_tasks` record before
model selection. The record freezes input and, when ready, the selected model and
reference context. A project-scoped request ID and input hash prevent accidental
replay: successful repeats return the existing draft, changed input conflicts,
and failed or cancelled attempts require a new user request ID. Restart recovery
marks incomplete attempts interrupted or links an already published matching
draft; it never calls the model again.

Draft history retains the original generated text and all subsequent user edits
as separate revisions. Editing only the effective prompt does not start a model
call. Both native clients load the saved input and size alongside each draft.
Cancellation keeps the preceding draft and records whether the provider request
had already been sent. Task history belongs to the project and is included in
sync only after it reaches a terminal state.

## Image protocol evidence

The local AI2API source reviewed on 2026-10-24 is the protocol source of truth:

- `D:/AI2API/unified_api/app/image_routing.py`: GPT generation routing and dimensions.
- `D:/AI2API/unified_api/app/image_capabilities.py`: explicit GPT/Grok generation-edit
  model relationships and reference limits. The current GPT 2.5 declarations are
  at `image_routing.py:17-26` and `image_capabilities.py:58-69`.
- `D:/AI2API/unified_api/app/a2e.py`: explicit A2E image model catalog and per-model
  reference limits.
- `D:/AI2API/unified_api/app/image_edits.py`: multipart `image[]`, single output,
  formats, unsupported parameters, and GPT dimension normalization.
- `D:/AI2API/docs/image-to-image-live-acceptance.md`: historical image-edit evidence;
  historical success does not replace a fresh application acceptance run.

The verified current 2.5 variants are `openai-codex-oauth:gpt-image-2.5-sunburst`,
`openai-codex-oauth:gpt-image-2.5-sunburst-i2i`,
`openai-codex-oauth:gpt-image-2.5-flare`, and
`openai-codex-oauth:gpt-image-2.5-flare-i2i`. Both variants allow up to 16 reference
images in this gateway. The former image-only discovery omitted these real IDs
because the reviewed fallback registry contained only 2.0 and their catalog entries
did not supply output-modality metadata; adding the four exact reviewed IDs fixes
discovery without guessing a name. The old GPT Image 2 bindings remain readable for
historical configurations. Future acceptance calls use the explicitly selected 2.5
IDs. The seven UI presets pass both local
validators unchanged: 1024x1024, 1536x1024, 1024x1536, 1536x1152, 1152x1536,
1536x864, and 864x1536. The result decoder always records the actual dimensions.

OpenAI-compatible model catalogs do not uniformly carry output modality metadata.
Discovery therefore uses explicit image-output metadata or this reviewed registry;
image-looking names and vision-input support alone are never sufficient evidence.
Unknown manual models require explicitly saved capability bindings; no `-i2i`
suffix is inferred for an arbitrary model.

Configured generation and edit IDs are sent verbatim to the respective OpenAI
generation and edit endpoints. One ID can serve both endpoints; the reviewed
gateway registry does not select companion IDs or append suffixes. Missing edit
configuration defaults to the selected generation ID. An explicit null or empty
operation ID still disables that operation. Saved distinct IDs remain distinct.
Capability metadata determines limits, not the user's selection; changing to an
unrelated ID does not inherit another model's larger size/reference allowances.
An unknown explicit operation uses conservative square/one-reference limits until
matching capability metadata is supplied. Discovery always returns the complete
image-only provider catalog, including entries unrelated to the saved selections.

The capability API includes `maxReferenceImages` (and legacy `maxReferences`),
`referenceLimitSource`, enabled `modes`, and `modeLimits` for both operations. A
conservative one-reference limit is identified as an application precaution, not
claimed as an upstream confirmed maximum. Image-to-image prompt creation requires
the selected `imageModelId` and checks mode, size and reference count before sending
any text-model request; image submission checks again before sending image bytes.

Generation/edit requests are never automatically retried. A timeout, cancellation,
or broken connection after submission has an unknown outcome. Catalog connection
tests only issue GET requests and never generate an image.
