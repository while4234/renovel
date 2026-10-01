# PR-19 · Web 实际部署与远端任务

Status: **completed locally; ready for parent mechanical verification**

Commit: see `git rev-parse HEAD` (the final hash is reported to the parent pipeline)

## Scope delivered

- Production `secure_router`/`serve_secure` wiring for the Axum Web host. The default `main` process opens persistent SQLite/blob storage, recovers durable workers, loads the single-user credential record, and binds loopback unless `RENOVEL_ALLOW_REMOTE_BIND=true` is explicitly set.
- Single-user initialization and login/session endpoints. Passwords are hashed with Argon2id; the persistent file contains only the PHC hash and metadata. Sessions use an HttpOnly cookie (or an explicit bearer token for native/remote clients), expire after 14 days, and issue a per-session CSRF token.
- Exact-origin enforcement, same-origin CORS headers, CSRF checks for every authenticated mutation, security headers, and protected project/upload/run/SSE/download routes. Health and bootstrap/login status remain intentionally public.
- Durable run-event SSE at `/api/runs/{run_id}/events/stream` (with `/sse` alias). The stream replays after `afterSeq`, reads durable events, emits terminal close events, and does not own the worker lifecycle, so closing a browser leaves the server run alive.
- Immutable export snapshot browser downloads at `/api/exports/{snapshot_id}/files/{filename}`. The server re-renders the persisted snapshot and validates the requested filename before returning an attachment; unauthenticated downloads are rejected.
- Administrator-owned SSRF destination policy in `runtime-core`: HTTPS only, no embedded credentials, exact host allow-list, IPv4/IPv6/private/link-local/metadata/multicast/reserved rejection, DNS answer checks, and redirect revalidation. The browser cannot widen the allow-list or enable private destinations.
- Browser authentication gate and credentialed/CSRF-aware requests in the UI, including upload and workbench calls.
- Reproducible deployment, reverse-proxy, data-location, worker-recovery, and rollback instructions in `docs/deployment/web.md`. `.renovel-data/` is ignored so local data cannot be staged accidentally.

## Security and lifecycle evidence

The focused server test covers initialization, login, session cookie, authenticated runtime access, same-origin enforcement, missing-CSRF rejection, and unauthorized SSE/download rejection. `runtime-core` tests cover insecure/private destinations, IPv6 literals/allow-listing, DNS failures, and redirect scheme revalidation. Existing storage/runtime tests cover append-only run events, idempotent workers, lease fencing, restart recovery, and replay.

Provider credentials remain server-side references. No credential, token, cookie, paid API call, external generation request, or user novel was used.

## Validation

All commands below were run on this Windows checkout with the installed toolchain (`C:\\Users\\RondleLiu\\.cargo\\bin\\cargo.exe`, `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc`) where noted.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` with the installed toolchain | PASS, exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` with the installed toolchain | PASS, exit 0 |
| `cargo test --workspace --no-fail-fast` with the installed toolchain | PASS, all workspace tests and doc tests |
| `cargo test -p renovel-server --no-fail-fast` with the installed toolchain | PASS, 13 tests |
| `npm.cmd run lint` with the installed toolchain override | PASS |
| `npm.cmd run typecheck` | PASS |
| `npm.cmd run test:contracts` | PASS |
| `npm.cmd run build` with the installed toolchain override | PASS, Rust server and Vite production build |
| `npm.cmd run test:unit` with the installed toolchain override | PASS, Rust workspace and 7 UI tests |
| `npm.cmd run test:e2e` with the installed toolchain override | PASS, loopback health smoke |
| `git diff --check` | PASS |

The unconfigured `cargo fmt` invocation selected an incomplete `1.97.1` toolchain on this machine, and the unconfigured `npm.cmd run test:e2e` script attempted the repository's unavailable `C:\\Users\\Hi` Cargo path. Both environment issues were recorded; the installed Cargo/toolchain override passed the same required checks.

## Changed files

- `.gitignore`
- `Cargo.toml`, `Cargo.lock`
- `apps/server/Cargo.toml`, `apps/server/src/auth.rs`, `apps/server/src/lib.rs`, `apps/server/src/main.rs`
- `apps/ui/src/App.tsx`, `apps/ui/src/styles.css`, `apps/ui/src/workbench.tsx`
- `crates/application/Cargo.toml`, `crates/application/src/lib.rs`, `crates/application/src/remote.rs`
- `docs/deployment/web.md`
- `docs/pr/PR-19-report.md`
- `.codex/HANDOFF.md`, `GIT_NOTES.md`

## Rollback and remaining limits

Stop new requests and retain the database/blob data directory before rolling back the binary. Check schema compatibility before restoring the previous version; the persistent worker and export data must remain mounted together.

The repository does not perform a real external provider or public TLS deployment smoke in this environment. The current native Tauri shell remains the existing local thin-host scaffold; PR-19's remote Web API is available to any authenticated HTTP client, while deeper native lifecycle and platform packaging work belongs to PR-20 and later.
