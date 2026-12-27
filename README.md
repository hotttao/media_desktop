# Media Desktop

独立的 Rust 桌面工程，为 media_workflow 的本地 Worker 提供工作台。[方案与选型](../media_infra/docs/spec/0013_desktop-browser-worker.md#desktop-framework)保存在相邻的 media_infra 仓库。

[领域地图](docs/ddd/CONTEXT-MAP.md) · [对象与职责](docs/ddd/desktop/BOUNDARY.md) · [业务术语](docs/ddd/desktop/CONTEXT.md) · [实现规格](docs/spec/README.md) · [开发计划](docs/plan/README.md)

目前可在中文窗口新建、查看、编辑和退役浏览器配置。重启后保留名称和默认出口。其他窗口先保存时，当前窗口保留草稿，供用户重新读取和核对。退役记录不再列出，磁盘资料保留，原 ID 不能复用。

P1 只管理配置。保存时不会创建 Chrome 目录或启动浏览器，也不会连接 Clash、登录网站或领取工作流任务。窗口顶栏的「重新检测」仅检测本机通信。

[P1 窗口演示、并发冲突与验收结果](docs/review/desktop/browser-profile/README.md)

## 启动

在 Linux 上准备 [Rustup](https://rust-lang.org/tools/install/)、C 链接器、Make、Git 和 Python 3（测试使用其标准库中的 SQLite 3.37 或更新版本）。使用当前 stable 工具链，包含 rustfmt 和 Clippy。图形模式还需要 X11 或 Wayland 会话和中文字体。本机验证使用 Debian、Rust 1.101.0、X11 与 Noto Sans CJK。

```sh
make install-hooks
make build
make smoke
make run
```

首次构建需要下载 Cargo.lock 中的依赖。使用 Rustup 默认安装路径时，Makefile 会自动找到 Cargo。没有图形环境时执行 `make smoke` 即可，成功会打印 `Serving media-desktop`、端口和耗时。日常开发运行 `make check`。

## 数据目录与默认出口

图形应用启动时在用户私有的数据目录下创建 `desktop.sqlite3`。Linux 默认为 `$XDG_DATA_HOME/media_desktop`，未设置时使用 `~/.local/share/media_desktop`。可通过 `MEDIA_DESKTOP_DATA_DIR` 指向独立的绝对路径，使用新目录或仅当前用户可访问的目录（Unix 权限 0700）。使用前备份已有数据。未知库版本或迁移失败会停用管理功能，健康检查仍可用。无界面的 `make smoke` 不会建库。

没有节点目录时可以保存直连配置。选择 Clash 需要在数据目录下提供 `nodes.json`，重启应用生效。以下为测试示例，名称与端口应当对应本机实际的独立监听。

```json
[
  {"node_ref":"node-a","name":"节点一","listener":"127.0.0.1:18101"},
  {"node_ref":"node-b","name":"节点二","listener":"127.0.0.1:18102"}
]
```

键、名称和监听地址分别唯一，监听只接受回环 IP 与非零端口。节点键使用 1 至 128 个 ASCII 字母、数字、下划线或连字符。禁止在文件中填写凭据。目录无效时停用代理选项，之前保存的引用保留并标为失效，用户可以重新选择。连通性、节点归属核对和 Chrome 启停留到 P2 验收。

## 从一次调用读代码

1. [进程入口](desktop/src/main.rs)把只读健康检查与[管理服务](desktop/src/management.rs)放在不同的回环端口。每次启动生成新的随机凭证，仅在进程内传给管理客户端。
2. [Iced 窗口](desktop/ui/src/profiles.rs)异步调用[管理客户端](desktop/biz/shared/client/browser_profile/src/lib.rs)，请求超时 3 秒。结果不明时按原 ID 查询。
3. [Volo 接口](idl/desktop/browser_profile.proto)经[管理端鉴权](desktop/biz/handler/browser_profile/src/lib.rs)后进入[应用服务](desktop/biz/service/browser_profile/src/lib.rs)。[领域规则](desktop/biz/domain/browser_profile/src/lib.rs)校验名称、代理、版本和占用，[SQLite 仓储](desktop/biz/dal/repo/browser_profile/src/lib.rs)负责事务、条件更新和并发控制。
4. [管理回环测试](desktop/tests/profiles.rs)覆盖鉴权、端口隔离、跨连接写入争用、重启读取和退役保留。[健康探针测试](desktop/tests/loopback.rs)独立验证只读服务。

## 开发入口

- [AGENTS.md](AGENTS.md) 定义开发顺序和验收要求。
- [架构规则](harness/contributing/architecture.md)包含 Cargo 依赖方向和检查范围。
- [程序设计与配置](harness/contributing/program-design.md)、[IDL](harness/contributing/idl.md)、[错误与日志](harness/contributing/logging.md)、[测试与提交](harness/contributing/unit-test.md)约束新功能。
- [仓库与评审约定](harness/contributing/repository.md)说明文档、代码生成与根目录命令。
