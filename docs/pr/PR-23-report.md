# PR-23 · 故障注入、性能与安全回归

Status: **completed locally; scoped commit ready for parent mechanical verification**

Commit: see `git rev-parse HEAD` (the exact local hash is returned to the parent pipeline)

## Scope and result

This pass adds a provider-free, neutral regression gate for the first-release
platforms: Windows Web, Windows desktop, and Android. It does not change any
quality or retry threshold. The ten-chapter fixture, byte-boundary patch
vector, export arithmetic vectors, durable mock queue, and existing migration
history are exercised together. No real provider, credential, user novel, or
paid network request was used.

The Rust fault matrix (`crates/application/tests/pr23_fault_matrix.rs`) proves:

- the neutral ten-chapter fixture stays ordered and lossless after splitting;
- a retryable mock network/provider failure eventually publishes exactly one
  result per chapter;
- a delayed response fenced by stop remains unpublished and cannot become
  `completed`;
- a duplicate/late worker invocation cannot create a second result;
- backup/restore keeps schema version 12, referenced blobs, and all ten
  results; and
- selected/full export arithmetic keeps the same-scope baseline.

The `npm run test:pr23` gate (`scripts/pr23-regression.mjs`) validates the
fixture hashes and UTF-8 window boundaries, checks all tracked files for
private-key/provider-key patterns, validates Cargo and npm license metadata
and the resolved npm tree, then emits a repeatable profile. It intentionally
reports p95 rather than inventing a pass threshold.

## Acceptance traceability

The existing PR-00–PR-22 reports remain the evidence for B–N, Q, S, R, U, C,
E, W, and N acceptance rows. This PR adds the regression cross-check for the
invariants those rows depend on and closes the two PR-23 rows:

| ID | Evidence | Result |
| --- | --- | --- |
| Z01 | `npm.cmd run test:pr23`; Rust auth/provider/storage/native secret tests; `cargo metadata --locked`; `npm ls --json --all --omit=optional` | PASS: no tracked secret material or user content, all Cargo/npm packages carry license metadata, and credential references remain non-secret |
| Z02 | `npm.cmd run test:pr23` profile; Windows Web E2E; Windows native check; Android emulator install/launch/relaunch/trim-memory timings | PASS: measurements recorded below; no threshold was changed |

Z03 remains a PR-24 release-artifact and recovery gate. The PR-22 scope
matrix is preserved: macOS, Linux, and iOS are `deferred`, not failed or
passed by substitution.

## Required validation

All commands were run on Windows after dot-sourcing
`.codex/toolchains/env.ps1`; dependency and build caches remained under
`D:\workspace\reNovel\.codex\toolchains`.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS, exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS, exit 0 |
| `cargo test --workspace --no-fail-fast` | PASS, all workspace tests, 3 PR-23 integration tests, and doc tests |
| `npm.cmd run lint` | PASS, exit 0 |
| `npm.cmd run typecheck` | PASS, exit 0 |
| `npm.cmd run test:contracts` | PASS, exit 0 |
| `npm.cmd run build` | PASS, Rust server and Vite production bundle |
| `npm.cmd run test:unit` | PASS, workspace Rust tests and 7 UI tests |
| `npm.cmd run test:e2e` | PASS, loopback health smoke using Cargo from project-local PATH |
| `npm.cmd run test:pr23` | PASS: 10 chapters, 3 export vectors, 173 tracked files scanned, 559 Cargo packages, 133 npm packages, secret/license scans PASS; neutral-fixture SHA-256 p95 `0.081 ms` for 15 samples |
| `git diff --check` | PASS |

## Platform evidence and performance profile

Each release-gate platform is recorded separately. Timings are observations on
this checkout, not acceptance thresholds.

| Platform | Evidence | Profile / status |
| --- | --- | --- |
| Windows Web | `npm.cmd run test:e2e` after the Cargo-path fix; existing PR-19 secure-router/auth/CSRF/SSRF tests; shared workspace Rust/UI tests | Loopback E2E wall time `1.186 s`; PASS for the available local smoke. Public TLS deployment and live provider smoke remain NOT RUN. |
| Windows desktop | `cargo check -p renovel-native --all-targets`; existing PR-20 launch/reopen/single-instance/credential evidence | Native check wall time `22.688 s`; PASS for compile regression. Installer packaging/signing is NOT RUN and is reserved for PR-24. |
| Android | Existing PR-21 arm64 debug APK (`213,654,799` bytes), installed on `sdk_gphone64_x86_64` emulator (`emulator-5554`); `MainActivity` resumed after install and force-stop/relaunch; fresh-process `RUNNING_LOW` trim command returned 0 with a live PID | Install `2.930 s`, launch `0.972 s`, relaunch `0.942 s`; PASS for emulator package/lifecycle smoke. SAF picker, Keystore round-trip, and neutral novel UI flow were NOT RUN. Standard `npx.cmd tauri android build --debug --target aarch64` remains `BLOCKED_PLATFORM` at Windows jniLibs symlink creation, as recorded by PR-21. |

macOS/Linux/iOS builds, signing, and device checks are **deferred** under the
PR-22 first-release decision and are not represented as pass evidence.

## Fault, migration, and recovery boundaries

The new test keeps the failure samples in source control and uses temporary
storage only. Existing storage tests continue to cover migration reopening,
failed blob publication, lease expiry, restart recovery, and backup integrity.
The migration chain remains additive through schema version 12; rollback uses
the retained database/blob backup and historical result pointers. No database
or threshold was rewritten to make a test pass.

The required UI-driven Android SAF/Keystore flow, real hardware, public Web
deployment, installer/signing, and authorized live-provider smoke were not
available in this validation pass. They are explicit follow-up evidence, not
implicit passes.

## Changed files

- `crates/application/tests/pr23_fault_matrix.rs`
- `scripts/pr23-regression.mjs`
- `scripts/e2e.mjs`, `scripts/run-cargo.mjs` (remove machine-specific Cargo fallbacks)
- `package.json`, `apps/ui/package.json`, `packages/contracts/package.json` (MIT license metadata and `test:pr23` script)
- `docs/audit/REQUIREMENTS_TRACE.md`
- `docs/pr/PR-23-report.md`
- `.codex/HANDOFF.md`, `GIT_NOTES.md`

No push, merge, deployment, history rewrite, or external write was performed.
