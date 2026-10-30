# Project Handoff

Last updated: 2026-10-30 Asia/Shanghai
Project root: repository checkout
Branch: codex/web-parity-publish
Status: Web deployed and local acceptance passed; exact publication CI pending.

## Current Goal
Bring authenticated Web into parity with desktop/Android for common features, fix the reported TXT import, model configuration and Web settings issues, and enforce future three-platform audits in AGENTS.md.

## Current Position
- Web source committed locally as 52f4825; equivalent publishable source is 407a303 on an isolated branch rooted at origin/main. The prior local-only maintenance commit 0f0c58a must remain unpushed.
- Windows/Android production packages remain 1.0.4, with no new native builds or package publication in this Web-only task. Existing native release records remain in GIT_NOTES.md.
- Web UI/server deployed. The final UI refresh did not restart the API or invalidate users' sessions. HTTPS login and HTTP 308 redirect passed; origin/CSRF checks remain enforced.
- The user confirmed successful configuration import and explicitly forbade repeating it. Agent performed zero imports. Do not re-import the supplied package or reset model/default data.

## Recent Actions
- Web TXT wizard automatically previews, displays errors, coalesces upload/preview requests and transfers metadata instead of repeatedly sending all source text. Confirm resolves validated boundaries against immutable source bytes.
- Web model/prompt pages expose encrypted configuration import/export with shared v3 format, legacy imports and remapped default bindings.
- Standalone server persists model keys through the host OS credential store; session expiry preserves the mounted workbench and unsaved fields for re-login.
- Web settings omit native version/update controls. Web layout follows sidebar transitions, and settings deep links use a valid workbench route.
- AGENTS.md and docs/release/web-parity-2026-10-30.md record three-surface parity and native-only exceptions.

## Changed / Relevant Files
- apps/server/src/{config_bundle,split_transfer,web_credentials}.rs: encrypted export, compact split transport and OS credentials.
- apps/ui/src/{App,workbench-bridge,workbench-entry}.* and public/workbench/: Web auth/import/settings adapters.
- apps/ui/test/web-parity-ui.test.mjs, web-txt-import.test.mjs and desktop-bundle.test.mjs: browser/contract/native compatibility regressions.
- docs/deployment/web.md, docs/release/SUPPORT_MATRIX.md, AGENTS.md: deployment and parity requirements.

## Validation
- Final npm.cmd run check:ci passed: UI357 passed/133 optional skips, skin26 passed; Rust counts and exact CI completion are retained in the ignored final receipt.
- Explicit Chrome Web regression and skin tests:13 passed/0 skipped; screenshots cover11 desktop/mobile/keyboard-height viewport sizes. These are browser checks, not native Android acceptance.
- Actual authenticated public Web: original UTF-16LE novel automatically recognized457 chapters; next-step info457 chapters/about1.458million characters. Installed desktop baseline also457; shared parser unchanged.
- OS credential-store fixture write/reopen/delete passed. Server encrypted export/authentication and native/Web format/default-binding tests passed.
- User independently confirmed phone login and real configuration import. Production credential restart after that import was not performed; no duplicate import or paid provider generation.
- Server SHA256 a07f3f5cf1b6a3c6cac7984fe1115acced34ddd798baac6b34121f2915868d4f; UI entry SHA256 dab8151fac09378f3774383f9c6139f2c634c609bcaefce96601f7face56b43b.
- Evidence: .codex/acceptance-image/20261030-web-parity/; early TXT logs in 20261030-v1.0.5-txt-import (directory name only, not a native release).

## Blockers / Risks
- Native-only offline speech, Android foreground service and local LAN discovery are explicitly outside Web equivalence. Same-origin browsers share the cloud database; native databases are not auto-uploaded.
- Earlier Web builds lost memory-only keys on restart; those keys require re-entry/import. OS account/data-directory changes require credential migration.
- No auto-start/service installation was added. Existing public deployment depends on the host computer and owned processes continuing to run.
- Cleanup preview proposed133156255bytes, but counts the old-named active1.0.4 installation as another batch and would drop1.0.2. No deletion applied; retain native1.0.4/1.0.3/1.0.2 and the active installation. Free disk209695911936bytes at preview.

## Next Steps
1. Push only the isolated accepted branch to origin/main, excluding local-only maintenance/deployment notes.
2. Follow the CI run for that exact pushed commit to a terminal conclusion and record its URL/result in the local receipt and handoff.
3. Close test-owned browsers and preserve the user's manually imported configuration.
