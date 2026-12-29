# 浏览器配置与启停实现规格

[浏览器配置领域](../../ddd/desktop/domain/0001-browser-profile/browser-profile.md) · [启停与恢复](../../ddd/desktop/workflow/0001-browser-lifecycle/browser-lifecycle.md) · [Harness](../../../harness/contributing/architecture.md) · [IDL](../../../idl/desktop/browser_profile.proto) · [表定义](../../../desktop/migrations/0001_browser_profiles.sql)

## 用户可观察的行为

工作台可以创建 A、B 两个配置，分别选择直连或本机 Clash 节点。保存后关掉工作台再打开，配置及代理选择不变。创建配置不启动 Chrome、不访问网站、不创建浏览器资料目录。删除前明确提示保留磁盘资料。第一轮验收只覆盖上述配置管理，未接入的启停按钮不显示或明确禁用。

运行能力接入后，列表分别显示配置、当前运行阶段、默认出口和站点核验情况。进程健康检查独立展示。点击启动得到的是已受理状态，只有查证本次进程就绪后才能显示运行中。

### 首页网站选择

「快捷访问 → 管理网站」打开当前浏览器的「关联网站」选项卡。基本设置和网站选择共用一份草稿，切换选项卡保留未提交的修改。仅停止时允许保存。旧配置沿用豆包、Muse 及开启 CookieBridge 后的抖音、小红书。七个 CookieBridge 网站按扩展开关和勾选结果共同显示，关闭扩展保留勾选。全部隐藏后仍显示管理入口。

将偏好放在本机 BrowserProfile 上，随版本一起保存。全局列表无法区分各浏览器，按账号绑定推导则无法在首次登录前展示入口。隐藏只改变首页，站点身份核验、插件弹窗、权限和配对均独立。限定内置键便于复用 OpenSite 的固定目标校验。暂不支持自定义链接和排序。

## 目录与调用链

仓库根路径以下均为目标目录。Iced 发送消息，客户端把本地输入转换为 Volo 请求，handler 调用用例，响应按原路返回。窗口只更新同一配置的最新快照，晚到的旧版本和旧列表请求不能覆盖新编辑。

| 位置 | 实现职责 |
|---|---|
| `desktop/src` | 装配用户数据根、迁移、管理服务、仓储、时钟与进程适配器，管理后台任务退出 |
| `desktop/ui`、`desktop/biz/shared/client/browser_profile` | 列表、编辑、错误提示、重读与超时。仅 client 接触生成类型 |
| `desktop/biz/handler/browser_profile` | 校验管理会话、转换 DTO、映射状态码。五个配置方法调用 service，启停调用 workflow |
| `desktop/biz/service/browser_profile` | 组织单配置读写，加载节点目录快照及占用事实，返回自有结果 |
| `desktop/biz/domain/browser_profile` | 配置、代理选择、当前运行、转换规则与仓储接口。使用标准库类型 |
| `desktop/biz/dal/repo/browser_profile` | 执行参数化 SQL、事务、条件更新与约束错误分类。SQLite 驱动只允许在持久化层使用 |
| `desktop/biz/workflow/browser_lifecycle` | 协调目录占用、节点验证、启动、停止和恢复。外部操作由入口注入，工作流不依赖具体客户端 |

新增 crate 继承工作区配置。[依赖矩阵](../../../harness/src/layers.rs) 将 SQLite 驱动限定在持久化层，工作流只用 UUID 生成运行和候选引用。保留业务层禁止访问 Iced、Volo、SQL 和生成模型的规则。阻塞式数据库和进程操作不得占用 UI 线程。

## 运行配置与权限

