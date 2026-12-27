---
name: browser-lifecycle
description: 独占启动和停止 Chrome，崩溃后查证原实例
participants: [desktop, browser-profile, Mihomo, Chrome]
domains: [browser-profile]
---

# 浏览器启停与恢复

## 一句话说明

用户启动配置 A 时，工作台锁定该配置的资料和出口。只有核实本次 Chrome 实例后才能供站点核验使用。

## 触发与结果

| 项目 | 内容 |
|---|---|
| 触发 | 用户执行 Start、OpenSite、Stop，或桌面进程启动时恢复未释放的占用 |
| 前置条件 | 本地用户已通过管理端校验，目录属于其受管根，管理请求携带配置 ID 和版本 |
| 成功结果 | 开始运行时保存 running，停止时确认旧进程退出并回到 stopped |
| 失败结果 | 确定未启动可释放。是否占用不明时保留原运行 ID 并停止派发 |

## 执行时间线

```mermaid
sequenceDiagram
    actor U as 本机用户
    participant A as 桌面编排
    participant P as 配置仓储
    participant M as 节点目录与监听
    participant C as 操作系统与 Chrome
    U->>A: Start(profile_id, expected_revision, site_key)
    A->>P: T1 BEGIN 比较版本和 stopped，预留 session_id，写 starting COMMIT
    A-->>U: 已受理，返回 starting 与版本
    A->>C: 独占托管目录并核实原占用
    opt 选择 Clash
        A->>M: 复核 node_ref 对应的回环监听和节点
        M-->>A: 匹配或不可用
    end
    alt 出口可用且占用已核实
        A->>C: 持锁复核 T1 仍有效，仅启动一次
        C-->>A: 进程归属、目录和就绪结果
        A->>P: T2 BEGIN 仅本次 starting 可写 running 或 uncertain COMMIT
    else 确认未启动且目录空闲
        A->>P: T2 BEGIN 写 stopped 并释放运行 ID COMMIT
    else 原占用无法证明
        A->>P: T2 BEGIN 保留运行 ID，写 uncertain COMMIT
    end
    U->>A: Stop(profile_id, session_id, expected_revision)
    A->>P: T3 BEGIN 拒绝新操作，写 stopping COMMIT
    A-->>U: 已受理，返回 stopping
    A->>C: 串行等待启动动作结束，核实实例并请求正常退出
    C-->>A: 已释放或超时
    A->>P: T4 BEGIN 同运行写 stopped 或 uncertain COMMIT
```

## 步骤说明

入口负责识别本机管理用户。编排层按配置串行化启动、停止和恢复，进程适配器在产生外部副作用前持有跨进程互斥锁，重新检查运行 ID 和阶段。数据库事务内不等待浏览器、网络或用户。多个工作台进程不能仅靠各自的内存锁判断独占。

启动时只接受应用保留的目录和允许的启动参数。节点不可用时禁止回退到直连或修改全局代理。出现停止与启动交错时，若进程尚未创建则取消启动，已创建则收尾并退出。迟到的就绪通知不能将 stopping 改回 running。停止前冻结新操作，已发生的站点副作用按原调用查证，不以关窗推断任务取消。

## 状态与不变量

[BrowserProfile](../../domain/0001-browser-profile/browser-profile.md)独占运行状态。用户关闭单个标签或 RPC 连接断开均不释放目录。手动退出或崩溃时，确认浏览器进程及目录锁已释放才可从 running 回到 stopped。失联期间阻止改代理、删除和再次启动。

## 关键参数与一致性边界

| 参数或事务 | 来源与使用 | 保证 |
|---|---|---|
| profile_id、expected_revision | 当前用户读取的配置快照 | 两次启动竞争，只有一次 T1 条件更新成功 |
| session_id | 编排层为每次预留生成新 ID | T2 到 T4 只更新原占用。进程号本身不足以证明归属 |
| T1 / T2 | 预留占用 / 记录查证结果 | 创建目录、节点校验、进程启动发生在两次提交之间 |
| T3 / T4 | 关闭准入 / 记录退出结果 | 已有调用的查证与关闭 Chrome 在事务外进行 |

## 幂等、重试与补偿

OpenSite 取得同一配置的操作锁，核对版本和运行身份后激活目标页或新建标签，不创建其他运行。Start、Stop 的重试先 Get。版本未变且未受理才可按原版本重发。启动恢复扫描全部非空运行 ID，在互斥锁内核对原进程、目录和配置。已无进程且可证明无未完成的启动动作才释放。仍有原实例时，无法可靠继续控制就标记 uncertain，提示用户正常关闭后再复核。恢复不会再次拉起 Chrome，也不通过进程号强杀。

## 权限与失败

| 情形 | 处理 |
|---|---|
| 本机管理授权不足、任意路径或端点 | 在写入前拒绝。工作区身份和执行凭证不能替代本机管理权 |
| T1 后崩溃、启动超时或 T2 失败 | 从持久占用恢复，先查原实例，再决定释放或保留 |
| T3 后窗口断开、退出超时 | 继续查证原运行，未确认退出保持占用 |
| 晚到通知、过期停止命令 | 运行 ID 或版本不匹配则忽略旧通知，拒绝旧命令 |

## 结果事件

无独立领域事件。状态以配置快照为准。上层只能在当前实例可用并完成站点核验后申报相应操作。
