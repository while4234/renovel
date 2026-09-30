# PR-04 report: provider adapters, model discovery, and secret references

## Status

`completed` locally. One scoped commit will be created on `main`; this child
does not push. The repository's existing GitHub CI/platform issues remain
outside this PR.

## Implemented

- Added `renovel-providers` as a host-independent Rust crate.
- Added separate OpenAI Chat Completions, OpenAI Responses, and Anthropic
  Messages request builders. Each dialect has its own headers, route, system
  field, token field, reasoning field, response parsing, and usage mapping.
- Added unified `ProviderRequest`, `UnifiedResponse`, usage, model, and
  provider error types. HTTP status errors are reduced to safe status summaries
  and never include response bodies.
- Added request deadlines and `CancellationToken` cancellation. Timeout,
  cancellation, transport, decoding, 401, 403, 429/Retry-After, and 5xx
  failures have distinct outcomes.
- Added base URL normalization and route previews. Root URLs, existing `/v1`,
  custom prefixes, trailing slashes, explicit route overrides, credentials,
  query/fragment targets, plain HTTP policy, and dot-segment routes are handled
  explicitly.
- Added paged model discovery for OpenAI-style and Anthropic-style responses,
  cursor loop protection, duplicate removal, capabilities preservation, and
  manual-ID fallback when list discovery fails.
- Added `SecretStore` and zeroizing, non-serializable `SecretValue`. The
  current `PlatformSecretStore` is process-scoped and fail-closed: no plaintext
  file/database/local-storage fallback exists. Native OS keychain/Keystore
  persistence is intentionally left to the platform PRs.
- Added revisioned compare-and-swap CRUD through
  `InMemoryProviderRepository`, which stores credential references rather than
  credential values.

## Tests and commands

All commands ran in `D:\renovel` with the stable MSVC Rust toolchain selected by
`scripts/run-cargo.mjs`.

| Command | Result |
| --- | --- |
| `node scripts/run-cargo.mjs fmt --all -- --check` | PASS |
| `node scripts/run-cargo.mjs test -p renovel-providers --no-fail-fast` | PASS; 6 tests |
| `node scripts/run-cargo.mjs clippy -p renovel-providers --all-targets -- -D warnings` | PASS |
| `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | PASS |
| `node scripts/run-cargo.mjs test --workspace --exclude renovel-native --no-fail-fast` | PASS; provider plus existing domain/storage/server/contracts tests |
| `npm.cmd run lint` | PASS |
| `npm.cmd run build` | PASS; server and Vite production build |
| `npm.cmd --prefix apps/ui run test:unit` | PASS; 4 UI tests |
| `npm.cmd run test:e2e` | PASS; existing loopback smoke test |
| `npm.cmd run test:unit` | BLOCKED; Tauri `embed-resource` could not discover `rustc.exe` while building `renovel-native` |
| `node scripts/run-cargo.mjs test --workspace --no-fail-fast` | BLOCKED by the same native build-helper issue |

Provider tests cover:

- exact authentication headers and route/body fields for all three dialects;
- system prompts, token fields, reasoning fields, response text, finish reason,
  and usage parsing;
- model pagination, duplicate IDs, cursor loop detection, and manual fallback;
- 401, 403, 429 with Retry-After, 503, timeout, and cancellation;
- base URL `/v1` normalization, custom prefixes, unsafe URL rejection, and
  route preview;
- compare-and-swap provider CRUD and revision conflicts;
- redacted secret debug output and no secret response body propagation.

## Migration, rollback, and recovery

- No existing SQLite schema was changed. Provider CRUD is behind a repository
  trait, so a future storage adapter can add a numbered migration without
  changing the protocol client.
- Existing provider configuration revisions remain caller-owned; updates use an
  expected revision and return a conflict instead of overwriting newer data.
- No credential is copied into `ProviderConfig`, serialized DTOs, errors, model
  results, or logs. If the secret store fails, requests fail closed.
- Rollback is the scoped Git commit; no data migration or destructive rollback
  action was run.

## Unverified / risks

- No paid/live OpenAI or Anthropic API request was made; all network tests use a
  local Axum mock server.
- The current process-scoped platform secret implementation does not survive a
  restart. OS Credential Manager, iOS Keychain, and Android Keystore adapters
  remain unverified and are deferred to PR-20 through PR-22.
- Native Tauri workspace tests remain blocked until the Tauri build helper can
  locate `rustc.exe`; server/UI/provider checks pass independently.
- Streaming event parsing and capability-registry validation belong to later
  PRs; this PR handles non-streaming JSON completions and model listing.

## Review result

Scoped review found no unresolved compile, lint, protocol-shape, URL-policy, or
secret-leak issues in the changed crate. The adapter boundary does not depend on
Tauri, Axum application state, SQLite, or UI code.

## Next PR

PR-05 can add versioned capability profiles and parameter validation on top of
the explicit protocol/model snapshots. It must preserve the dialect boundary,
manual model fallback, and credential-reference-only configuration.
