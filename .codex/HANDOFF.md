# Project Handoff

Last updated: 2026-10-17 19:22 +08:00
Project root: D:/workspace/reNovel
Branch: main
Status: in_progress

## Current Goal
修复模型管理删除 GCLI 时的 SQLite 外键约束错误，并在修复后的桌面端通过 Computer Use 删除 GCLI。

## Current Position
存储层已改为软删除，模型从活动目录隐藏，项目快照继续保留模型外键和历史配置。修复版本已构建并启动，数据库迁移到 schema 21；模型管理页已显示并选中 GCLI，删除动作等待用户在 Computer Use 的动作时确认。

## Recent Actions
- 为 models 增加 deleted_at 迁移，删除接口改为更新 deleted_at 并清除默认标记。
- 活动模型列表、默认模型设置、更新路径和同步墓碑已适配软删除。
- 增加引用项目快照后删除模型的存储回归测试。
- 运行存储层与服务层测试，构建 Windows 桌面版本并启动真实数据目录。

## Changed / Relevant Files
- `crates/storage/src/lib.rs`: schema 21、模型软删除、同步处理和回归测试。
- `apps/server/src/lib.rs`: 现有模型删除路由复用修复后的存储行为。
- `target/release/renovel-native.exe`: 当前用于真实 UI 验收的构建产物。
- `C:/Users/RondleLiu/.renovel-data/renovel.db`: 运行时数据库，仅用于迁移和 UI 验收，不写入提交。

## Validation
- `cargo test -p renovel-storage` -> 52/52 passed。
- `cargo test -p renovel-server` -> 42 library + 3 binary passed。
- `git diff --check` -> passed。
- `cargo fmt --all -- --check` -> only pre-existing formatting difference at `crates/storage/src/lib.rs:2582`。
- `npm run build:desktop` -> release EXE built successfully。
- Real desktop launch -> schema migration completed; model page showed 5 models and GCLI was selectable。

## Blockers / Risks
- Computer Use requires action-time confirmation immediately before the local delete click。

## Next Steps
1. After confirmation, click the selected GCLI delete button in the running desktop app。
2. Confirm the model count drops and no foreign-key error appears。
3. Record the final UI result, update this handoff to `done`, commit the source and documentation changes。

## Notes For Next Session
- The old physical DELETE conflicted with `project_snapshots.model_id REFERENCES models(id) ON DELETE RESTRICT`。
- Soft-deleted model rows remain readable by ID for immutable project snapshots and are omitted from active catalog queries。