- 每个系统用户有独立应用数据根。Linux 默认采用用户数据目录下的 `media_desktop/`，其中 `desktop.sqlite3` 保存本机事实，`profiles/<profile_id>/` 预留给受管浏览器。测试注入临时根。根目录与浏览器程序路径只能由本机受信配置指定，禁止从 RPC 接收路径、启动参数和远端调试地址。
- 保留现有健康探针的独立回环监听。为管理 RPC 单独绑定随机回环端口。进程启动时生成一次性的高熵管理凭证，在进程内交给 UI 的管理客户端，每次管理调用附带凭证，退出后失效。任何方法包括 List 都要先验证。缺失或错误返回 UNAUTHENTICATED，权限不足返回 PERMISSION_DENIED。凭证不得通过日志、命令行、环境、浏览器或网站传递。未装配鉴权时不注册管理 RPC。该设计限单用户同进程工作台，独立客户端需另行评审。
- 数据根可由本机 `MEDIA_DESKTOP_DATA_DIR` 指定私有绝对路径。节点来源与[刷新规则](0006_proxy-refresh.md)由本机入口管理。私有目录下的 `nodes.json` 优先于自动发现，格式见[配置样例](../../../README.md#数据目录与默认出口)。手工配置的键、名称和回环监听地址分别唯一。无可用节点时仍能新建直连配置，已有失效引用仍可读取和修复。
- 配置表仅保存节点键。启动时重读选中节点，使用手工监听或启动独立的 Mihomo 进程。核对实际回环入口及出口节点，禁止更改 Clash 全局选择或静默直连。

## 数据、迁移与事务

使用 SQLite 3.37 及以上版本。每个连接启用外键。启动时按编号应用 [0001](../../../desktop/migrations/0001_browser_profiles.sql)、[0002](../../../desktop/migrations/0002_site_accounts.sql)、[0003](../../../desktop/migrations/0003_profile_extensions.sql) 和 [0004](../../../desktop/migrations/0004_site_shortcuts.sql)。迁移必须支持重启。现有脚本自带 BEGIN IMMEDIATE 和 COMMIT，启动时先检查版本，执行脚本自带的事务起始语句后再次检查版本。其他进程已完成该迁移时回滚跳过。各脚本在 COMMIT 前写入对应的 `PRAGMA user_version`。禁止另套事务或在脚本提交后补记版本。未知更高版本、无版本但已有业务表、迁移失败时停用管理入口并保留原库。

| browser_profiles 字段 | 类型和规则 |
|---|---|
| profile_id | TEXT 主键，32 位小写十六进制，兼作不可变的目录键 |
| display_name | TEXT，去掉首尾空白后 1 至 80 个 Unicode 字符，拒绝空字符。允许重名 |
| proxy_mode、node_ref | TEXT。direct 对应 NULL，clash 对应 1 至 128 位字母、数字、连字符或下划线的已登记键。禁止未指定模式 |
| side_panel、cookie_bridge | INTEGER，两个独立的扩展开关，值为 0 或 1 |
| site_shortcuts | INTEGER，0 至 511，默认 15。低位到高位固定对应 doubao、muse、douyin、xiaohongshu、kuaishou、bilibili、weibo、tieba、zhihu。后续新增必须追加并迁移约束 |
| revision | INTEGER，从 1 开始，每次成功变更新增 1 |
| phase、session_id | TEXT。stopped、retired 时无运行 ID。starting、running、stopping、uncertain 时必须有唯一的 32 位小写十六进制运行 ID |

同一次写入在一个本地写事务内读取现行状态、检查前置条件并更新。不可直接替换或物理删除记录。更新谓词包含主键、旧版本及允许的阶段，运行回报还要比较运行 ID。影响零行时重读，区分缺失、冲突和状态错误。事务内不等用户、不探测网络、不调用 Chrome。

## BrowserProfileService

下表列出所有入参。除 List 和 RefreshProxyNodes 外成功均返回完整 BrowserProfile，包含 profile_id、display_name、proxy、revision、phase、session_id、extensions、shortcuts 和当前运行观察字段。proxy 包含 mode 和 node_ref，数据库 NULL 在对应字符串字段返回空串。请求中的 expected_revision 必须为正数。

| 方法 | 入参 | 成功与冲突 |
|---|---|---|
| Create | profile_id、display_name、proxy、可选 extensions、可选 shortcuts | UI 每次新建生成一个新 ID。初始 stopped、版本 1。重复 ID 返回 ALREADY_EXISTS，含已退役 ID |
| Get | profile_id | 返回指定记录，含退役记录 |
| List | 空 | 返回 profiles，仅非退役项，按名称、ID 升序，空库返回空集合 |
| RefreshProxyNodes | action，默认检查到期 | 返回 nodes 和订阅更新状态，每项节点仅含 node_ref 和 display_name。读取失败时保留上次成功列表，不修改配置和版本 |
| Update | profile_id、expected_revision、display_name、proxy、可选 extensions、可选 shortcuts | 仅 stopped 可修改。缺失的可选属性保留原值。出口变化前确认无未决操作。拒绝覆盖较新版本 |
| Delete | profile_id、expected_revision | 检查 stopped、无有效账号绑定、无待查操作，写 retired。不可重新启用或分配原目录 |
| Start | profile_id、expected_revision、site_key | 从 stopped 预留新运行并返回 starting。新增的可选字段 3 为空时默认打开豆包 |
| OpenSite | profile_id、expected_revision、session_id、site_key | 只能由本次 running 的管理实例调用，切到已有站点页或在原进程新开标签。成功返回当前配置，不更新版本 |
| Stop | profile_id、expected_revision、session_id | 只停止指定的未结束运行，返回 stopping |

`SiteShortcuts.site_keys` 是无重复的内置键列表。省略整个消息时，创建使用原有四项，更新在写事务中保留现值。传入空消息表示全部隐藏。版本冲突或结果未知时按整份草稿核对，包括隐藏的勾选项。

格式错误返回 INVALID_ARGUMENT，配置不存在返回 NOT_FOUND，旧版本返回 ABORTED，阶段、运行身份、节点或依赖不满足返回 FAILED_PRECONDITION。忙锁或适配器暂时不可用返回 UNAVAILABLE。UI 保留冲突编辑内容，提供重新读取。提交超时以原 ID 查状态，不自动换 ID、升级版本或重发启动。未实现的启停 RPC 返回 UNIMPLEMENTED。

## 受管窗口和站点入口

2026-12-27 采用独立可见的系统 Chrome。让用户在标准窗口中完成登录，复用 Chrome 自身的资料、渲染与更新机制。网页嵌入 Iced 需要另一套跨进程焦点、弹窗和输入法处理。Linux 使用继承的管道传递 Chrome DevTools 消息，避免监听调试端口。只接受上述九个内置站点键以及独立的扩展管理入口 extensions。扩展管理页不能作为勾选项。来路不明的 URL、脚本、进程号不能进入协议。登录和站点操作的授权独立判定。

进程内互斥之外，以 profiles 下每个受管目录的私有标记文件加独占锁。T1 之前先声明占用，事务之外用本机 Mihomo 控制器核对 CONNECT 源端口、入口、目标和出口节点。启动时只传固定的 HTTP 代理或显式直连。控制器不可核实、目录不可信或程序不可用时结束本次尝试。该检测只能确认启动时的映射，不能保证外部运行时重载后的链路。控制器配置见[启动手册](../../../README.md#数据目录与默认出口)。

## 进程启停与恢复

1. 每个配置串行执行，持有跨进程的配置级互斥。T1 条件写入 starting 和全新运行 ID。对资料根做归属校验，拒绝符号链接、未知已有目录及日常 Chrome 目录。验证默认出口，创建进程前再检查 T1 仍有效。
2. 只启动一次独立可见 Chrome。核实进程与受管目录、当前运行及代理选择一致，T2 写 running。确定未启动且目录空闲可写 stopped 并清运行 ID，证据不足写 uncertain 并保留占用。旧通知不得覆盖停止请求。
3. 停止先拒绝新操作，T3 写 stopping。若启动仍在进行，在相同互斥下收尾。只向核实归属的实例请求正常退出。确认进程及目录锁都已释放，T4 写 stopped 并清运行 ID，否则写 uncertain。关闭标签页不能代替此步骤。
4. 启动恢复扫描非空运行 ID。能证明旧进程退出且没有未完成的启动动作才释放。仍不确定则禁止重启、改出口和退役，提示人工关闭后复查。禁止只凭进程号结束进程。停止与关闭窗口不自动取消站点操作。

## 验收样例

- 旧版本 3 升级保留原浏览器、扩展开关、版本和绑定。对 A 仅勾选小红书与哔哩哔哩，B 全部取消，重启后分别只见两个和零个入口。关闭并重开 A 的 CookieBridge 后恢复原选择。取消编辑、旧客户端更新和并发冲突不得覆盖已保存的其他字段。

- 同一 ID 的超时重试只留一条配置。两个窗口从版本 1 同时修改，恰好一个写入版本 2，另一个得到冲突。重启后读到相同结果。
- 退役后 Get 仍能查到，List 不再展示。资料文件原样保留。存在绑定时退役失败。
- 并发启动只创建一个进程。节点不匹配时没有直连请求。旧实例退出消息不得释放新运行。T1、T3 后分别模拟崩溃，恢复结果可由目录和进程证据解释。
