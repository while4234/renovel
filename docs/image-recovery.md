# 图像任务恢复与诊断（1.0.1）

应用逻辑操作 ID 为本地 job UUID，首次网络请求前保存；同一操作的 Idempotency-Key 始终不变。gateway job_id、HTTP request_id、网络投递次数分开保存。次数不是实际计费次数。能力失败不会触发生图协议降级；仅明确能力不支持，或旧服务目录确认兼容时，才能在发送前选择同步接口。

新协议支持的实际模型/操作以鉴权能力接口为准。目前 AI2API 支持 Seedream 5.0 Pro 文生图、最多两张参考图图生图，短名和网关前缀名均可。详见 [协议 1](image-jobs-protocol.md)。

## 分类与恢复

| 证据/错误码 | 中文类别 | 处理 |
|---|---|---|
| 本地参数/格式检查失败 | 图片或参数不符合要求 | 修正输入；未发生成 |
| 可证明发送前连接失败 | 无法连接服务 | 检查地址与网络 |
| image_upload_interrupted | 上传到 AI2API 中断 | 尚未提交；原键有界恢复 |
| image_presign_unknown / image_upload_address_expired | 上传地址申请不明/过期 | 核查签名费用，禁止自动再购买 |
| a2e_upload_failed / a2e_upload_timeout | 上传到 A2E 存储失败 | 尚未生成；签名地址可能计费 |
| a2e_reference_check_failed | 参考图可用性检查失败 | 继续原任务检查，不绕过缓存 |
| timed_out_after_send / connection_lost_after_send / cancelled_after_send | 等待中断、结果未确认 | 只查询原任务；停止等待不取消上游 |
| 无可靠状态的 5xx、代理 HTML、不可解析错误 | 中转/上游异常，是否生成未知 | 不新建收费生成 |
| a2e_timeout + submitted | 上游已受理，等待超时 | 继续原任务查询 |
| a2e_generation_failed | 上游已受理但生成失败 | 终态；不自动再生成 |
| a2e_generation_rejected / 明确拒绝证据 | 供应商拒绝生成 | 终态；不猜测审核原因 |
| 401 / invalid_api_key | 鉴权失败 | 修正配置，保留原任务 |
| insufficient_quota | 额度不足 | 不自动再生成 |
| insufficient_balance | 余额不足 | 不自动再生成 |
| 403，无明确余额证据 | 权限不足 | 不推断余额不足 |
| 429，无明确额度证据 | 请求过于频繁 | 仅安全原任务查询遵守 Retry-After |
| model_not_found | 模型不可用 | 重新获取目录 |
| 路由 404 / ERR_NGROK 数字码 | 服务地址或路径不可用 | 核对实际服务主机 |
| 结果 URL 404、a2e_download_failed / a2e_image_too_large | 原结果下载失败/过大 | 只下载原结果 |
| 截断、Base64/图片解码失败 | 响应不完整或无法解码 | 不能据此判断未生成 |
| local_image_save_failed | 图片保存或资产绑定失败 | 只恢复原图保存/绑定 |
| result_expired | 原结果过期 | 保留原键墓碑，禁止自动新建 |
| image_recovery_identity_changed | 服务实例或账号变化 | 停止重投递，修正原服务配置 |

HTTP 非 2xx 最多读取 16 KiB 错误体，最多等待 10 秒；只保留白名单错误类别及安全标识。原始 HTML、提示词、图片、密钥和签名 URL 不进入导出诊断。旧记录缺少 generation_state 时一律视为未知。同步结果 URL 仅在本地恢复记录内使用，不进入复制诊断。

## 本地持久化与等待

现有图像 job JSON 中增加 recovery、providerSnapshot、imageError/imageErrors 与 imageSave，无破坏性数据库迁移。参考图绑定使用不可变内容哈希。恢复验证服务凭据摘要和网关实例；域名变化但实例/凭据一致时可继续查原任务。

单次能力/状态查询最多 30 秒，创建最多 120 秒，结果下载单阶段最多 120 秒；整体等待采用模型配置预算，连接由现有客户端连接期限控制。等待结束后保留任务，不删除网关记录。所有恢复工作共用最多 3 个本地并发槽，并使用退避、抖动和服务器建议间隔。

诊断保存实际模型/服务主机、阶段时间、有效期限、错误接收字节数、已准备的参考图大小、解码/原图留存/资产绑定状态。准备字节数不代表已上传字节数，reqwest send 返回也不证明网关已完整收到输入。

原图先写入 blobs/.image-results/<operation-id>，fsync 后原子重命名，再调用既有资产事务。崩溃后优先读取此文件；事务重复调用返回原资产。批次正文放置按原 job/asset 补齐，沿用放置唯一约束。

## 验证边界

自动故障测试均使用本地 mock：检查真实模拟签名/生成 POST 计数、持久化与恢复结果。原生验收、构建哈希、公网唯一收费验收和发布证据保存在本次忽略目录及 HANDOFF/GIT_NOTES 中。Windows 负责项目功能验收；Android 模拟器验证非语音原生布局，手机锁屏/切网/升级/语音由用户实测。
