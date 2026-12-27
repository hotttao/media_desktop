# 本机执行与交付实现规格

[站点操作流程](../../ddd/desktop/workflow/0003-site-execution/site-execution.md) · [账号核验](0002_site_account.md) · [执行端交付约定](../../../../media_workflow/docs/ddd/worker/workflow/0001-delivery/delivery.md)

## 范围和外部依赖

本规格定义桌面端如何验证领取、续租、交付与恢复。首个跨仓库验收只处理专用测试队列中的 `builtin.copy` 图片副本。真实站点调用仅在本地替身上验证状态机。现阶段不向 workflow 申报豆包或 Muse 自动生成就绪。

2026-12-27 核对的相邻工作区包含两种契约，相关改动尚未全部提交。联调前记录实际版本并核对请求样例。

| 依据 | 本地映射 | 适用边界 |
|---|---|---|
| [Catalog 运行代码](../../../../media_workflow/workflow/biz/workflow/runtime/worker.go)和[本地图片样例](../../../../media_workflow/worker/tools/catalog/pull_copy.py) | job_id、operation_id、lease_id 和写请求 request_key | 用于受信任的隔离测试。设备队列只决定路由，不能证明获准使用某个网站账号 |
| [WorkerService IDL](../../../../media_workflow/idl/workflow/worker.proto) | worker_instance_id、dispatch_id、attempt、能力版本及附件上传 | 另一个接口面。须先确认正式运行入口、身份、目标、稳定逻辑调用键、回执查证和产物上限。不能把 lease_id 直接当成 dispatch_id |

## 组件及持久事实

`desktop/biz/workflow/site_execution` 负责领取后的编排。`desktop/biz/policy/action_readiness` 只评估传入的授权、就绪、操作、费用、占用和租约事实。客户端适配器各自处理平台与站点协议。工作流声明端口，`desktop/src` 注入实现。UI 接收脱敏状态和待处理原因，不能指定任意 URL、脚本、网站账号或凭证。

复用执行端已有的 [WorkerInstance、ProviderInvocation 和 PendingResult](../../../../media_workflow/docs/ddd/worker/domain/0001-invocation/invocation.md)。恢复性测试使用可重新打开的隔离日志，禁止只用进程内缓存证明重启恢复。下表为逻辑持久化要求，生产表结构及迁移需随正式契约定稿。已有两张配置表不能替代调用记录。

| 事实 | 保留内容 | 约束 |
|---|---|---|
| 执行实例 | 执行主体引用、运行实例、支持的操作版本、可用槽位 | 每次重连重新检查身份与权限，不继承过期租约 |
| 调用意图与实际结果 | 绑定范围、逻辑调用键、不可变目标和输入摘要、受理凭据、结果引用或未决原因 | 同一范围和逻辑调用至多一条。再次出现时先查证。账号、操作版本和输入变化均拒绝 |
| 待交付回执 | 原派发或测试租约、固定请求键、结果摘要与受控结果引用、待确认或已确认或隔离 | 同一交付不能改变内容。结果保留到确认或按隔离策略处理，日志不写凭证和原始网站页面 |

## Catalog 联调接口

仅向配置的本机测试服务发送请求。使用专用测试主体，凭证由本机凭证提供者注入，禁止交给 Chrome。按[样例](../../../../media_workflow/worker/tools/catalog/pull_copy.py)向 `/mcp` POST JSON-RPC `tools/call`。每次只发一项 `params.arguments.items`，其中放 input，写操作另附 request_key。检查 HTTP 状态、RPC error 和 `result.structuredContent.results[0].code`，全部成功才解释 data。每次独立写入分配新键，同一次传输重试复用原键及内容。

| 操作 | 请求与成功结果 |
|---|---|
| claim_job_step | binding 为 `pull:<device>`，隔离测试可限定 job_id。空数据表示无任务。非空读取 node、inputs、job_id、operation_id、lease_id、expires_at、reconcile |
| get_resource | 仅接受 builtin.copy 且只有 image 端口。传 resource_id 和 include_content=true。校验返回的 content_base64，受[图片大小与格式限制](../../../../media_workflow/workflow/biz/workflow/runtime/README.md) |
| renew_job_step | 传原 job_id、operation_id、lease_id。使用服务器返回的 expires_at，剩余有效期不足一半时续租。在无法确认有效租约时停做新操作 |
| complete_job_step | 传同一租约三元组。成功只附 content_base64，确定失败只附 failed=true。核对返回的 Job 身份与状态。确认丢失时仅重送原 request_key 和原内容 |

同一主体、队列、Job 下的 operation_id 标识测试中的一次逻辑操作。重新领取时 lease_id 可以改变。reconcile 为真或本地已有意图时先查原操作。图片复制可据原输入验证和重建，禁止将其重做策略用于带站点副作用的操作。不能解释的任务不调用站点，不把图片测试协议扩展成视频上传协议。

## 站点替身的验收语义

1. 就绪取有效授权、配置和代理、当前匹配的站点身份、已验收的操作版本、明确允许且免费的权益及空闲槽位的交集。一个配置跨站点串行。领取后在上传前及提交前复核，失租或取消立即关闭新操作入口。
2. E1 原子登记固定目标与输入摘要。只有首次成功登记者可提交。E2 保存原操作号、确定失败或待核实。E1 后进程崩溃，即使没有收到操作号也不能断言尚未提交。恢复时按原账号查证，无法证明则人工处理。
3. 对结果检查原操作归属、类型、时长、尺寸和首帧等适用条件。E3 固定交付内容与请求键后才能发送。E4 依据原派发的权威确认更新本地状态。确认丢失只重送同一回执。取消、失效或目标冲突则隔离，不能把原回执换租约重投。
4. 测试替身记录提交次数。模拟站点受理后断线、进程崩溃和回执丢失时，每个原调用的生成提交数仍为 1。身份、费用、租约或用户授权在首次提交前不可确认时提交数为 0。手动登录、可播放文件、文字回复均不足以宣告视频生成成功。

## 2026-12-27 验收更新

通过 `make worker-once` 单次运行，配置、请求样例和版本见 [Catalog 联调](../../review/desktop/catalog.md)。适配器限定 IPv4 回环、测试主体与专用设备名，进程内不启动浏览器。除领取、取图、续租和交付外，还会用 get_job 查回原操作、绑定和结果，再核对输出资源摘要。状态按测试身份、端点和设备隔离。打开目录独占锁后读取或建立 pending.json，写请求的键和内容持久化后才能发送。失租、目标或输入不符时隔离。真实 Go Catalog 和临时 PostgreSQL 已验证重领、交付和查回，半租期续租以及断线由替身另验。

站点操作另有[中断与恢复测试](../../review/desktop/recovery.md)。就绪判定、受理证据和待交付回执未接到正式平台端口或真实站点执行器。临时测试日志只验证恢复语义。

## 正式接入条件

核对生产设备凭证和工作区授权、目标不可替换、原操作查证、失租后的处置和视频资源验收。补齐本机调用日志的物理约束与迁移、受限存储与清理测试。站点逐项验证自动化许可、身份、费用、受理、恢复和结果质量。现有[豆包首帧实测](../../../../media_infra/docs/spec/0013_desktop-browser-worker.md#doubao-results)未通过，Muse 尚未实测。任一条件缺失时，维持相应自动操作关闭。
