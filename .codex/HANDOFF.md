# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: ready_for_review

## Current Goal

Fix the GitHub Actions `CI / validate` failure that occurs after pushes to
`main`, so the repository's cross-platform Rust and Node validation can run on
the GitHub-hosted Linux runner.

## Current Position

The failure was traced to the Ubuntu job compiling the Tauri native workspace
crate without its WebKitGTK/GTK/glib development packages. The workflow now
installs those packages on a pinned `ubuntu-24.04` runner and uses current
Node 24-compatible checkout/setup actions. Local validation passes; the remote
workflow still needs one post-push run for confirmation.

## Recent Actions

- Inspected the CI workflow and repository history; prior PR reports recorded
  the same missing `glib-2.0` dependency failure.
- Updated `.github/workflows/ci.yml` with Tauri Linux packages, `ubuntu-24.04`,
  `actions/checkout@v7`, and `actions/setup-node@v7`.
- Parsed the workflow YAML, checked required dependency entries, and ran
  `git diff --check` successfully.
- Ran the CI command sequence locally: lint, typecheck, contracts, workspace
  unit tests, and build all passed.
- Recreated npm dependencies with `npm ci --ignore-scripts` using the project
  local cache and temp directories under `.codex/toolchains`.

## Changed / Relevant Files

- `.github/workflows/ci.yml`: GitHub Actions runner, action versions, and Linux
  system dependencies.
- `.codex/toolchains/env.ps1`: project-local cache/toolchain routing used for
  local validation.
- `package.json`, `.nvmrc`: Node/npm versions consumed by CI and local checks.

## Validation

- `python -c "import yaml; ..."` -> PASS; workflow YAML parses.
- Workflow dependency assertions -> PASS.
- `npm.cmd run lint`, `typecheck`, `test:contracts`, `test:unit`, `build` -> PASS.
- `npm.cmd ci --ignore-scripts` -> PASS; npm cache and temp paths resolved under
  `D:\workspace\reNovel\.codex\toolchains`.
- `git diff --check` -> PASS.

## Blockers / Risks

- `gh` CLI has no valid login session and an invalid `GITHUB_TOKEN` is present;
  Git authentication remains configured through Git Credential Manager.
- GitHub-hosted `apt` packages are installed on the ephemeral Ubuntu runner,
  not vendored into the Windows checkout.

## Next Steps

1. Commit the workflow and required repository notes.
2. Push the commit to `origin/main` and confirm the new CI run.
3. If the remote log reports another platform-specific package, add it to the
   same Linux dependency step and rerun the local workflow checks.

## Notes For Next Session

- Dot-source `D:\workspace\reNovel\.codex\toolchains\env.ps1` before Rust,
  Android, or npm commands so caches and toolchains stay under the project.
- Do not stage `node_modules`, `target`, artifacts, credentials, or user novel
  content.
