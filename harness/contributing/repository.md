# 仓库与评审

根目录 Makefile 提供 install-hooks、idl、build、run、worker-once、smoke 和 check。服务代码、IDL、生成入口和检查工具分别在 desktop、idl、internal 和 harness。Cargo.lock 进入版本控制，target 只存构建产物。

跨仓库决策继续维护在 [media_infra 的桌面 Worker 评审稿](../../../media_infra/docs/spec/0013_desktop-browser-worker.md)。后续桌面独有方案在本仓库 docs/spec 下按四位序号加下划线创建并更新 README.md，先写建议和实际例子，再写备选、取舍、验证和待确认项。后续结论回填原文，编号与日期规则沿用 [media_infra 仓库规范](../../../media_infra/harness/contributing/repository.md)。

按领域对象分步交付，先验证单对象用例，再进入跨对象调用。若涉及上游现有公开协议或表结构，优先保持兼容，确需变化在 docs/diff 记录影响、依据及兼容策略。
