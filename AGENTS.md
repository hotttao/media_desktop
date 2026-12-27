# Media Desktop 开发约定

先读 [架构](harness/contributing/architecture.md)和[程序设计](harness/contributing/program-design.md)。涉及协议、失败路径或测试时，分别读 [IDL](harness/contributing/idl.md)、[错误与日志](harness/contributing/logging.md)、[测试与提交](harness/contributing/unit-test.md)。

- 服务边界与框架选型见 [0013](../media_infra/docs/spec/0013_desktop-browser-worker.md)。变更方案按[仓库规范](harness/contributing/repository.md)归档。
- 先找既有机制和配置，再决定是否新增抽象。先做单个对象的简单用例，跨对象流程进入 workflow。一次围绕一个可验收的对象或基础设施变更，单独提交。
- IDL 是 RPC 契约源。修改后执行 `make idl`。不得手改或提交生成代码。UI、业务和适配器的职责由各自 crate 约束。
- 登录状态留在用户选择的独立浏览器目录。禁止提交个人配置、凭据、浏览器资料、临时下载和实际调用记录。常规验收使用本地替身，不能消耗网站额度。
- 完成前运行 `make check` 和 `make smoke`。提交前用 `harness/pre-commit` 检查暂存快照。说明已验收范围和未验证平台。
