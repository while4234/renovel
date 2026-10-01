# Project Handoff

Last updated: 2026-10-01 Asia/Shanghai
Project root: D:\workspace\reNovel
Branch: main
Status: native startup fix ready; next UI/model/template acceptance work is pending

## Current Goal

Provide the next development window with a complete, parallel implementation and validation brief for model management, template import, project wizard reliability, FleshOut-inspired UI, and real desktop/Android acceptance.

## Current Position

The native desktop and Android hosts previously showed a Web login/initialization gate or failed to reach the loopback UI API. Commit `fb8d2cc` embeds the Vite UI in Tauri release builds, bypasses the Web auth gate only for native runtimes, fails explicitly when the native API base is unavailable, and documents the portable desktop build. Web authentication remains enabled.

## Recent Actions

- Ran UI typecheck, lint, unit tests, contract tests, desktop build, and native launch smoke successfully.
- Launched `target/release/renovel-native.exe` with Windows computer use and verified the main workspace loaded with local service connected, without the remote login screen.
- Rebuilt the Android arm64 debug APK directly with Gradle after copying the existing native library around the Windows symlink limitation.
- Confirmed the local model test configuration file exists at `D:\workspace\reNovel\test.txt`; it is ignored by Git and contains only `base_url`, `key`, and `model` labels. Never print or commit its values.
- Confirmed the ten-chapter novel and legacy template fixtures are external user files; future acceptance must validate their format/metadata without echoing their contents.

## Changed / Relevant Files

- `apps/ui/src/App.tsx`: native hosts bypass `AuthGate`; Web still uses it.
- `apps/ui/src/native.ts`: native API-base lookup now errors instead of silently falling back to relative fetches.
- `apps/native/src-tauri/tauri.conf.json`, `package.json`: embedded UI and desktop build commands.
- `apps/ui/test/ui-baseline.test.mjs`: native auth-gate regression assertion.
- `README.md`, `docs/release/README.md`, `docs/release/SUPPORT_MATRIX.md`: build/release evidence.
- `D:\workspace\reNovel\test.txt`: ignored local model test config; never stage.

## Validation

- `npm.cmd --prefix apps/ui run typecheck` -> PASS.
- `npm.cmd --prefix apps/ui run lint` -> PASS.
- `npm.cmd --prefix apps/ui run test:unit` -> PASS.
- `node scripts/contract-test.mjs` -> PASS.
- `npm.cmd run build:desktop` -> PASS; portable EXE at `target/release/renovel-native.exe`.
- Direct Gradle `:app:assembleArm64Debug --rerun-tasks -x :app:rustBuildArm64Debug` -> PASS; APK at `apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`.

## Blockers / Risks

- The optional signed/WiX/NSIS installer depends on Windows packaging tools and is not claimed as verified.
- Android direct APK packaging is verified for arm64 debug only; real-device install and UI acceptance remain for the user/new window.
- The next feature window must fix model management, template import, project wizard `Failed to fetch`, and layout issues before claiming full feature completion.

## Next Steps

1. Use the provided development prompt to delegate server/model, UI/reference, and wizard/template work with explicit file ownership.
2. Read `D:\workspace\reNovel\test.txt` into process memory for the real provider test only after model configuration is implemented; do not expose the key in logs, screenshots, prompts, commits, or reports.
3. Validate `D:\ainovel\novel\test.txt` as the ten-chapter acceptance novel and `D:\ainovel\novel\通用NSFW-GPT.json` as a format-compatible template without analyzing or reproducing its prompt text.
4. Re-run desktop computer-use acceptance and direct Gradle APK packaging after the feature window changes.

## Notes For Next Session

- Dot-source `D:\workspace\reNovel\.codex\toolchains\env.ps1` before Rust, Android, or npm commands.
- Keep build outputs, `node_modules`, `target`, artifacts, credentials, the root `test.txt`, and user novel/template content out of Git.
