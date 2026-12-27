# Catalog 本机图片复制验收

[本机执行规格](../../spec/0001_desktop/0003_local_worker.md) · [P4 计划](../../plan/0001_desktop/0001_browser_worker.md) · [实现](../../../desktop/src/catalog/mod.rs) · [测试](../../../desktop/src/catalog/tests.rs)

## 范围与依据

2026-12-27 核对相邻仓库 `media_workflow`，本地 main 指向 `c5853f664bd0bfb26189d6c4702b7472de5caa7c`。为区分工作区与已提交版本，另列实际读取文件的 SHA-256 前 12 位。

| 路径 | 摘要前缀 | 核对内容 |
|---|---|---|
| `worker/tools/catalog/pull_copy.py` | `f35d953babd7` | MCP 请求头和单项参数 |
| `workflow/biz/handler/catalogmcp/handler.go` | `b63e2d1ab88e` | 每项 data 或 code |
| `workflow/biz/workflow/runtime/worker.go` | `930addf3e063` | 60 秒租约、重领与交付 |
| `workflow/biz/workflow/runtime/images.go` | `41a1c76965af` | PNG、JPEG、GIF，最多 1 MiB 和 1200 万像素 |
| `workflow/biz/workflow/catalogrun/run.go` | `45cd535e400e` | 按主体、工具、请求键查回执，重复键核对输入摘要 |

## 真实 Catalog 联调

2026-12-27 在 Linux 上以 Go 1.26.3 离线构建相邻工作区的 `workflow/cmd/catalog`，在独立临时副本运行。使用全新 PostgreSQL 16.15 容器、内存数据卷和 Catalog 迁移。数据库与 Catalog 均只映射随机回环端口。新建两个一次性可写主体 `test-desktop-<随机值>`、`test-desktop-<随机值>-other` 和专用队列 `pull:test-copy-<随机值>`。结束后已停止服务并清理临时容器和凭据。没有访问在用服务、Chrome、网站或个人凭据。

测试沿用 `workflow/cmd/catalog/runtime_test.go` 的方式，在临时库直接写入一份测试图片定义和单节点发布计划。后续导入、提交、领取、交付和查询通过实际 MCP 端点执行。以下检查全部通过。

| 检查 | 结果 |
|---|---|
| 空队列与主体隔离 | Rust CLI 启动时队列为空。提交后第二主体领取指定 Job 返回 null，读取同一 Job 返回 `not_found` |
| 续租与旧回执 | 测试客户端经 MCP 领取并续租，过期时间更新。在临时库将该租约置为过期，服务拒绝旧回执并返回 `lease_expired` |
| 重新领取 | Rust CLI 的 `--worker-once` 重领同一操作，`operation_id` 保持不变，`lease_id` 更新，`reconcile=true` |
| 图片与交付 | Job 状态为 `succeeded`。输出为独立资源，查回的 1×1 PNG 共 70 字节，与输入逐字节相同，SHA-256 前缀为 `fa4b57907ecb` |
| 重送与新任务 | 使用 CLI 归档的请求键、原租约和相同内容经 MCP 重送，返回原输出 ID，库中仍仅有输入和输出两份资源。CLI 又完成一项新 Job，最后一次领取为空 |

## 回环替身复验

5 项 Catalog 测试全部通过。替身使用 Linux 回环 HTTP、随机端口和临时目录。测试主体标签为 `test-owner`，队列为 `pull:test-local`。Rust CLI 的半租期续租和断线恢复由可控时钟及 HTTP 替身覆盖。

```sh
cargo test --locked -p media-desktop --bin media-desktop catalog::tests
```

- 空队列返回 null。领取响应丢失后重新打开日志，复用原申请键。
- 模拟租约只剩 15 秒，先续租再核对 `get_job` 的操作、绑定和输入。取图后按原字节交付。服务端读完回执后断开，下一次调用在原租约到期后仍只重送原键和原内容。收到确认后再查 Job 和输出资源，比较 SHA-256。
- HTTP 401、过期租约、续租被拒、错误能力、损坏图片均阻止交付。非回环地址、共享目录、变更身份或凭据均不能复用待交付回执。
- 重领同一操作时核对输入摘要。相同资源 ID 返回了不同的有效 PNG 时，隔离该操作，不再发送新回执。

## 隔离环境调用样例

先在本机测试 Catalog 准备专用可写主体和仅含 `builtin.copy` 的独立队列。服务端凭据映射负责实际授权。客户端的主体标签用于本机隔离，协议没有回传主体身份，设备名只影响路由。不要使用生产令牌。

```bash
export MEDIA_CATALOG_URL=http://127.0.0.1:18093/mcp
export MEDIA_CATALOG_TEST_SUBJECT=test-owner
export MEDIA_CATALOG_DEVICE=test-local
export MEDIA_CATALOG_STATE_DIR="$HOME/.local/state/media-desktop/catalog-test-local"
# 可选。限定测试任务时设置为实际的规范小写 UUID。
# export MEDIA_CATALOG_JOB_ID=11111111-1111-4111-8111-111111111111
read -rs CATALOG_WORKER_TOKEN
export CATALOG_WORKER_TOKEN
./target/debug/media-desktop --worker-once
unset CATALOG_WORKER_TOKEN
```

仅接受显式 `http://127.0.0.1:<端口>/mcp`。主体和设备名以 `test-` 开头。Linux 入口调用 `/usr/bin/curl`，禁用代理、默认配置及重定向，连接超时 2 秒，单次请求超时 10 秒。凭据仅通过标准输入传给清空环境的子进程。

以下为脱敏的单项领取请求，后续写入各自分配独立请求键。

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "claim_job_step",
    "arguments": {
      "items": [{
        "input": {"binding": "pull:test-local"},
        "request_key": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
      }]
    }
  }
}
```

状态目录须为独占的私有绝对路径，首次使用时为空。令牌、主体、服务地址和队列共同决定范围摘要。领取、续租和交付前先同步 `pending.json`。中断后用相同配置重新执行命令。确认后保留 `confirmed-*.json`，失租或证据不符时保留 `quarantined-*.json`。未确认和隔离文件可能包含测试图片，勿提交或共享。本轮未验证发布流程、真实服务断线注入、生产清理策略、其他平台及正式 WorkerService。
