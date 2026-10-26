# Illustration implementation contract

Status: implementation contract, 2026-10-25. Domain/storage DTOs live in
`crates/domain/src/illustrations.rs`; transport adapters use camelCase JSON.

## Ownership

- Main agent: HTTP routes, central model CRUD, legacy bridge/hooks, contract/build integration and native acceptance.
- Image API agent: image provider transport/capabilities and independent prompt templates/model resolution.
- Domain agent: character/scene/assets/jobs/drafts/placement storage, schema 28, sync and EPUB.
- UI agent: maintainable `apps/ui/src/illustrations` overlay, styles and component logic tests.

## Shared model picker and durable history cleanup (l)

Text and image model selectors use the same editable dropdown. In custom skin
mode, only the popup repaints a clipped, viewport-aligned copy of the complete
host wallpaper beneath its existing glass tint. It hides intervening form text
without changing other surfaces, wallpaper crop, scale or opacity. The popup
tracks iframe geometry and the intersection of every accessible ancestor's visual
viewport, including keyboard resize/scroll when the embedded viewport itself does
not change. Borders, CSS padding (including the Android safe area) and independent
axis scaling are mapped into local coordinates through one shared content-origin
conversion used by both bounds and wallpaper alignment.
Short keyboard viewports keep search, close and scrollable options in the popup;
only redundant explanations collapse. Popup bounds
remain inside the visible host intersection when the input has scrolled outside
the viewport; resizing does not leave the dropdown beyond the screen edge.

`POST /api/illustration-jobs/delete` accepts `jobs` containing `projectId`,
`jobId`, `expectedStatus` and `expectedUpdatedAt`. Its atomic result reports
`deletedJobIds`, exact `deletedPromptDraftIds`, and skipped IDs with
`active | changed | missing` reasons. Single, selected, all and unsuccessful-only
cleanup share this route. The explicit abandon route returns the same deletion
IDs alongside the internal abandoned job. Both public history views, loaded
job/draft state and draft selection lists remove those IDs immediately.

Schema 28 stores deletion tombstones, backfills old abandoned attempts, and
migrates exact legacy local notification signatures through the server. The
internal immutable attempt remains for idempotency and asset provenance; it
cannot be replayed or loaded as a draft. Only the exact draft revision with no
visible consumers is hidden. Other revisions, successful images, primary
portraits, covers and body placements remain. Active tasks and events changed
since confirmation are not deleted. Deleting unknown outcomes abandons local
tracking without claiming that the upstream request stopped.

Current-schema sync merges deletion intent monotonically when the same internal
attempts are present. Concurrent deletions on two devices converge. A newly
visible consumer can retain a shared exact draft. Old-schema packages or packages
missing/changing a locally deleted attempt are rejected instead of resurrecting
history or discarding idempotency. Backup and project deletion include both new
tombstone tables.

## Shared input fields

`purpose`: `cover | character | scene`. `targetId` is null for cover.
`mode`: `text_to_image | image_to_image`.
`styleId`: `photorealistic | japanese_game_cg | japanese_anime | korean_manhwa`,
required for text-to-image and null for image-to-image.
`requestedSize`: a supported `WIDTHxHEIGHT` value, never an invented ratio.
`referenceAssetIds`: ordered asset IDs; `participantCharacterIds`: confirmed scene actors.
`unknownStyleConfirmed`: explicit compatibility confirmation for uploaded references.
`userInstructions`, `contextRevision` identify instructions and source revision.
Image jobs additionally take `requestId`, local catalog `modelId`, optional
`promptDraftId`, and `effectivePrompt`. The server resolves remote generation/edit IDs.

The server rejects mixed known reference styles, missing portraits, stale context,
invalid sizes, text-model binding to image tasks, and image-model binding to text tasks.

Characters expose `primaryPortraitAssetId`. The first new portrait becomes the
primary asset atomically; later versions keep the choice. Clearing a primary is
explicit and is not undone by reads or new versions. Schema 25 migrates a single
existing portrait as primary; old multiple-version sets remain unselected until
the user chooses. Asset deletion explicitly clears its current primary binding in
the same transaction as removing the asset and its other current-project uses.

