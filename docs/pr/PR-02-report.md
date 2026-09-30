# PR-02 Report: Apple-style UI foundation

Status: `completed`
Branch: `main`
Scope: reusable visual tokens and baseline UI only. No provider, model, storage, or later business workflow was added.

## Changes

- Replaced the placeholder page with a responsive workbench shell: desktop sidebar, mobile bottom navigation, page heading, runtime status card, project empty state, settings page, and project creation modal.
- Added reusable `Button`, `Card`, `StatusBadge`, `TextField`, `SegmentedControl`, `Modal`, `Tooltip`, `EmptyState`, `LoadingState`, and `ErrorState` components under `apps/ui/src/components/ui.tsx`.
- Added centralized CSS tokens for surfaces, text, borders, accent, status colors, focus rings, radii, and shadows. Light, dark, and system themes use the same component contract.
- Added responsive breakpoints for 390-ish mobile widths, 768-ish tablet widths, and 1440-ish desktop content. Added reduced-motion and forced-colors fallbacks.
- Kept `/api/runtime` on the existing shared `RuntimeResponse` contract. Runtime loading, connected, and unavailable states are explicit and retryable.
- Added static UI baseline tests for token coverage, responsive hooks, and keyboard/label semantics.

## Validation

| Command | Result | Evidence |
| --- | --- | --- |
| `npm.cmd --prefix apps/ui run lint` | PASS | TypeScript check, exit code 0 |
| `npm.cmd --prefix apps/ui run typecheck` | PASS | TypeScript check, exit code 0 |
| `npm.cmd --prefix apps/ui run test:unit` | PASS | 4 Node tests passed, exit code 0 |
| `npm.cmd --prefix apps/ui run build` | PASS | Vite production build, exit code 0 |
| `npm.cmd run lint` | PASS | Rust fmt check, UI lint, contract check, exit code 0 |
| `npm.cmd run test:contracts` | PASS | Generated contract and contract smoke checks, exit code 0 |
| `npm.cmd run test:unit` | PASS | 6 Rust tests plus 4 UI tests passed, exit code 0 |
| `npm.cmd run build` | PASS | Rust server build and Vite production build, exit code 0 |
| `npm.cmd run test:e2e` | PASS | Loopback server health smoke test, exit code 0 |
| `node scripts/run-cargo.mjs clippy --workspace --all-targets -- -D warnings` | PASS | No warnings, exit code 0 |
| `git diff --check` | PASS | No whitespace errors |

The first unqualified workspace test attempt failed because the current PowerShell `PATH` did not include the installed MSVC Rust toolchain's `rustc.exe`; the same command passed after adding `C:\Users\Hi\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin` to `PATH`. This is an environment invocation detail, not a code failure.

## UI checks and unverified items

- Static checks cover labelled inputs, `aria-current` navigation, dialog semantics, focus-visible CSS, tooltip `role`, reduced-motion, and forced-colors hooks.
- Browser interaction checks and 390/768/1440 screenshots were not run. No Chrome, Edge, Chromium, or local Playwright Node package is available in this environment; `playwright.cmd --version` is present but cannot launch a browser here.
- Color contrast was reviewed against the centralized light/dark token pairs, but automated contrast measurement was not run. Marked `UNVERIFIED` until a browser/accessibility runner is available.
- Mobile native, Tauri bundle, Android, and iOS checks remain outside this PR and retain the platform status from PR-00/PR-01.

## Migration, rollback, and risk

- Migration: none. This PR changes only frontend source, package test wiring, and static UI tests; no persisted data or runtime DTO changed.
- Rollback: `git revert <PR-02 commit>` removes the UI components, styles, test, and report while preserving the shared runtime contract and prior host implementation.
- Risks: visual behavior has not been captured in browser screenshots; the modal currently relies on normal document focus order and does not yet implement a dedicated focus trap. Later workflow PRs must preserve the component token contract.

## Review result

`PASS` for PR-02 scope. The UI uses shared components and tokens instead of scattered one-off colors, preserves the RuntimeResponse fetch path, and includes explicit loading/error/empty states. No later provider, model, storage, or workflow code was introduced.

## Next PR

PR-03 may add the domain entities, SQLite migrations, immutable blobs, revisions, transactions, and compare-and-swap behavior. It should consume these UI primitives only through its own feature surface and keep persistence concerns out of this PR's components.
