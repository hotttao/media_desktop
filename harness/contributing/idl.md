# Volo gRPC 与 Protobuf

协议源放在 `idl/desktop/<name>.proto`，使用 proto3、`package desktop.<name>;` 和 `option go_package = "desktop/<name>";`。每项声明独占一行，参见 [health.proto](../../idl/desktop/health.proto)。本机纯 gRPC 协议无需 Hertz HTTP 路由、双重注解和 Swagger。

1. 先定义请求、响应和方法语义。新增字段使用新编号，删除字段时保留编号和名称。已有方法保持兼容。
2. 运行 `make idl`。[build.rs](../../internal/volo_gen/build.rs)按文件名顺序编译协议到 Cargo 的 OUT_DIR。只提交 IDL、生成配置及依赖锁文件，不提交生成物。当前无需单独安装 protoc 或 volo-cli。
3. 在 handler 和 shared/client 做协议转换，service、workflow、domain、policy、ui 均不能依赖 volo-gen。主入口通过适配器启动服务。
4. 在 `desktop/tests` 补充客户端与服务端的真实本机往返测试，检查成功、错误码和退出行为。

现有 HealthService.Check 是项目内的只读探针。空名称和 media-desktop 返回进程版本，其他名称返回 NOT_FOUND。此接口与平台 Worker 领取、续租和回执分离。