Schema 27 conservatively consolidates exact normalized primary names and explicit,
self-contained alias declarations. Unlabelled parentheses and mentions inside
relationship prose are not identity evidence. Shared aliases claimed by distinct
primary names stay ambiguous and do not join their components. Stored aliases are
not parsed again as fresh name syntax. Schema 26's broader inference could link
different people, so its data requires the following repair before release.
`characterRedirects` maps removed IDs to a live canonical character in the same
project; the map is flattened. Canonical selection prefers user-edited records,
then an existing primary choice, then stable chapter/ID order. All portrait asset
rows move to that character without replacing image bytes or frozen provenance.
The canonical primary choice, including an explicit null, wins; a competing old
primary remains an ordinary asset. Occurrences are deduplicated by chapter, and
the role list remains five entries per page. Current scene selections resolve
through redirects; a selection that collapses duplicate identities requires
confirmation. Old jobs, drafts and reference inputs retain their original IDs;
replay and newly completed old-target jobs resolve current ownership separately.

The schema 27 upgrade archives legacy character/redirect/occurrence/primary rows,
restores old IDs from redirect source snapshots and rebuilds missing people only
from effective summary name fields. It does not manufacture people from polluted
alias strings. Original summaries, image bytes and frozen jobs/drafts/references
remain unchanged. Asset ownership is restored only from durable original job or
draft targets or the new explicit asset-origin table. Historical uploads without
such evidence stay in their current library; opaque provenance and image pixels
are not evidence of a person's identity. A compact recovery receipt records
uncertain asset IDs, restored IDs and the need to confirm current scene selections.
Historical manual-versus-automatic intent was not recorded; unproven legacy edges
cannot be treated as confirmed manual relationships.

`POST /illustrations/characters/{sourceCharacterId}/merge` takes
`{targetCharacterId, expectedSourceRevision, expectedTargetRevision}`. One Immediate
transaction checks live same-project identities, both revisions and a strictly
higher target chapter count, then moves current ownership and saves a persistent
manual edge. Equal-frequency/self/cross-project/stale merges fail without partial
changes. The chosen target name and primary selection survive refresh/restart/sync;
the confirmed source identity does not authorize swallowing third parties sharing
an ambiguous alias. The legacy PATCH `mergeCharacterIds` field must be empty.
Automatic descriptions show the earliest nonempty observation in chapter order;
user-edited descriptions remain explicit overrides. Full source evidence remains
available to prompt selection, including names with parenthetical descriptions.

Scenes expose `candidateCharacterIds` from their own source window plus
source-backed names/aliases mentioned in that scene's evidence. Evidence names
are accepted only when the same spelling is present in the immutable chapter;
there is no chapter-summary or project-wide roster fallback. Only this set can
be selected for either generation mode.
`participantSelectionRequired` flags an unconfirmed scene or an old draft containing
out-of-scene actors; the user must confirm the effective selection. Image mode fills an unselected role from
its primary portrait, retains explicit choices and freezes reference order.
Selected reference count must fit the configured edit model's `maxReferences`;
the UI and server reject excess before dispatch.

Every scene also carries the source split heading as `chapterTitle` and the
human-readable identification rule as `categoryName`. These are display
metadata derived from the confirmed source/review records; they do not change
the immutable chapter binding or category ID. The scene list numbers scenes
within each source chapter and renders the stable label
`第20章 标题 场景1 亲吻场景` (falling back to the internal chapter order only
when an older record has no saved heading). A chapter selector uses the same
source heading, so adjacent scenes and chapters remain distinguishable even
when several scenes share a paragraph or rewrite window.

## HTTP surface

All project routes start `/api/projects/{projectId}`:

| Method | Path suffix | Result |
|---|---|---|
| GET | `/illustrations?characterPage=1&search=&chapterId=` | workspace: characters page/index, characterRedirects, scenes, assets, jobs, placements, cover, image models |
| POST | `/illustrations/characters/refresh` | characters page |
| PATCH | `/illustrations/characters/{id}` | character |
| POST | `/illustrations/characters/{sourceCharacterId}/merge` | character; targetCharacterId plus both expected revisions, strictly higher target frequency |
| PUT | `/illustrations/characters/{id}/primary-portrait` | character; assetId selects a primary portrait or null explicitly clears it |
| PUT | `/illustrations/scenes/{id}/draft` | scene draft |
| POST | `/illustration-prompt-drafts` | persisted prompt draft with generatedPrompt and provenance; does not generate images |
| GET | `/illustration-prompt-drafts` | draft revision history with frozen original input |
| PATCH | `/illustration-prompt-drafts/{id}` | append edited prompt revision after context/revision validation |
| GET | `/illustration-prompt-drafts/tasks` | persisted prompt task history, including failures and cancellation |
| GET | `/illustration-prompt-drafts/tasks/{id}` | project-owned prompt task |
| POST | `/illustration-prompt-drafts/{requestId}/cancel` | cancel prompt wait without replacing the current draft |
| POST | `/illustrations/jobs` | persisted job; asynchronous generation |
| GET | `/illustrations/jobs/{id}` | job and result asset if completed |
| POST | `/illustrations/jobs/{id}/cancel` | job; sent requests become unknown |
| POST | `/illustrations/jobs/{id}/abandon` | explicit release after reviewing an unknown result; no upstream cancellation claim |
| POST | `/illustrations/assets` | imported asset; body includes metadata and contentBase64 |
| GET | `/illustrations/assets/{id}/content` | bytes with actual image MIME |
| DELETE | `/illustrations/assets/{id}` | `{deleted:true}`; atomically removes current-project placements/cover/primary uses and asset; active task references return 409 |
| PUT | `/illustrations/cover` | cover; assetId null restores placeholder |
| POST | `/illustrations/placements` | idempotent placement |
| DELETE | `/illustrations/placements/{id}` | `{deleted:true}`; removes only the inline placement, retaining asset and prose |
| GET | `/illustrations/chapters/{id}/reader` | shared illustrated chapter blocks |

