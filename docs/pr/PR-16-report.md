# PR-16 report — 完整工作台与差异审阅

Status: completed locally; the parent pipeline owns scoped review and the authorized push.

## Delivered

- Added a source-bound five-stage long-text workbench: summary, review, rewrite, retry, and compare. The project workspace endpoint now returns the immutable source/split revision metadata, chapter byte boundaries and hashes, summary state, approved scene set, current rewrite pointer, and append-only rewrite history.
- Added a virtual chapter tree with status/task filters (`all`, `needs-review`, `running`, `failed`, `changed`). Rendering is fixed-row and viewport based, so a 10,000-chapter list only mounts the visible slice while preserving listbox/option keyboard semantics and selected chapter state.
- Added persisted summary controls and explicit loading, empty, error, stopping, and retry states. Review requests are scoped to the selected chapter; changing chapters clears evidence decisions and anchor edits, and rewrite plans filter the approved scene set to that chapter before calling the source-bound planner.
- Added review fields for category, paragraph anchors, and start/end quotes so missing evidence can be corrected in the workbench. The plan and publication flow use the existing Rust source/hash/range fences; diff visibility never grants scene authorization.
- Added original/rewritten split diff with changed-only filtering, previous/next changed navigation, labels for equal/changed/added/removed rows, desktop two-column layout, mobile inline rows, and a fixed-slice virtual renderer for large diffs. Version stats show original/current counts, signed net delta, target, source revision, and split revision. Historical revisions compare against the same immutable current source chapter.
- Added focused UI checks and a server workspace route test. CSS covers light/dark tokens, 390/768/1440-equivalent responsive branches, reduced motion, focus/forced-colors behavior, text wrapping, and reader-friendly labels.

## Focused evidence

- `apps/ui/test/workbench.test.mjs` covers the five stages, virtual viewport/first-visible calculation, both retry endpoints, changed-only/jump controls, source-bound wording, historical revisions, listbox/option selection semantics, responsive breakpoints, reduced motion, quote-anchor editing, stopping state, and the absence of timer-based progress.
- `workspace_route_returns_source_bound_chapters_and_revision_metadata` verifies the server payload binds chapters to source/split revisions and returns current rewrite pointers without duplicating the entire source blob. The full text needed by the selected chapter remains source-bound in the split node payload.
- Equivalent responsive/accessibility smoke uses the built UI source and CSS at the 390px mobile branch, 768px tablet branch, and 1440px default desktop branch; light/dark tokens, focus, forced colors, keyboard roles, reader status announcements, and reduced-motion rules are covered by the existing baseline plus workbench unit checks. No user novel, provider credential, paid API, or real network generation was used.

## Validation

| Command | Exit | Result |
| --- | ---: | --- |
| `node scripts/run-cargo.mjs fmt --all -- --check` | 0 | PASS |
| `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | 0 | PASS |
| `node scripts/run-cargo.mjs test --workspace --no-fail-fast` | 0 | PASS |
| `npm.cmd run lint` | 0 | PASS |
| `npm.cmd run typecheck` | 0 | PASS |
| `npm.cmd run test:contracts` | 0 | PASS |
| `npm.cmd run build` | 0 | PASS |
| `npm.cmd --prefix apps/ui run test:unit` | 0 | PASS (7 tests) |
| `npm.cmd run test:e2e` | 1 | EXPECTED ENVIRONMENT FAILURE: repository script resolves unavailable `C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe` |
| `$env:CARGO='C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe'; $env:RENOVEL_RUST_TOOLCHAIN='stable-x86_64-pc-windows-msvc'; npm.cmd run test:e2e` | 0 | PASS |
| `git diff --check` | 0 | PASS |

## Data and rollback

No schema migration is needed. The workspace is a read model over existing immutable source, split, summary, approved-scene, and rewrite revision rows. A view rollback leaves tasks and candidates untouched; historical rewrite pointers remain available for comparison or explicit restore through the existing storage path.

## Risks and follow-up

- The default E2E command remains tied to the stale `C:\Users\Hi` Cargo path on this machine; the installed Cargo override above is the verified command.
- Diff rows use a bounded estimated row height for virtual positioning; wrapped text is constrained by the responsive cell layout so rendering stays bounded for large documents. A later polish pass can add measured row heights if product copy requires unrestricted multi-line rows.
- No real provider, browser device, network, user novel, credential, or paid API was used. The parent pipeline should review the scoped diff and perform the authorized non-force push; PR-17 remains out of scope.
