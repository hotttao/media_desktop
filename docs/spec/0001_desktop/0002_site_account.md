# 站点身份与登录核验实现规格

[站点账号领域](../../ddd/desktop/domain/0002-site-account/site-account.md) · [人工登录与核验](../../ddd/desktop/workflow/0002-account-verification/account-verification.md) · [协议](../../../idl/desktop/site_account.proto) · [表定义](../../../desktop/migrations/0002_site_accounts.sql)

## 用户操作与边界

用户在配置 A 的可见 Chrome 中自行登录豆包甲和 Muse 丙，在配置 B 登录豆包乙。工作台按配置列出站点与核验结果。点击确认绑定前显示当前配置、站点和可区分的脱敏身份。登录、验证码与站点授权由用户直接在页面完成。工作台不收集这些输入，不读取日常 Chrome 资料。

管理方法只能通过[独立本机管理通道](0001_browser_profile.md)调用，先验证管理会话。工作流任务不能创建、修改或解除绑定。site_key 必须命中已登记的站点适配器，拒绝任意网址、脚本和浏览器调试指令。站点仅能显示昵称、身份来源不可靠或适配器未验收时，只允许人工访问。

## Rust 组件与调用路径

| 目录 | 责任 |
|---|---|
| `desktop/ui`、`desktop/biz/shared/client/site_account` | 展示临时候选、当前绑定和最后一次核验时间。客户端转换 Volo 类型并保留业务错误含义 |
| `desktop/biz/handler/browser_profile/src/accounts.rs` | 校验管理身份并转换请求。Get、List 进入服务，其余调用按是否需要外部证据选择编排或本地服务 |
| `desktop/biz/workflow/account_verification` | 依次调用配置与账号服务，协调页面读取、确认、重新核验、占用释放。只通过注入的接口访问站点 |
| `desktop/biz/service/site_account`、`desktop/biz/domain/site_account` | 单绑定用例、不可变身份与核验结论。配置仅按 ID 关联，不引入同层依赖 |
| `desktop/biz/dal/repo/site_account` | 在本地写事务内同时校验配置现状和账号版本，维护唯一性 |
| `desktop/src`、`desktop/biz/shared/client/<adapter>` | 装配受控页面适配器、候选引用存储与时钟。按站点注册实现，公共流程不按站点名称分支 |

两个管理服务在同一个 handler crate 内分别注册，共用鉴权和回环端口。服务、仓储和客户端各自独立。站点核验经受管 Chrome 的私有管道，只读指定站点顶层页面中明确的当前账号控件。先按来源筛选页面，执行前再在隔离环境校验一次来源。无可信 ID、多页歧义、跳转或控件不匹配时无法确认。候选只显示末四位，持久化主体引用为站点和 ID 的 SHA-256 摘要。它仍是敏感标识，只保存在本机。

2026-12-27 已验证本机模拟页面和真实 Chrome。豆包和 Muse 的正式账号控件没有稳定性证据。可直接使用手动登录，身份识别失败不代表已登出，也不能据此授权 Worker。

## 持久化与身份规则

每个连接启用 SQLite 外键。`site_accounts` 引用同库 `browser_profiles`。每次绑定都生成新 account_id。站点实际身份先由受信适配器核实，再变成本机、本站内稳定的 subject_ref。不能以可变昵称或展示头像推断身份。subject_ref 不回传 UI 或工作流。

| 字段 | 类型及含义 |
|---|---|
| account_id、profile_id | TEXT，32 位小写十六进制。前者为主键，后者为本地配置引用 |
| site_key、subject_ref | TEXT，站点键限 1 至 64 位小写字母、数字、下划线或连字符。主体引用非空，二者与所属配置均不可更改 |
| revision、revoked | INTEGER，初始 1 和 0。更新版本递增，撤销后不可再次更新 |
| observed_session_id | TEXT，核验时的运行 ID，重启后继续保留历史记录 |
| last_observation、observed_at_ms | TEXT 结论及 INTEGER 类型的 UTC 毫秒时间。初次必须 matched |

仅有效记录有两组唯一键，分别是 `(profile_id, site_key)` 和 `(site_key, subject_ref)`。并发绑定由数据库约束裁决。同名主体在不同网站可独立绑定。撤销释放两组唯一键，旧 account_id 永不复用。

## SiteAccountService

| 方法 | 入参 | 结果及处理 |
|---|---|---|
| Inspect | profile_id、session_id、site_key | 在指定 running 实例核对页面来源与稳定主体。返回 Candidate 的 observation_ref、masked_label，不写业务表 |
| Bind | account_id、observation_ref | 核实候选属于当前管理会话，再次读取同一站点身份。与候选相同才写入新绑定 |
| Get | account_id | 可读取已撤销绑定，用于查证旧请求 |
| List | profile_id | 返回该配置未撤销的 accounts，按 site_key 升序 |
| Verify | account_id、expected_revision、session_id | 核实指定运行中的实际身份。写入最近结论、时间、运行 ID 和新版本 |
| Unbind | account_id、expected_revision | 配置已停止且无相关待查操作时撤销。保留原观察与登录资料 |

Bind、Get、Verify、Unbind 返回 SiteAccount。字段为 account_id、profile_id、site_key、revision、revoked、observed_session_id、last_observation、observed_at_ms。不得在错误或日志中附带完整身份、网页正文或凭据。

## 一致性与失败

1. 候选仅保存在进程内，关联管理会话、配置、运行、站点、观察主体和截止时间。建议有效期两分钟，使用可注入时钟。用户确认期间不持有页面操作槽或数据库事务。取消、过期、完成或管理会话退出后失效。
2. Bind 重新取得操作槽，发现页面切号、导航或运行变化时清除候选。A1 在本地写事务内复查 running 和 session_id，再插入绑定。确认回应丢失先 Get 原 account_id，不换 ID 重试。
3. Verify 读取有效绑定，在事务外核验。A2 对原绑定 ID、预期版本、当前配置运行做条件写入。明确同一账号为 matched，明确未登录为 signed_out，已登录其他账号为 mismatch，页面无法判断为 unknown。后面三类都是业务结果。数据库失败或过时回报不允许继续操作。
4. 撤销与配置退役必须在本地写事务中检查相互约束，不能以 UI 上次展示代替。撤销不退出网站或自动变更平台授权。账号解绑后，旧执行目标立即停止接新任务。
5. 参数错误返回 INVALID_ARGUMENT，找不到绑定或配置返回 NOT_FOUND，唯一键冲突返回 ALREADY_EXISTS，旧版本返回 ABORTED，候选无效、运行不符或不能撤销返回 FAILED_PRECONDITION。页面服务暂时失联时阻止放行，不沿用旧的 matched。

## 界面验收

重启后旧观察展示为待复核。甲切换到乙时显示身份不符，仍保留甲为原目标。两个窗口并发确认同一个站点身份时只产生一条绑定。解除豆包绑定后 Muse 仍保留，配置在所有有效绑定解除前不可退役。使用受控站点替身覆盖这些场景，不需要真实账号或网站额度。
