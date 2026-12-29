---
name: browser-profile
description: 维护本机浏览器配置、默认出口与专用资料目录的独占权
dependencies: []
related_workflow: [browser-lifecycle, site-execution]
---

# 浏览器配置

## 一句话职责

同一个浏览器配置重启后仍指向原来的资料目录，任一时刻最多有一次运行占用它。

## 边界

### 做什么

持有名称、长期身份、默认代理选择、当前运行身份和占用阶段。配置 A 可同时供不同网站使用。

### 不做什么

Chrome 保存登录资料，代理适配器解析本机节点，站点账号绑定决定预期身份。此处不记录 Cookie、代理口令、外部账号、站点余额、工作流租约或任务结果。

## 能力清单

[本机 IDL](../../../../../idl/desktop/browser_profile.proto) 定义 BrowserProfileService。仅供受信桌面管理端使用。每次调用先核实当前设备用户与管理权限，未认证拒绝。普通工作流凭证无管理权。以下为目标接口。

| 能力 | 结果 | RPC |
|---|---|---|
| 创建 | 保留新的配置身份 | Create |
| 查看、列出 | 查询配置及占用快照 | Get、List |
| 修改 | 整体替换可编辑属性 | Update |
| 删除 | 停用并保留不可再用的身份 | Delete |
| 启动、停止 | 接受一次运行状态变更 | Start、Stop |
| 打开站点 | 在原运行中激活或打开白名单站点，复用资料与出口 | OpenSite |

## 聚合与不变量

| 聚合根 | 包含对象 | 一致性边界 | 核心不变量 |
|---|---|---|---|
| BrowserProfile | ProxySelection、ExtensionSelection、当前 BrowserSession | 一套本机配置的一次版本变化 | 一个目录只归一套配置，未确认释放前不能重新占用、改出口或删除 |

ProxySelection 是值对象，取值为显式直连或某个本机 Clash 节点引用。BrowserSession 是依附配置的实体，一次启动生成一个新身份，多标签不增加实例数。运行实例结束后本表只保留配置。若需追溯操作，调用记录另存当时的目标。

ExtensionSelection 是两个独立开关组成的值对象。新建缺省关闭，旧版调用未提供时更新保留原值。仅停止状态可在同一版本校验中修改名称、出口、扩展和首页网站选择。ExtensionState 只属于本次 BrowserSession 的观察结果，不写配置表、不递增配置版本，也不能作为站点授权。侧栏和独立的 CookieBridge 各自有扩展标识和本机数据。同一浏览器可以仅加载其中一个。两者都选择时，部分加载成功要明确说明哪一个可用。CookieBridge 后续直接连接 media_infra，桌面端不代发授权请求。

Shortcuts 属于单个 BrowserProfile，保存首页网站键的集合。每个键对应内置入口。允许空集，拒绝重复键、未知键和自定义网址。切换配置时按该配置的选择和扩展开关显示。停用 CookieBridge 只隐藏对应的快捷入口，保留选择。隐藏入口不改变 SiteAccount、网站登录、插件权限和 Infra 配对。

专用目录由当前设备用户的托管根目录与不可变 `profile_id` 单向确定，调用方不能传路径。应用根以外、指向其他目录的链接、无归属证明的已有目录均不可接管。删除后不重复分配身份。用户名称可重复，界面同时展示短标识。

| 原阶段 | 下一阶段 | 必要证据 |
|---|---|---|
| 新建 | stopped | 身份首次登记，无运行占用 |
| stopped | stopped / starting / retired | 修改、预留新运行或退役，版本匹配 |
| starting | running / stopping / uncertain / stopped | 确认就绪、要求停止、结果未知、确认未启动或已退出 |
| running | stopping / uncertain / stopped | 停止请求、失联或已确认退出 |
| stopping | uncertain / stopped | 退出情况不明或已确认释放 |
| uncertain | stopping / stopped | 找到同一实例并要求停止，或确认占用已解除 |
| retired | 无 | 终态，保留身份 |

`uncertain` 期间即使看到浏览器窗口也不恢复接单。所有运行回报比较配置 ID、运行 ID、预期版本和阶段，过期回报不能覆盖新实例。

## 领域事件

无。窗口按返回快照与重新查询更新展示，运行过程由[启停流程](../../workflow/0001-browser-lifecycle/browser-lifecycle.md)协调。

