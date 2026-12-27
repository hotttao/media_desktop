# Media Desktop

独立的 Rust 桌面工程，为 media_workflow 的本地 Worker 提供工作台。[方案与选型](../media_infra/docs/spec/0013_desktop-browser-worker.md#desktop-framework)保存在相邻的 media_infra 仓库。

[领域地图](docs/ddd/CONTEXT-MAP.md) · [对象与职责](docs/ddd/desktop/BOUNDARY.md) · [业务术语](docs/ddd/desktop/CONTEXT.md) · [实现规格](docs/spec/README.md) · [开发计划](docs/plan/README.md)

现在可以启动中文窗口，看到本机服务版本、监听地址和 RPC 往返时间。点击「重新检测」会发起一次新请求。关闭窗口时同步停止本机服务。当前版本不读取 Chrome 用户资料、不连接 Clash 或外部网站，也不领取工作流任务。

新增的业务 IDL 与本地 SQLite 定义用于评审和契约测试。管理接口未注册，程序不会自动建库。

## 启动

在 Linux 上准备 [Rustup](https://rust-lang.org/tools/install/)、C 链接器、Make、Git 和 Python 3（测试使用其标准库中的 SQLite 3.37 或更新版本）。使用当前 stable 工具链，包含 rustfmt 和 Clippy。图形模式还需要 X11 或 Wayland 会话和中文字体。本机验证使用 Debian、Rust 1.101.0、X11 与 Noto Sans CJK。

```sh
make install-hooks
make build
make smoke
make run
```

首次构建需要下载 Cargo.lock 中的依赖。使用 Rustup 默认安装路径时，Makefile 会自动找到 Cargo。没有图形环境时执行 `make smoke` 即可，成功会打印 `Serving media-desktop`、端口和耗时。日常开发运行 `make check`。

## 从一次调用读代码

1. [进程入口](desktop/src/main.rs)启动本机服务，绑定系统分配的回环端口。图形和无界面两种入口复用相同的出站客户端。
2. [Iced 窗口](desktop/ui/src/lib.rs)用异步任务触发[客户端](desktop/biz/shared/client/health/src/lib.rs)，超时为 3 秒。客户端把生成类型转换为本地报告或错误。
3. [CloudWeGo Volo](https://github.com/cloudwego/volo) 通过 [Protobuf 定义](idl/desktop/health.proto)生成两端代码。[Handler](desktop/biz/handler/health/src/lib.rs) 将检查请求交给[服务](desktop/biz/service/health/src/lib.rs)，再映射为 gRPC 响应。
4. [回环测试](desktop/tests/loopback.rs)验证真实传输、未知服务和关闭后的请求失败。

该 RPC 用来验证 Rust 工程和通信链路。工作流接入仍按 media_workflow 的 local_pull 契约推进。回环地址允许同机进程访问，当前服务只读进程状态，不提供浏览器控制命令。

## 开发入口

- [AGENTS.md](AGENTS.md) 定义开发顺序和验收要求。
- [架构规则](harness/contributing/architecture.md)包含 Cargo 依赖方向和检查范围。
- [程序设计与配置](harness/contributing/program-design.md)、[IDL](harness/contributing/idl.md)、[错误与日志](harness/contributing/logging.md)、[测试与提交](harness/contributing/unit-test.md)约束新功能。
- [仓库与评审约定](harness/contributing/repository.md)说明文档、代码生成与根目录命令。
