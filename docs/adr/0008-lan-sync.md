# ADR 0008：局域网同步中心

## 状态

已实现第一版，桌面端和 Android 端共享 Rust 同步服务。

## 决策

- 只有用户打开“同步中心”时才创建监听器和 mDNS `_renovel-sync._tcp.local.` 广播。
- 配对使用五分钟有效的六位码，并以 Noise `XXpsk3_25519_ChaChaPoly_BLAKE2s` 建立加密 TCP 会话。应用层使用长度分帧，拒绝超过上限的帧。
- SQLite 只存逻辑实体、版本、墓碑、设备信任和传输状态；不会复制整库。模型凭据保持在平台安全存储中，只在 Noise 会话内通过临时 secret envelope 传输。
- 版本决胜顺序固定为 `(updated_at_ms, logical_counter, device_id)`。删除使用永久墓碑，避免旧设备重新出现时复活数据。
- 工程模板、模型配置和完整项目是三个独立范围。完整项目导出在项目有活动 pipeline 锁时拒绝，导入在一个事务中提交。
- 同名且唯一的实体首次自动建立 `sync_links` 映射；多条同名实体不会被静默合并。

## 验证

`cargo test -p renovel-sync` 覆盖版本、墓碑、配对码和同名关联；`cargo test -p renovel-server sync::tests::two_native_hosts_pair_and_sync_both_directions` 使用两个临时数据库、真实 TCP、配对码和 Noise 通道验证双向传输、错误码和撤销信任。