## 数据模型

### `browser_profiles`

[SQLite 定义](../../../../../desktop/migrations/0001_browser_profiles.sql)。每个操作系统用户管理自己的本机库。

| 字段 | 类型 | 含义 |
|---|---|---|
| profile_id | TEXT | 32 位小写十六进制配置 ID，兼作目录键 |
| display_name | TEXT | 去除首尾空白后 1 至 80 个字符 |
| proxy_mode | TEXT | direct 或 clash，拒绝未指定模式 |
| node_ref | TEXT 可空 | 本机节点键，字母、数字、下划线、连字符共 1 至 128 位，直连时为空 |
| side_panel / cookie_bridge | INTEGER | 独立开关，仅 0 或 1，历史配置默认 0 |
| site_shortcuts | INTEGER | [首页网站选择](../../../../../desktop/migrations/0004_site_shortcuts.sql)，0 到 511，0 表示全部隐藏，默认 15 |
| revision | INTEGER | 初始 1，每次成功写入加一 |
| phase | TEXT | 上表所列阶段 |
| session_id | TEXT 可空 | 32 位小写十六进制运行 ID，仅 stopped 和 retired 为空 |

#### 约束与索引

主键 `profile_id`，非空 `session_id` 唯一。单行承载当前占用。检查约束、触发器保护字段组合、不可更改的身份、运行转换和退役记录。仓储以条件更新比较旧版本，禁止直接替换整行。实际进程存活需独立查证，数据库不判断外部事实。

## 能力详细说明

1. **Create**　界面生成新 ID，在响应丢失时复用该 ID 查询。名称规范化后校验，拒绝空白、内含空字符、无效代理组合及未登记的节点键。节点存在不代表当前连通。只写初始配置，不创建目录或启动程序。同 ID 再建返回 ALREADY_EXISTS，调用方以 Get 核对，不能覆盖原配置。
2. **Get / List**　按 ID 可查到退役记录，不存在返回 NOT_FOUND。List 返回本机非退役配置，按名称、ID 稳定排序。窗口状态可能滞后，展示的版本必须随写请求返回。
3. **Update**　仅 stopped 接受名称、代理、可选扩展和可选首页网站集合。未传入的可选项保留原值。与其他写入并发时只允许同一旧版本成功一次。需切换出口时先停止接单、处理未决调用、确认退出，再修改。新选择在下次启动验证，禁止在运行中热切换。
4. **Delete**　仅 stopped 且无有效站点绑定或待查操作时，原子写入 retired。绑定检查与退役在同一本机写事务内串行。保留磁盘资料，不退出站点、不重新分配目录、不删除历史回执。资料擦除须独立设计。
5. **Start / Stop**　返回已持久化的过渡阶段和版本，最终结果通过 Get 查询。Stop 必须指明运行 ID。重复请求先读原状态，不能重发非幂等进程操作。

格式错误返回 INVALID_ARGUMENT，版本过期返回 ABORTED，状态不符、节点不可用、仍有依赖或运行身份错误返回 FAILED_PRECONDITION。无法判断写入是否成功时按固定 ID 复查，不自动以最新版本覆盖。

## 关联关系

- 无上游领域依赖。账号管理引用 profile_id，配置不持有账号集合。
- 参与的 Workflow 为[浏览器启停与恢复](../../workflow/0001-browser-lifecycle/browser-lifecycle.md)及[站点操作](../../workflow/0003-site-execution/site-execution.md)。
- [术语](../../CONTEXT.md)包括 BrowserProfile、ProxySelection、BrowserSession。

### 浏览器程序显示

BrowserProfile 的只读视图按已有资料目录的引擎标记返回系统 Chrome、受管 Chromium 或未确定。没有标记不推断程序，不改旧数据。站点按钮仅选择目标页面，不能更换已确定的浏览器程序。

### 节点目录

NodeCatalog 是本机连接能力的视图。订阅更新周期按工作台的当前订阅来源设置，独立于各浏览器的代理选择。定时与主动刷新只替换候选集合。ProxySelection 的引用与浏览器版本不随列表变化。已运行的 BrowserSession 保持自己的出口，未启动配置在节点缺失或无法核实时阻止启动。选择和修改仅允许在停止状态提交。
