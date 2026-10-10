# Android 局域网同步

Android 端沿用桌面端的 Rust `SyncCoordinator` 和本地 API。原生层只负责：

- `INTERNET`、`ACCESS_WIFI_STATE`、`CHANGE_WIFI_MULTICAST_STATE`、`NEARBY_WIFI_DEVICES` 权限；
- 同步中心打开期间申请 Wi-Fi multicast lock，停止监听或 Activity 销毁时释放；
- 使用 Android Keystore 加密模型凭据和同步身份引用。

同步中心默认在 Android 端选择“从对端接收”，桌面端选择“发送到对端”。配对成功后会清除一次性配对码，后续预览和同步使用已信任设备通道，因此配对码过期不会中断已配对设备。自动发现不可用时，桌面端显示可由 Android 手动填写的局域网地址和端口。

同步范围默认只有完整项目；工程模板和模型配置必须显式勾选。接收完整项目使用与发送相同的分块传输，项目包含大量原文或结果时不会因为单帧大小限制失败。

首次打开同步中心时系统可能要求“附近设备”权限。拒绝权限时页面保留手动地址/端口入口，但 mDNS 自动发现不可用。同步页面不会在 Web 浏览器开放局域网连接。
