# Android 局域网同步

Android 端沿用桌面端的 Rust `SyncCoordinator` 和本地 API。原生层只负责：

- `INTERNET`、`ACCESS_WIFI_STATE`、`CHANGE_WIFI_MULTICAST_STATE`、`NEARBY_WIFI_DEVICES` 权限；
- 同步中心打开期间申请 Wi-Fi multicast lock，停止监听或 Activity 销毁时释放；
- 使用 Android Keystore 加密模型凭据和同步身份引用。

首次打开同步中心时系统可能要求“附近设备”权限。拒绝权限时页面保留手动地址/端口入口，但 mDNS 自动发现不可用。同步页面不会在 Web 浏览器开放局域网连接。
