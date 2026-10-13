# Android 局域网同步

Android 端沿用桌面端的 Rust `SyncCoordinator` 和本地 API。原生层只负责：

- `INTERNET`、`ACCESS_WIFI_STATE`、`CHANGE_WIFI_MULTICAST_STATE`、`NEARBY_WIFI_DEVICES` 权限；
- 同步中心打开期间申请 Wi-Fi multicast lock，停止监听或 Activity 销毁时释放；
- 使用 Android Keystore 加密模型凭据和同步身份引用。

同步服务在原生应用启动后保持监听，使用 `sync_meta` 中的稳定端口，端口被占用时才切换备用端口。IP 地址只缓存最近成功端点，mDNS 会按设备 ID 找回变化后的地址。同步中心页面提供停止连接服务，停止后再次打开页面可以重新启动。

首次配对仍填写地址、端口和六位配对码。配对成功后桌面端可信设备卡片只显示“连接”和“撤销”，连接请求通过 Noise 可信通道到达 Android，Android 前台每秒轮询并显示确认弹窗。允许后返回十分钟内有效的内存授权；拒绝、超时、应用重启或撤销后都不会复用旧授权。

同步范围默认只有完整项目；工程模板和模型配置必须显式勾选。项目预览会忽略历史删除记录，只列出本端缺少或本端版本较新的当前项目（接收方向反之），用户可以逐项取消勾选后再确认。接收完整项目使用与发送相同的分块传输，项目包含大量原文或结果时不会因为单帧大小限制失败。

同步包使用 `sync.v2` 和 `packageVersion: 2`，导入前后校验源文、拆分节点、章节、总结、场景识别和改写正文引用的 blob。失败会整体回滚，避免 Android 项目列表出现只有 0 章的空项目。首次打开同步中心时系统可能要求“附近设备”权限；拒绝权限时页面保留首次配对入口，但 mDNS 自动发现不可用。同步页面不会在 Web 浏览器开放局域网连接。

可用 `python scripts/prepare-sync-emulator-fixture.py` 生成确定性的 120、180、240 章项目、同名冲突项目、空壳项目和正文/摘要/识别/改写 blob，验收 harness 将生成的 JSON 与 blob 复制到模拟器应用数据目录后执行真实 TCP、Noise、mDNS 和双向同步。
