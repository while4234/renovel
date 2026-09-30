# PR-10 report — 持久任务与停止/恢复引擎

Status: completed. Scoped local commit is created below; no push, merge, deployment, or history rewrite was performed.

## 实现

- Added additive SQLite migrations 6 and 7. Runs persist status, generation, immutable snapshot ID/hash/JSON, idempotency key, stop flag and revision. Jobs persist ordered position, status, input hash, provider scope, retry time and revision. Attempts persist lease owner/token/expiry, retry metadata and terminal/fenced state.
- Added a database project active-run lock acquired in the same immediate transaction as run creation. Duplicate idempotency keys return the original run; another key is rejected until stop/cancel/completion releases the lock.
- Added immediate transactions for scheduler writes, global and provider concurrency/RPM limits, exponential retry capped at three attempts, lease heartbeat/expiry fencing, cancellation fencing, ordered event sequence/replay, unique publication keys and result blob publication.
- Bound supported starts to the immutable PR-09 project snapshot and a SHA-256 snapshot hash. Source and split revision mutations now check the project lock in their write transactions; project rename already uses the same lock/CAS path.
- Added shared automatic mock-worker lifecycle. Web start attaches a cancellable worker, continue respawns it, stop/cancel signal it, and RuntimeService.with_storage recovers interrupted runs and resumes workers. Delay and retry backoff sleep in cancellable short intervals.
- Added native/Web shared runtime capability parity and Rust/JSON-schema/generated-TypeScript pipeline DTOs. Existing Web routes cover start/query/stop/cancel/continue/mock-worker/events.

## Acceptance evidence

The focused tests cover:

- duplicate start and parallel duplicate HTTP requests returning one run, while a second idempotency key receives a conflict;
- reopen-after-drop restart recovery, interrupted lease fencing, and continuation;
- stop-time source/split mutation rejection, project rename rejection, cancellation fencing and late publication rejection;
- an actually expired lease fenced before late publication;
- global/provider in-flight limits, ordered job positions, immutable snapshot binding/hash, bounded exponential retries, idempotent publication, and ordered event replay after a cursor reconnect;
- automatic retry/backoff completion and cancellation during backoff, plus no result after stopping a delayed task.

All fixtures use neutral mock tasks; no real provider/API call was made.

## Validation commands

| Command | Exit | Result |
| --- | ---: | --- |
| node scripts/run-cargo.mjs fmt --all -- --check | 0 | pass |
| git diff --check | 0 | pass |
| node scripts/run-cargo.mjs check --workspace | 0 | pass |
| node scripts/run-cargo.mjs test --workspace --no-fail-fast | 0 | pass; 23 storage, 8 server, 11 application tests plus remaining workspace tests |
| npm.cmd run lint | 0 | pass |
| npm.cmd run typecheck | 0 | pass |
| npm.cmd run test:contracts | 0 | pass |
| npm.cmd run build | 0 | pass |
| npm.cmd run test:unit | 0 | pass |
| $env:CARGO='C:\Users\RondleLiu\.cargo\bin\cargo.exe'; npm.cmd run test:e2e | 0 | pass; Web health smoke |
| rustup component add clippy --toolchain stable-x86_64-pc-windows-msvc | 0 | clippy component installed |
| node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings | 1 | blocked by nine pre-existing PR-07/08 crates/text warnings; no PR-10 warning was reported before cargo stopped |
| node scripts/run-cargo.mjs clippy -p renovel-storage -p runtime-core -p renovel-server -p runtime-contracts --all-targets -- -D warnings | 1 | same dependency crates/text warnings |
| default npm.cmd run test:e2e | 1 | script hardcodes unavailable C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe; the configured Cargo override above passes |

## Migration, rollback and residual risk

Migrations are additive; migration 7 adds snapshot binding/hash, ordered positions and indexes. To roll back behavior, stop workers and mark active runs interrupted before restoring a compatible schema; successful result rows and blobs remain durable.

The required workspace clippy command remains red because the existing crates/text code violates the installed clippy version’s nine warnings. Fixing those unrelated PR-07/08 warnings was intentionally outside PR-10 scope. The configured Cargo-path override is required for the repository E2E script on this machine.

## Changed files

- .codex/HANDOFF.md
- GIT_NOTES.md
- apps/server/src/lib.rs
- contracts/runtime.schema.json
- crates/application/src/lib.rs
- crates/application/src/pipeline.rs
- crates/contracts/src/lib.rs
- crates/domain/src/lib.rs
- crates/storage/src/lib.rs
- docs/pr/PR-10-report.md
- packages/contracts/src/runtime.ts
- scripts/generate-contracts.mjs
