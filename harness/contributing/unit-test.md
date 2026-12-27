# 测试与提交

`make check` 在当前工作区依次执行内存 SQLite 约束测试、rustfmt 校验、架构规则、Clippy 和工作区测试。可用 `cargo test --locked -p health-service` 聚焦单个 crate。界面状态测试只驱动消息，领域和应用测试通过传入的时钟、存储和站点替身控制结果，避免依赖真实时间、全局可变状态和外部网络。

`make smoke` 使用独立的回环随机端口验证一次完整调用，不启动窗口。集成测试应覆盖未知服务、服务停止及重试。人工验收 `make run` 时，检查中文、初始状态、重新检测和关闭后进程退出。

首次克隆执行 `make install-hooks` 和 `make build`。提交时 [pre-commit](../pre-commit) 从 Git 索引导出临时工作区，在其中格式化并离线执行同一套 `make check`。依赖变更后先在工作区重新构建。钩子只会回写完全暂存文件的格式化结果。若文件有未暂存编辑且需要重新格式化，钩子会停下，保留索引及工作区原文。

修改架构工具时至少保留一组允许和拒绝的测试。修改提交钩子时在临时 Git 仓库测试完全暂存、部分暂存及检查失败，核对工作区与暂存区的内容。

浏览器扩展改动还需执行 `make check-extension`。使用 Node.js 22 或更新版的内置测试工具，无需安装 npm 依赖。具备图形环境时，设置 `MEDIA_DESKTOP_CHROMIUM` 指向可信 Chromium 并运行 `make smoke-extension`。临时资料中只打开空白页和测试扩展，禁止改用真实 CookieBridge 连接、用户配置或真实站点。此项不纳入无界面提交钩子。