`GET /api/illustration-capabilities?modelId=...` returns supported sizes/modes and
the registry evidence; `modelId` is the local saved model ID when supplied.
Its resolved capability includes per-mode `modeLimits`, `maxReferenceImages`
and `referenceLimitSource`; a conservative limit is labelled as such. Image-mode
prompt drafting also requires `imageModelId` to check the selected connection's
reference capacity before calling the prompt model. This transport-only selection
is separate from the domain input and dedicated prompt-model binding.
Model CRUD and preview endpoints retain `/api/models`, image models carry
`provider: custom_image`, `protocol: openai_images`, `modelKind: image`, and
`generationModelId` / `editModelId` in configJson. Text models retain their existing format.

Both model kinds use the shared full-width add/edit surface. Fetching models
refreshes the complete provider candidate list without replacing either selected
ID. A generation selection initially sets the edit ID to the exact same string;
an explicit edit selection disables following until the user restores it.
`editModelFollowsGeneration` persists that preference. No suffix pairing or
automatic `-i2i` transformation is performed. Both operations may share an ID.

`provider.defaults.illustrationPromptModelId` is the dedicated saved text model
for all cover, character and scene prompt drafts. No summary/rewrite binding is
used as fallback. Missing, deleted or image-only bindings fail clearly while
manual prompt editing remains available. Drafts freeze the actual model and
configuration revision under `modelScope: illustration_prompt_default`.

`provider.defaults.illustrationPromptTemplateId` independently selects the optional
prompt template. Template v5 keeps that revision's `systemPrompt` and
`systemPromptAfter` alongside the built-in task/style/size/edit rules. It also
freezes the selected `rewriting.commonPrompt` and non-empty
`rewriting.categoryPrompts` as the optional `rewriteContext`. The frozen
`context.promptTemplate` stores `{id,revision,hash,systemPrompt,systemPromptAfter,
rewriteContext?}`; the current hash covers all three canonical strings. For both
text-to-image and image-to-image drafts, the rewrite context is the base of
`userInstructions` and a user supplement is appended after it. This combined
requirement has priority over conflicting plot settings, and the direct user
supplement has priority over a conflicting template rule. In image-to-image
drafts, references provide the bound characters' appearance and the final prompt
omits facial features, hairstyle, skin tone, body shape and other appearance
descriptions for those bound characters. Unbound incidental characters such as
passersby may still receive appearance descriptions from the plot. Clothing,
action, setting, props and composition follow the plot and these requirements, so
the prompt must not preserve reference-image clothing by default. For image-to-image
character portraits, the reference expression is kept by default and is not repeated
in the prompt. For image-to-image scene illustrations, expression is a scene state:
plot or user requirements should be described even when the reference is
expressionless. Template rewrite rules and direct supplements can change or prohibit
an expression; the model handles the conflict and omits a prohibited expression
instead of replacing it with a different specific expression.
Summary and identification sections remain outside this context. An absent
selection uses the built-in template. Later changes to the global selection do not
silently rewrite an existing draft. Snapshots without `rewriteContext` remain
readable through the legacy hash compatibility path; v4 drafts remain valid and
v1–v3 drafts remain readable but require new drafting before new generation.

New f contexts optionally freeze `materialBudget` and `materialCoverage`. The
server reserves the actual system sections, task rules, user instructions and
reference metadata before allocating at most 12,000 JSON-escaped Unicode scalars
to material; final message content is checked against 16,000 scalars. These are
character limits, not model-token estimates. The sampler retains every confirmed
participant/revision and ordered reference mapping, then selects literal source
excerpts and representative chapters (cover up to 24, character up to 12, scene
its own chapter). Full stored descriptions and aliases are not shortened.
Coverage records selected versus available facts/aliases/chapters, not visual
recognition results. Context validation rebuilds using the frozen material budget;
an old v4/v5 context without that field uses its original selection algorithm.
Changing a global template does not substitute a different budget or system
snapshot into an old draft. Required fixed input that cannot fit is rejected
clearly before a provider call instead of silently dropping a participant or user
requirement.

