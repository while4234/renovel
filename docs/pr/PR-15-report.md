# PR-15 report — 字数质量与两类重试

Status: completed locally; the parent pipeline owns review and the authorized push.

## Delivered

- Added the versioned `GraphemeNonWhitespaceV1` metric. It counts Unicode extended grapheme clusters, drops clusters made only from Unicode whitespace, and keeps punctuation, combining marks, and joined emoji as one character.
- Added target validation for 500–20,000, default `[T, ceil(1.2T)]` tolerance, configurable upper tolerance, signed net-delta measurement, quality status and explicit export eligibility.
- Added deterministic deficit/excess allocation that operates on the measured difference only; a quality retry never adds the original T to a previous candidate.
- Added disjoint technical-failure and quality-repair selectors. No-scene, user-skipped, policy-blocked, stale, cancelled, and duplicate attempts are excluded from automatic technical retry; too-long repair requires an explicit selection.
- Added technical retry, bounded quality repair (at most two rounds per plan/chapter), and user regeneration service paths. Each path rebuilds from the immutable original chapter and keeps prior revisions/current pointers intact when validation or model response fails.
- Added chapter quality results to publication responses, synchronized Rust/JSON/TypeScript contracts, and runtime capabilities/routes for the three retry lanes.

## Focused evidence

- Neutral golden cases cover Chinese/English text, punctuation, spaces, CRLF, combining marks, ideographic spaces, and joined emoji.
- `1000 → 1500` measures a net delta of exactly `500`; deletions produce negative deltas.
- Target boundaries `500` and `20,000`, default upper bounds, disjoint retry sets, zero-scene/policy exclusions, deficit allocation, two-round fencing, and old-candidate preservation are covered by `runtime-core` tests.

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
| `npm.cmd run test:unit` | 0 | PASS |
| `npm.cmd run test:e2e` | 1 | EXPECTED ENVIRONMENT FAILURE: the repository script uses unavailable `C:\Users\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe` |
| `$env:CARGO='C:\Users\RondleLiu\\.cargo\\bin\\cargo.exe'; $env:RENOVEL_RUST_TOOLCHAIN='stable-x86_64-pc-windows-msvc'; npm.cmd run test:e2e` | 0 | PASS |

## Data and rollback

No schema migration is needed. Quality metadata is carried in immutable PatchSet/revision history and recomputed from the source and candidate text with the metric version. A failed retry is rejected before publication; the prior current revision and all historical revisions remain available. Cancelling a plan fences only new attempts.

## Risks and follow-up

- The default E2E command remains tied to the stale `C:\Users\Hi` Cargo path on this machine; the installed Cargo override is the verified command and is documented above.
- No real provider, network, user novel, credential, mobile device, or paid API was used.
- Later workbench/export PRs should consume `QualityEvaluation` and `count_graphemes_non_whitespace` rather than introducing a second counting implementation.
