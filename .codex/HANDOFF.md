# Project Handoff

Last updated: 2026-10-13 22:15 Asia/Shanghai
Project root: D:/workspace/reNovel
Branch: main
Status: ready_for_review

## Current Goal
实现安卓/电脑局域网同步 v2：持久化可信设备端点和监听端口，手机确认连接并发放短期授权，按稳定项目身份导入完整项目包，避免空项目和同名覆盖。

## Current Position
本次同步实现已完成，尚未提交。协议升级为 `sync.v2`；schema 20 保存设备端点、稳定端口和 `sync_project_keys`。桌面端可信设备只显示“连接/撤销”，连接请求由 Android 确认后生成内存授权；项目包 v2 做源文、拆分、章节、改写统计及 blob 完整性校验，并在单事务中回滚失败导入。

## Recent Actions
- 完成 `apps/server/src/sync.rs` 的稳定监听、mDNS 端点恢复、连接请求/授权、双向授权校验和逐项目报告。
- 完成 storage schema 20、项目包 v2 强一致性导入/导出及同名/空壳冲突保护。
- 完成同步中心 UI/bridge 的“连接”路径、手机确认轮询和项目统计展示。
- 新增 `scripts/prepare-sync-emulator-fixture.py`，可确定性生成 3 个以上、每个 120–240 章且含正文/总结/识别/改写结果的模拟器夹具。

## Changed / Relevant Files
- `apps/server/src/sync.rs`, `apps/server/src/lib.rs`: sync.v2 transport, persistent listener, connection grants and routes.
- `crates/storage/src/lib.rs`, `crates/storage/src/sync_package.rs`: schema 20, endpoint/project identity, package v2 validation.
- `crates/sync/src/lib.rs`: identity-safe manifest matching and per-project report types.
- `apps/ui/public/workbench/sync-center.js`, `apps/ui/src/workbench-bridge.ts`: trusted-device connect flow and grant-aware preview/execute.
- `scripts/prepare-sync-emulator-fixture.py`: deterministic Android database/blob fixture generator.
- `docs/adr/0008-lan-sync.md`, `docs/platform/android-lan-sync.md`: protocol and Android behavior documentation.

## Validation
- `cargo fmt --all`, `cargo check -p renovel-server -p renovel-storage -p renovel-sync` passed.
- `cargo test --workspace --no-fail-fast` passed.
- `npm.cmd --prefix apps/ui run test:unit` passed: 121 tests.
- `git diff --check` passed.
- Fixture generation produced 5 projects and content-addressed blobs successfully.

## Blockers / Risks
- Fresh physical emulator acceptance of the new persistent connection/phone-confirmation UI was not rerun in this turn; existing real TCP/Noise and Android sync evidence remains in ignored `.codex` artifacts.
- Do not stage the large pre-existing `.codex/` diagnostics, `assets/`, `novel/`, or unrelated untracked files.

## Next Steps
1. Review the sync v2 diff, commit the intentional files, and update `GIT_NOTES.md` with the new commit.
2. If release packaging is required, rebuild desktop and Android artifacts and run the emulator acceptance checklist from the user request.

## Notes For Next Session
- Keep local diagnostics and generated databases outside Git.
- The deterministic fixture script can regenerate the Android sync dataset without model services.