`GET /api/illustration-jobs` returns all active and the latest 100 terminal jobs,
including the owning project name, purpose, status and result asset ID. It excludes
prompt/manuscript content. The native runtime owns generation after submission;
closing the panel, reading another chapter or changing projects does not cancel it.
The persistent global task entry polls active jobs and reports new completion or
failure without navigating away from the user's current page. Closing the whole
application interrupts its local runtime. On startup, a persisted queued image job
becomes failed (not sent); sent/running jobs become unknown. No recovery path sends
an image request automatically. Unknown jobs keep their reference protection until
the user explicitly abandons tracking. Active prompt tasks also recover terminally
without replacing their previous draft.

## UI bridge

Standalone iframe overlay `window.__RENOVEL_ILLUSTRATIONS__` exposes
`open({projectId,view:'cover'|'workspace'|'model',modelId?})` and `close()`.

- `illustration_request({method,path,body?})`: same-origin native/web API, approved illustration paths only. Existing bridge result envelope remains `{success,data}`.
- `illustration_asset_url({projectId,assetId})`: local Blob URL, no upstream URL.
- `illustration_release_asset_url({projectId,assetId,thumbnail,url})`: release a matching preview lease.
- `illustration_pick_image()`: `{name,mimeType,contentBase64}` from native/browser picker.
- `illustration_save_asset({projectId,assetId})`: native/browser save.

Model overlay reuses existing model commands with image fields. New code uses
semantic skin tokens, full-image contain display, and a separate explicit thumbnail crop.
Mobile navigation places image tasks in column four and sync/settings in column
five. Reference previews preserve request order and label each image and role.
Desktop and Android share the same portrait initial size, 1024x1536 (2:3).
Explicitly selected sizes and saved draft dimensions take precedence over defaults
and device rotation. Prompt templates v4/v5 include the chosen dimensions and ratio
in the prompt-model input and generated instructions, as well as the image API
size parameter. Changing size invalidates the draft context and requires new
drafting. Historical v2/v3 drafts remain readable with their original provenance.
The returned image's actual dimensions are retained separately; a mismatch is
shown beside the asset without cropping, altering or automatically retrying it.

The merge reader and EPUB share ordered text/image blocks. The merge panel exposes
explicit EPUB and TXT export actions for the current project without requiring a
rewrite run; unrewritten chapters use their original text. These actions do not
change the project's configured default export format. EPUB embeds local images;
TXT contains text only.

## Persistence, deletion and migration

Asset deletion first checks all active references in one immediate transaction.
Queued/sent/running/unknown image references, queued/running prompt references and
invalid cross-project current uses block with `ILLUSTRATION_ASSET_IN_USE` before
any placement or binding changes. Otherwise, the same transaction removes the
project's placements, cover use, primary portrait use and asset. An already absent
asset is an idempotent success for an existing project. Historical task/draft data
and export/source-image blob references remain available; normal blob GC respects
those references. The UI confirmation describes the affected current uses.

The g storage patch also holds a SQLite Immediate write transaction before image
bytes are published/reused, through blob registration and the asset/job reference
commit. GC holds the corresponding write transaction through its reference check,
blob-row deletion and file removal, including when another Storage instance uses
the database. A failed SQL deletion never removes the file; failed physical
removal rolls back the row deletion. Terminal-job replay/status checks precede
publication. Project synchronization decodes and validates outside the lock, then
publishes/registers blobs and imported references inside the same Immediate
transaction. Export's verified missing-file recovery also holds that lock.
Backup reserves a separate same-database writer connection through both the SQL
snapshot and file copy; its source connection remains free of a write transaction
so SQLite's backup API can progress. The guard makes no changes and is released
on success or copy failure. Restore remains an offline/new-target operation.
These changes close the same-hash publication/deletion and backup/GC windows
found after f was frozen; they add no schema migration and are not in the f binary.

Schema 26 migration explicitly moves and deletes source-character occurrences;
it does not depend on foreign-key cascade while migration has foreign keys off.
The f repair keeps schema 26 and also compensates existing e databases on normal
`Storage::open`: only orphan occurrences whose old ID has a verified same-project
redirect to a live canonical character are copied/deduplicated and removed.
Unknown or cross-project orphans are left for an explicit integrity error rather
than guessed repair. Reopening is idempotent. Tests check integrity and export
immediately after migration, before a character refresh can hide a defect.

