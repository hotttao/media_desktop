# Rust 架构与分层

沿用 [media_infra 的架构规则](../../../media_infra/harness/contributing/architecture.md)。Rust 用 Cargo workspace 管理进程、协议、工具和各层，依赖方向由 [archcheck](../src/main.rs)校验。桌面进程同时装配 UI、本机服务和客户端。

## 分层

目录相对仓库根。每个 `<name>` 对应一个 crate，跨 crate 只能依赖表内列出的工作区层。尚无实际用例的层暂不建空目录。

| 目录 | 责任 | 允许的工作区依赖 |
|---|---|---|
| `desktop` | 解析参数、管理进程生命周期、装配依赖 | ui、handler、workflow、service、dal、client、shared |
| `desktop/ui` | 界面消息、展示状态、触发异步请求 | client、shared |
| `desktop/biz/handler/<name>` | 协议校验、请求转换、错误映射 | service、workflow、generated、shared |
| `desktop/biz/workflow/<name>` | 跨对象编排、外部副作用、恢复和补偿 | service、policy、domain、shared |
| `desktop/biz/service/<name>` | 单一用例的编排与事务边界 | domain、policy、shared |
| `desktop/biz/policy/<name>` | 只根据传入事实作决定 | domain、shared |
| `desktop/biz/domain/<name>` | 对象、不变量、事件、仓储接口 | 无 |
| `desktop/biz/dal/repo/<name>` | 持久化适配器 | domain、shared |
| `desktop/biz/shared/<name>` | 跨业务通用工具 | 无 |
| `desktop/biz/shared/client/<name>` | 出站协议和超时、传输错误转换 | generated、shared |
| `internal/volo_gen` | 编译生成 Protobuf 客户端和服务端 | 无 |
| `harness` | 仓库检查工具 | 无 |

禁止同层 crate 互调。业务层定义所需的抽象，由入口负责注入实现。Rust 的 trait 一致性规则要求至少一个类型或 trait 属于实现所在 crate。接入外部客户端时，可用入口中的本地包装类型实现 workflow 声明的端口，避免反向依赖。UI 通过自有消息类型与客户端交互。

## 检查范围

- SQLite 驱动 `rusqlite` 仅允许在 DAL 引用。入口负责数据目录、JSON 节点目录和管理会话随机数，客户端生成配置 ID。工作流用 UUID 生成一次性运行身份和候选引用。入口用 ring 生成按站点区分的主体摘要。仅入口可用工作区已锁定的 serde_yaml 读取本机受信的 Clash Verge 配置及用户明确启用的当前 HTTPS 订阅。远程文档限制大小，只取节点数据。配置内容不得进入 RPC、日志、数据库或持久化节点目录。Infra 授权入口用 url 编码查询参数和核对精确来源。Catalog 入口用 base64、image、chrono 和 uuid 处理图片、租约及请求键。工作流的隔离恢复测试允许 serde、serde_json 和 tempfile。tempfile 仅用于入口、工作流和 DAL 的测试依赖。

- [依赖矩阵](../src/layers.rs)按清单路径区分工作区包，按真实包名限制外部依赖。Cargo metadata 同时列出改名、可选、特定平台、开发和构建依赖。未登记目录、工作区外的路径依赖、越层和同层依赖均失败。
- [源码检查](../src/source.rs)解析各业务 crate 的 src。禁止用 `#[path]`、`include!` 或符号链接挪入其他层源码。入站和出站适配器不能通过 `pub use` 转出类型。新增对外类型应由本层定义。
- Rust 编译器与 Clippy 检查未使用的私有代码和常规错误。依赖图检查无法代替代码评审。宏展开、公开签名中间接泄露的类型、标准库 I/O 副作用及公开但无人调用的 API 仍需人工检查。
- 新增 crate 时注册根工作区，继承 workspace 的 edition、version、publish 与 lints。增加外部依赖前说明使用层与必要性，修改矩阵并补正反测试。生成协议包的 lint 配置单独维护。
