---
name: site-account
description: 保存用户确认的网站身份及最近一次核验结果
dependencies: [browser-profile]
related_workflow: [account-verification, site-execution]
---

# 站点账号绑定

## 一句话职责

保留用户确认的目标身份，区分“用户想使用豆包甲”和“当前窗口实际登录的是谁”。

## 边界

### 做什么

同一套配置可以同时绑定豆包和 Muse。同一网站的不同账号分属不同配置。确认、核验和撤销都只针对本机的一条绑定。

### 不做什么

网站持有真实账号、登录与额度。Chrome 保存登录资料。[浏览器配置](../0001-browser-profile/browser-profile.md)持有默认代理和运行占用。平台 WorkerBinding 另行授权指定工作区、执行主体、节点版本和目标。网站登录不产生平台授权。

## 能力清单

[SiteAccountService](../../../../../idl/desktop/site_account.proto) 仅向已认证的本机管理端提供以下契约。远端任务没有绑定或换号权限。

| 能力 | 结果 | RPC |
|---|---|---|
| 识别候选身份 | 在当前运行内取得短期确认引用和脱敏提示 | Inspect |
| 确认绑定 | 创建不可换号的本地目标 | Bind |
| 查看、列出 | 查询预期身份引用与最近观察 | Get、List |
| 核验账号 | 保存本次实际观察的匹配结论 | Verify |
| 解除绑定 | 撤销本地目标，保留原调用引用 | Unbind |

## 聚合与不变量

| 聚合根 | 包含对象 | 一致性边界 | 核心不变量 |
|---|---|---|---|
| SiteAccount | 最近的 AccountObservation 值对象 | 一次绑定、核验或撤销 | 绑定后配置、站点和预期身份不变。观察不得覆盖预期身份 |

`account_id` 代表这一次本机绑定，`subject_ref` 代表站点内稳定的账号身份。后者由受信适配器根据可核实的站点身份产生，在同一设备、同一站点跨配置稳定。使用本地不透明代号，不用昵称、头像、明文手机号或登录令牌。站点无法提供可靠证据时仅支持人工访问。

| 事实 | 允许变化 | 限制 |
|---|---|---|
| 绑定 | 首次确认后有效，解除后永久撤销 | 再绑定使用新 ID，即使是同一账号也不继承旧授权 |
| 核验 | matched、signed_out、mismatch、unknown 可随新观察变化 | 已退出、身份不同、无法识别均阻止新提交，不能自动改绑 |
| 展示 | 观察来自已结束的运行则显示待复核 | 已撤销优先。即使显示上次匹配，也要在提交前重新查证 |

有效记录同时满足两个本地唯一性约束。每个配置的同一站点至多一条绑定，同一站点的同一身份至多绑定一个配置。只限制工作台托管范围，不对站点在其他设备的登录作假设。

## 领域事件

无。执行端在操作前读取有效性并核验现场，不能依赖历史通知恢复执行资格。

## 数据模型

### `site_accounts`

[SQLite 定义](../../../../../desktop/migrations/0002_site_accounts.sql)。每个连接启用外键约束，本机表只关联本机 ID。

| 字段 | 类型 | 含义 |
|---|---|---|
| account_id | TEXT | 32 位小写十六进制绑定 ID |
| profile_id | TEXT | 所属配置身份 |
| site_key | TEXT | 已登记站点键，1 至 64 位小写字母、数字、下划线或连字符 |
| subject_ref | TEXT | 本地稳定主体引用，仅用于站点内比对 |
| revision | INTEGER | 初始 1，核验或撤销成功时递增 |
| revoked | INTEGER | 0 有效，1 已撤销 |
| observed_session_id | TEXT | 上次观察所属运行 ID，运行结束后仍可保留 |
| last_observation | TEXT | 最近核验结论 |
| observed_at_ms | INTEGER | 核验时间，UTC 毫秒，只作展示与查证 |

#### 约束与索引

`account_id` 主键，`profile_id` 引用同库 browser_profiles。只对未撤销记录建立 `(profile_id, site_key)` 和 `(site_key, subject_ref)` 两个唯一索引。首次绑定及核验需要当前 running 实例匹配。撤销须在 stopped 时进行。存在有效绑定时禁止配置退役。跨服务 ID 没有外键。

## 能力详细说明

1. **Inspect**　指定配置、运行 ID 和站点键，经适配器核实当前站点和稳定身份，返回临时候选，不写入绑定。未登录、身份无法区分、未知站点或运行变化时拒绝。用户可回到浏览器自行处理。
2. **Bind**　界面生成新绑定 ID，携用户确认的短期候选引用。复查身份后，在一个本地事务内验证运行并新增有效绑定与 matched 观察。并发冲突返回 ALREADY_EXISTS。响应丢失先 Get 原 ID，禁止自动生成新 ID 重试。
3. **Get / List**　按 ID 允许读取已撤销记录，列表只显示指定配置的有效绑定，按站点键排序。展示本地绑定 ID、站点、状态、运行引用和时间。候选确认时的身份提示只在本机短暂显示。
4. **Verify**　用绑定 ID、预期版本和当前运行 ID 核对。成功取得明确结论或无法判断时写入对应观察。目标不同输出 mismatch 且保留预期目标。读写失败或过时的返回不得沿用旧 matched 作放行依据。
5. **Unbind**　确认停止且无待查的相关操作后按版本撤销。撤销不清 Cookie、不抹去其他站点、不替平台改写 WorkerBinding。原目标立即拒绝新任务，旧回执只能按原授权查证。

未认证或非本机管理者拒绝调用。未找到记录返回 NOT_FOUND，版本过期返回 ABORTED，候选过期、运行不符、存在未决操作返回 FAILED_PRECONDITION。单次核验失配属于业务结果。

## 关联关系

- 依赖 [browser-profile](../0001-browser-profile/browser-profile.md) 的配置归属和当前运行身份。
- [本机执行角色](../../BOUNDARY.md)按绑定 ID 使用已确认目标，禁止跨站或切换身份重投。
- 参与[人工登录与核验](../../workflow/0002-account-verification/account-verification.md)及[站点操作](../../workflow/0003-site-execution/site-execution.md)。
- [术语](../../CONTEXT.md)包括 SiteAccount、AccountObservation、BrowserSession。
