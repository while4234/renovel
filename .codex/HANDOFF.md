# Project Handoff

Last updated: 2026-10-13
Project root: D:\workspace\reNovel
Branch: main

## Current goal

完成 LAN 同步章节数据修复，重新打包，并用安卓模拟器把桌面端“时间循环：我成了杀害青梅的凶手”完整同步到手机端，确认章节正文可读后提交推送。

## Current position

目标已完成。根因是预览计划里的 `peerEntityId` 没有进入发送包：发送端仍用桌面项目 ID 作为包根 ID，安卓导入后新建了第二个项目，原先已配对的同名项目保持空章节。`apps/server/src/sync.rs` 现在在发送项目包前把项目根 ID改成匹配的对端项目 ID；`crates/storage/src/lib.rs` 增加了根 ID 重映射、源文和 split/chapter 数据回归覆盖。

真实验收使用桌面项目 `23dd123b-4f50-413e-b5b9-f4ac55cbd9e6`（299 章）和安卓项目 `6316e4c1-e22e-44cf-8865-849a2deaae21`。预览命中同名项目并只执行这一项，传输 `0ffc3dbb-2bb1-44c8-894d-d000eb4d2b22` 返回 sent=1、received=1、errors=0。安卓端最终只有一个同名项目，299 章，源文 2,050,072 字节，split 299 章/304 节点；首章、中章、末章正文均非空，首章已在安卓阅读器界面打开验证。

## Relevant files

- `apps/server/src/sync.rs`: 发送项目包时保留已匹配对端项目 ID。
- `crates/storage/src/lib.rs`: 项目包根 ID 重映射和章节数据回归测试。
- `GIT_NOTES.md`: 修复、构建和完整 299 章模拟器验收记录。
- `.codex/sync-emulator-full-*.json`, `.codex/android-sync-full-*.png`: 本地忽略的验收证据。

## Validation and package

- Rust、storage/server sync、UI typecheck/unit、contracts、PR23、lint、syntax、sync simulation、`git diff --check` 已通过；之前的 `cargo fmt --all -- --check` 也通过（当前工作树另有与本任务无关的 UI bridge/test 修改）。
- 严格发布清单 `artifacts/private/renovel-0.1.0/manifest.json` 的 sourceCommit 为 `356c63c25797364f4ccba76694028e16ad1008fc`，Windows 制品 SHA-256 为 `177CC2A3A031749E9317452C8C8D7E0C04F43A20DC6DAC2F79047B2FC60A49E0`，Android arm64 APK SHA-256 为 `9272B430209E72A42FC3A2CDB85B568E28ECF64005FD60FE5880E624A29E084C`，APK v2 校验已通过。
- LAN 修复提交为 `ca5107c`；当前 `main`/`origin/main` 已包含该提交及后续提交。

## Next steps

无必需后续。不要提交 `.codex` 诊断文件、临时脚本、`assets/`、`novel/` 或本任务范围外的工作树修改。