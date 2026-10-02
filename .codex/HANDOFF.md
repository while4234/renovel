# Project Handoff

Last updated: 2026-10-02 19:30 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: in_progress

## Current Goal

Finish the FleshOut-compatible desktop and Android workflow, including explicit Anthropic Messages model support. Keep the project snapshot protocol and prompt-channel mapping source-bound and deterministic.

## Current Position

Anthropic support is implemented across the provider adapter, server model configuration, browser bridge, and recovered model-management bundle. Anthropic requests use the top-level `system` field for the template/common/category rules and a user message for chapter, summary, scene, window, and JSON-output context. No live Anthropic request or Windows UI workflow was run in this pass because the user asked to test it personally.

## Recent Actions

- Added Anthropic Messages authentication, `/v1/messages` routing, request validation, thinking-budget validation, response parsing, and model discovery fallback.
- Bound summary and rewrite clients to immutable project model configuration snapshots; protocol and endpoint changes after project creation cannot silently alter an existing run.
- Fixed model edit preservation when the provider is unchanged, and made bridge connection/list requests select a unique saved model by id, protocol, and normalized base URL.
- Exposed saved temperature/max-token values in the model DTO and refreshed the recovered bundle cache version; the static model page requires an endpoint for Anthropic.
- Added the generated Android bridge build directory to `.gitignore`.

## Changed / Relevant Files

- `crates/providers/src/lib.rs`: Anthropic wire adapter, headers, URL route, validation, parsing, and tests.
- `apps/server/src/lib.rs`: protocol-aware model persistence, snapshot client construction, and DTO fields.
- `apps/ui/src/fleshout-bridge.ts`: protocol normalization, model matching, and saved configuration mapping.
- `apps/ui/public/fleshout/assets/ModelManagement-CGJkAAxC.js`: recovered model page Anthropic option and endpoint validation.
- `apps/ui/public/fleshout/index.html`, `apps/ui/src/recovered-frontend.tsx`: cache-busting version updates.
- `apps/ui/public/fleshout/FRONTEND-MANIFEST.json`: updated hash/size for the postprocessed model bundle.

## Validation

- `cargo fmt --all -- --check` and `git diff --check` -> pass.
- `npm.cmd --prefix apps/ui run build` -> pass.
- `npm.cmd --prefix apps/ui run test:unit` -> 10 passed.
- `npm.cmd run test:contracts` -> pass.
- `cargo test -p renovel-providers` -> 6 passed.
- `cargo test -p renovel-server` -> 15 tests plus auth test passed.
- `cargo test -p runtime-core` -> 69 unit tests, 3 fault-matrix tests, and 1 release-flow test passed.
- `cargo clippy -p renovel-providers -p renovel-server --all-targets -- -D warnings` -> pass.
- `npm.cmd run build:desktop` -> pass; executable at `target/release/renovel-native.exe`.
- Direct Gradle `:app:assembleArm64Debug --rerun-tasks -x :app:rustBuildArm64Debug` -> pass.
- Live provider calls, Windows UI acceptance, and export were intentionally not run in this pass.

## Blockers / Risks

- Anthropic endpoint credentials, model availability, and provider-specific model limits still require the user's live test.
- The current adapter uses a single user message and top-level system string; future streaming or adaptive-thinking support would need a separate protocol change.
- Full upload→split→summary→scene→rewrite→export UI evidence remains from the earlier acceptance history and was not re-run after this protocol-only change.

## Next Steps

1. User tests adding/editing an Anthropic model, connection test, model discovery, summary, scene identification, rewrite, and export.
2. If the endpoint returns a protocol-specific validation error, capture only the redacted error category and adjust the adapter without exposing credentials or novel text.
3. Re-run the real Windows UI flow after any follow-up code change.

## Notes For Next Session

- Dot-source `.codex/toolchains/env.ps1` before Cargo or Android commands.
- Use `@oai/sky` for native Windows UI; refresh the target window state before every action.
- Never print or stage local model configuration, API keys, cookies, raw prompts, or novel text.
