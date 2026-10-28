# RENovel

RENovel is a shared Rust runtime with a Vite/React Web UI and a thin Tauri
host. The first-release gate covers Windows Web, Windows desktop, and Android.
macOS, Linux, and iOS remain deferred and are not represented as supported
builds.

This repository is a standalone reNovel application. Its workbench, TXT
splitter, storage, and desktop host are maintained here; external applications
and historical interface references are not runtime dependencies or development
inputs.

## Clean Windows start

Use a fresh checkout and keep all toolchains and caches under the repository:

```powershell
Set-Location D:\workspace\reNovel
. .\.codex\toolchains\env.ps1
npm.cmd ci
cargo test --workspace --no-fail-fast
npm.cmd run build
```

Start the Web host in one PowerShell window:

```powershell
. .\.codex\toolchains\env.ps1
$env:RENOVEL_DATA_DIR = "$pwd\.renovel-data"
$env:RENOVEL_BIND = "127.0.0.1:4317"
$env:RENOVEL_ALLOWED_ORIGIN = "http://127.0.0.1:5173"
cargo run --release -p renovel-server
```

Start the UI in a second window:

```powershell
Set-Location D:\workspace\reNovel
. .\.codex\toolchains\env.ps1
npm.cmd --prefix apps/ui run dev
```

Open `http://127.0.0.1:5173`. On first use, set a local management password
of at least eight characters. The password is stored as a server-side hash in
`$env:RENOVEL_DATA_DIR\web-auth.json`; provider credentials and source text do
not enter the browser's local storage.

The Vite proxy targets the loopback Rust service. For a deployed instance,
serve `apps/ui/dist` from the same exact HTTPS origin as the Rust API and put
the Rust process behind a TLS reverse proxy. See
[`docs/deployment/web.md`](docs/deployment/web.md) and the safe placeholder
configuration in [`docs/deployment/web.env.example`](docs/deployment/web.env.example).

To build and launch the Windows desktop app, use the Tauri release command so
the Vite UI is embedded in the executable:

```powershell
Set-Location D:\workspace\reNovel
. .\.codex\toolchains\env.ps1
npm.cmd run build:desktop
Start-Process .\target\release\renovel-native.exe
```

The portable executable is `target/release/renovel-native.exe`; it does not
need a Web server or a separate `127.0.0.1:5173` process. Distribution uses
`npm.cmd run build:desktop:installer`, which creates a per-user NSIS installer
and its updater signature. Retain the existing updater signing key.

## In-app updates

Windows x64 and Android arm64 check public releases from **设置 → 应用更新**.
Choose Gitee (mainland China), GitHub, or automatic selection with Gitee first.
Users install version 0.2.0 manually once, then download future versions inside
the app. Windows installs and restarts; Android opens the system installer for
confirmation. Existing books, settings and installed voice models are retained.
Update packages are lightweight and exclude voice model weights.

See [the updater implementation and release workflow](docs/app-updates.md) for
version preparation, serial native builds, acceptance and publication commands.

## Neutral acceptance flow

The provider-free release flow uses
`docs/rebuild-plan/fixtures/novel-10-chapters.txt` and a mock model. It covers
import, lossless split, summary, source-evidence review, bounded rewrite,
original-versus-candidate comparison, selected export, SHA-256/byte statistics,
and backup/restore:

```powershell
. .\.codex\toolchains\env.ps1
npm.cmd run test:pr24-flow
```

The test prints the neutral source hash, chapter count, selected export delta,
and artifact count. It uses temporary directories and never reads a user novel
or a provider key. The UI's six-step wizard and workbench use the same Rust
services; the test is the deterministic clean-environment acceptance gate.

## Checks and release evidence

Run the repository gates with the project-local environment:

```powershell
. .\.codex\toolchains\env.ps1
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
npm.cmd run lint
npm.cmd run typecheck
npm.cmd run test:contracts
npm.cmd run build
npm.cmd run test:unit
npm.cmd run test:e2e
npm.cmd run test:pr23
npm.cmd run test:pr24-flow
```

Create a local, ignored release evidence bundle and SHA-256 manifest after the
release builds exist:

```powershell
. .\.codex\toolchains\env.ps1
npm.cmd run build
npm.cmd run build:desktop
npm.cmd run build:rust
npm.cmd run release:check
```

The bundle is written to `artifacts/private/renovel-<version>/` and contains the
Windows Web server/UI, Windows desktop executable, and the available Android
arm64 APK. It is intentionally ignored by Git. The command records the exact
source commit, file sizes, and SHA-256 values without publishing or signing
anything. See [`docs/release/README.md`](docs/release/README.md) for artifact
handling and [`docs/pr/PR-24-report.md`](docs/pr/PR-24-report.md) for this
checkout's evidence.

## Data, migration, and recovery

The Web data directory contains `renovel.db`, `blobs/`, and `web-auth.json`.
Stop the service before copying them, retain all three together, and verify
hashes after restore. Storage schema migrations are additive through schema
version 12; a binary that sees a newer schema stops with an unsupported-version
error rather than attempting an unsafe downgrade. The complete procedure is in
[`docs/operations/migration-backup-recovery.md`](docs/operations/migration-backup-recovery.md).
