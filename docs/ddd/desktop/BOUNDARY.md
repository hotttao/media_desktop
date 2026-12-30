# 桌面浏览器托管边界

[领域地图](../CONTEXT-MAP.md) · [业务术语](CONTEXT.md) · [需求与验收依据](../../../../media_infra/docs/spec/0013_desktop-browser-worker.md)

- [浏览器配置](domain/0001-browser-profile/browser-profile.md) · [运行与恢复](workflow/0001-browser-lifecycle/browser-lifecycle.md)
- [站点账号绑定](domain/0002-site-account/site-account.md) · [人工登录与核验](workflow/0002-account-verification/account-verification.md)
- [Muse 多图创作](workflow/0004-muse-video/muse-video.md)
- [本机站点操作、派发与交付恢复](workflow/0003-site-execution/site-execution.md)

- [生图草稿](domain/0003-image-draft/image-draft.md) · [网页生图与选图](workflow/0005-chatgpt-image/chatgpt-image.md)（设计目标）

## 对象归属

| 业务问题 | 本机对象 | 事实与限制 |
|---|---|---|
| 重启后打开哪套资料 | 浏览器配置 BrowserProfile、默认代理选择 ProxySelection | 配置身份、名称、专用资料目录归属及整套浏览器的默认出口。删除配置与清除磁盘资料分开处理 |
| 哪些扩展随浏览器启动 | 扩展选择 ExtensionSelection、扩展运行状态 ExtensionState | 前者属于 BrowserProfile，后者只在当前运行中有效。实际授权由站点和采集服务确认 |
| 目录现在能否复用 | 浏览器运行实例 BrowserSession | 一次占用及其启动、停止、待核实情况。由所属配置决定能否再启动 |
| 用户打算使用哪个账号 | 站点账号绑定 SiteAccount | 在一套配置中对一个站点只认一个预期身份。不同网站可以分别绑定 |
| 当前页面是不是该账号 | 账号核验结果 AccountObservation | 记录哪次运行、何时、是否匹配。账号真实状态由网站判断，过往观察不能授权新操作 |
| 本次要创作什么、本人选了哪张图 | 生图草稿 ImageDraft、有序参考图 ImageReference、选图凭据 ImageSelection | 本人的交接目标、输入内容和唯一文件选择。不能据此证明网站使用了指定素材或平台已收件 |
| 哪项操作可以接单 | 站点操作 SiteAction、操作就绪性 ActionReadiness | 适配器声明支持范围。结合账号、当前占用、具体操作与可观察权益派生，只向执行端报告必要信息 |

本机执行角色沿用 [WorkerInstance、ProviderInvocation、PendingResult](../../../../media_workflow/docs/ddd/worker/domain/0001-invocation/invocation.md)。本机可以拒绝无法安全执行的任务。只有 [workflow](../../../../media_workflow/docs/ddd/workflow/BOUNDARY.md) 能授权 WorkerBinding、派发 Job、确认 Dispatch、验收 Artifact 并发布可读 Resource。配置管理不会向平台写入任何业务表。

## 谁与谁交互

| 方向 | 接收方必须确认的条件 | 可延后完成的工作 |
|---|---|---|
| 本地用户 → 工作台 → 托管能力 | 管理命令属于当前设备用户。保存配置返回前，本地数据已提交 | 刷新列表及重新计算就绪性 |
| 工作台、CookieBridge → Infra identity | 工作台维护内存会话、登记本次运行、传达明确配对决定。扩展持有独立密钥，服务端确认绑定 | [个人连接](../../spec/0001_desktop/0008_infra.md)与网站授权独立，退出后重启配置才可重连 |
| 托管能力 → Chrome 与代理 | 先取得独占权，选定出口必须与配置一致。无法确认旧进程退出就保留占用 | 关闭窗口后可继续查证实际退出 |
| 用户 → 网站 → 本机账号核验 | 用户自行登录并确认身份。相同昵称、历史登录、打开网页都无法证明当前身份 | 重新探测不能自动换绑 |
| 本机执行角色 → 浏览器托管 | 只使用固定目标。一次运行同时最多承担一个自动操作。未知受理结果必须先查证 | 交付重试与重新生成分开 |
| 本机执行角色 → workflow | 使用设备执行凭证主动拉取。平台确认租约、取消和回执归属 | 本地有文件时仍可能等待平台验收 |

## 容易误判的场景

- **甲切换到乙。** 即使页面仍显示已登录，甲的绑定也不再就绪。乙需要重新确认，不能承接甲的旧调用。
- **同一配置中的两个站点。** 豆包权益不足不推导 Muse 权益不足。两者共享一套资料和网络出口，若代理失效，两者均不能按该配置自动操作。
- **仅有窗口健康检查成功。** 只能确认进程可通信。登录、账号核验、能力支持、站点受理、平台验收各有独立证据。

[旧 Studio](../../../../doubao-studio-me/main/ipc/accounts.ts) 按站点与账号划分会话。本项目从空白业务库设计，不迁移 Cookie 或会话分区。复用现有 [Harness 分层](../../../harness/contributing/architecture.md)，可见网页和站点交互位于适配器，业务规则不依赖 Iced 或 Volo。