Sync packages remain version 3 and now declare schema 27. They include portrait
preferences, redirects, manual identity edges, immutable asset-origin names and
the legacy recovery archive with existing image records. Missing schema27 tables,
older declarations carrying these tables, or old packages overwriting upgraded
character state are rejected. Overwrite is blocked while image
jobs remain active or unknown, or prompt tasks remain active. Backups preserve
the database and referenced local blobs. Project-only sync preserves frozen
prompt-template systems while hidden template placeholders satisfy relationships;
template-inclusive sync transfers referenced template definitions/revisions.
Dependency collection recognizes `context.promptTemplate.id` only in structured
prompt-draft/task payloads, not text that happens to contain JSON or arbitrary IDs.

The schema26 compensation was exercised through normal production Storage APIs
on an isolated copy of the installed e database. Backup/restore matched all
16 captured illustration tables exactly. Offline package export/apply preserved
all parsed fields, stable IDs, ordinals and 24 real image bytes; JSON object-key
reserialization means raw stored JSON strings need not be identical across sync.
This evidence is limited to the captured e data plus frozen repair code, not an
installed f runtime or native network transfer. See `illustration-acceptance.md`
for immutable failure records, repaired results and remaining native acceptance.

## Traceability and acceptance

Every result links prompt draft, final prompt, generation job and local asset.
No image auto-retry and no hidden generation in connection checks. The 33 old
Windows/Android baseline chains and the nine additional 2.5 cases have separate
execution and visual records. A valid chain is not proof of style/fact/edit-intent
quality or UI consistency. Every changed UI surface still requires installed
Windows/Android resolution/theme screenshots and visual review. Requested versus
returned dimension differences are informational by user decision; other visual
failures and pending reviews remain visible.

The f source gate passed prompt tests 14/14, HTTP tests 18/18, application
illustration tests 27/27 (including the 1000-to-3000-chapter merge fixture; final
suite 114.16 seconds), storage library tests 85/85 and Rust formatting checks.
UI tests passed 314/314 with no skips, skin tests 25/25, typecheck and the contract
gate (85 definitions, 33 HTTP operations, five bridge commands). Windows f build
completion was subsequently reported by the main agent. Installation, real
provider calls and native cross-device transfer require their own evidence. The
g GC patch initially passed storage 90/90 and application illustrations 27/27;
subsequent review found the synchronization and backup windows described above.
The final patch passed 12 controlled concurrency/failure tests, full storage
(97/97, 15.72 seconds), application illustrations (27/27, 84.71 seconds), pr23 fault
matrix (3/3), pr24 release flow (1/1), storage formatting and diff checks. The
application suite includes historical EPUB replay after deleting current assets
and reference-byte retention. Source is frozen. Windows g installation receipts
verify all six `20261024g` resources and schema26; Android g is built but not yet
installed. D05's independent f/v5 original-image review passed the lighting-only
edit intent without overturning prior visual issues. A fresh read-only g snapshot
passed production Storage backup/restore and local package export/apply: 25 real
images, one redirect, two primary portraits, one cover, one placement, and the
actual v5 draft/task budget contexts were preserved. Backup matched 16 raw tables;
sync matched all parsed values and non-JSON fields, with eight JSON-key-order-only
raw differences retained as separate evidence. This uses an isolated g-source
runner, not the installed backup UI or native transfer. Cross-device network
synchronization and the complete resolution/theme UI matrix remain unverified.

The schema27 runner also passed on a fresh read-only schema26 Windows QA snapshot:
25 actual images decoded and hashed identically in the migrated, restored and
offline-imported databases. Backup matched all 19 captured tables exactly; local
package v3/schema27 export/apply matched stable keys, non-JSON fields and parsed
JSON values. Nine raw JSON-key-order differences remain separately recorded.
The package preserves one redirect, nine asset origins and one recovery receipt;
the manual-edge table was empty, so populated manual merges remain source-test
coverage for this run. Six historical portraits retained their original library
but received an uncertain-identity receipt, with one previous primary cleared.
This is conservative evidence handling, not proof that the pictures depict the
wrong person. The original-work fingerprint is unchanged. See the schema27
round-trip report in `illustration-acceptance.md`; this does not exercise the
separate affected Android library or native Windows/Android network transfer.

Artifacts belong in ignored `.codex/acceptance-image/`; do not commit credentials,
private manuscript excerpts or generated image artifacts.
