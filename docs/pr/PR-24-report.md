# PR-24 · 发行、文档与最终验收

Status: **completed locally; one scoped commit ready for parent verification**

Commit: see `git rev-parse HEAD` (the exact local hash is reported to the
parent after the one allowed commit)

## Scope and result

This pass packages the locally verifiable Windows Web/Desktop and Android
artifacts, adds deployment/operations documentation, and records the final
requirements-to-test trace. The release check writes only to the ignored
`artifacts/private/renovel-0.1.0/` directory. It does not publish, sign,
deploy, or contact a provider. No API key, credential, cookie, user novel, or
real provider request was used.

The provider-free acceptance test in
`crates/application/tests/pr24_release_flow.rs` uses the ten-chapter neutral
fixture and a deterministic in-process model. It verifies import and lossless
split, summary, source-evidence review, bounded rewrite, original-versus-
candidate comparison, selected export, byte/hash statistics, and backup /
restore with schema 12 and blob integrity checks.

## Release evidence

`npm.cmd run release:check` ran with `--strict` after the release server and
native builds and the Vite production build. Its ignored bundle contains the
following payloads (hashes are from the command output and
`SHA256SUMS.txt`):

| Payload | Bytes | SHA-256 |
| --- | ---: | --- |
| `android/renovel-arm64.apk` | 213,654,799 | `5741bdf1e01b90882d96ce3c2e6c97a02adc5e8bb5bdedf419a9325cd48b760b` |
| `web/renovel-server.exe` | 9,029,120 | `4d504b89ee9775df22f6f8a22cd646f1f9b05b9843f1ed14cbd4c3fad36c3a45` |
| `web/ui/index.html` | 514 | `66d752fbe8ce11e1ad72735c464e3468e4ca3e926fd1829981ef5d19fa68ae96` |
| `web/ui/assets/index-BITdZmjC.css` | 32,577 | `22ccf725aa8c7278b5c54ed3a1cc46af8112cafd30dbc25d26c2a6bc02fcb952` |
| `web/ui/assets/index-CHU_X-B1.js` | 255,054 | `ea6edafafc333661c38344438f42e7fd5b861780f27a3e3449ad9af08466df43` |
| `windows-desktop/renovel-native.exe` | 16,935,424 | `4cad9be3c6b7ada31f6d599e7f7c01985e8a4e8d6f85303226ff6314dcda84e6` |

The bundle also includes the placeholder Web environment and nginx examples.
`manifest.json` records source commit `204ad45039329960e65d64db51b2f30946c2d32a`,
the payload sizes, hashes, and support boundary. The source was dirty while
the uncommitted PR-24 documentation was being prepared; the parent commit is
the final source reference for review.

## Acceptance output

`npm.cmd run test:pr24-flow` passed and printed:

```text
PR24 flow: source_sha256=bfa9934fb8df6d1d1a841972c82e546e58cc213f6b28b0283c15ecbd4eaabf5a chapters=10 selected_export_delta=500 artifacts=3
```

The selected export contains one chapter, reports a net grapheme delta of
500, and every artifact has a non-zero byte length and a 64-character
SHA-256. The restored temporary storage reports schema version 12 and one
project after `verify_blob_integrity`.

## Required validation

All commands used the project-local environment after
`. .\\.codex\\toolchains\\env.ps1`:

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS, exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS, exit 0 |
| `cargo test --workspace --no-fail-fast` | PASS, all workspace, PR-23, PR-24, and doc tests |
| `npm.cmd run lint` | PASS, Rust fmt, UI lint, and contracts |
| `npm.cmd run typecheck` | PASS, exit 0 |
| `npm.cmd run test:contracts` | PASS, exit 0 |
| `npm.cmd run build` | PASS, Rust server and Vite production bundle |
| `npm.cmd run test:unit` | PASS, workspace Rust tests and 7 UI tests |
| `npm.cmd run test:e2e` | PASS, loopback Web health/auth smoke |
| `npm.cmd run test:pr23` | PASS, fixture hash, 3 export vectors, secret/license scans, p95 profile |
| `npm.cmd run test:pr24-flow` | PASS, neutral end-to-end flow above |
| `cargo build --release -p renovel-server` | PASS, Windows release server |
| `cargo build --release -p renovel-native` | PASS, Windows release executable (Cargo emitted a known PDB collision warning) |
| `npm.cmd run release:check` | PASS with `--strict`; artifact manifest and checksums generated |
| `git diff --check` | PASS |

Clean-install/start evidence: `npm.cmd ci --ignore-scripts` passed after the
first attempt was retried once a stale local Vite process released its binary
(`EPERM` on `rollup.win32-x64-msvc.node`). The install emitted an engine
warning because this runner has Node 24.15.0 while the repository declares
Node >=24.19.0; the subsequent README build and loopback E2E passed. npm audit
reports one high Vite 6.3.5 development-server advisory; the release serves
the built static UI and keeps Vite loopback-only, but dependency remediation is
still a follow-up before exposing the development server.

## Platform gate matrix

| Platform | Evidence and status | Not run / boundary |
| --- | --- | --- |
| Windows Web | Local loopback E2E, secure-router/auth/CSRF/SSRF tests, release server/UI bundle and hashes: **local evidence pass** | Public HTTPS/DNS deployment and live-provider smoke were not run |
| Windows desktop | Release native executable build plus PR-20 launch/reopen/single-instance and Windows credential-store evidence: **local evidence pass** | Tauri installer packaging and code signing were not run; executable is unsigned evidence |
| Android | PR-21 direct Gradle arm64 debug APK and emulator install/launch/relaunch/trim evidence; checksum retained: **direct artifact evidence** | Standard Tauri CLI `jniLibs` symlink is `BLOCKED_PLATFORM` on this Windows host; SAF picker, Keystore UI round-trip, neutral UI flow, and real hardware were not run |
| macOS / Linux | **DEFERRED** | No runner or first-release package evidence; never substitute Windows evidence |
| iOS | **DEFERRED** | No implementation, signing, simulator, or device evidence |

## Changed files

- `README.md`, `package.json`
- `scripts/pr24-release.mjs`
- `crates/application/tests/pr24_release_flow.rs`
- `docs/deployment/web.md`, `docs/deployment/web.env.example`,
  `docs/deployment/web.nginx.example.conf`
- `docs/operations/usage.md`, `docs/operations/migration-backup-recovery.md`
- `docs/release/README.md`, `docs/release/RELEASE_NOTES.md`,
  `docs/release/SUPPORT_MATRIX.md`
- `docs/audit/REQUIREMENTS_TRACE.md`
- `.codex/HANDOFF.md`, `GIT_NOTES.md`

No push, merge, deployment, signing, or history rewrite was performed. The
parent pipeline owns mechanical verification and any authorized delivery.
