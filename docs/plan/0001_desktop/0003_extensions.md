# 浏览器扩展实施计划

[规格](../../spec/0001_desktop/0005_embedded-browser.md#cookiebridge) · [领域](../../ddd/desktop/domain/0001-browser-profile/browser-profile.md) · [运行流程](../../ddd/desktop/workflow/0001-browser-lifecycle/browser-lifecycle.md)

- [x] P1　配置值对象、迁移、管理协议。验证四种组合、旧配置、并发和重启。
- [x] P2　独立 MV3 侧栏与外部 CookieBridge 的加载器。使用本地无权限测试包检查两包隔离、草稿、清空、权限与失败提示。
- [x] P3　配置表单、站点入口与运行核验，依赖前两步。验证错版本、未启用和浏览器失败互不混淆。
- [x] P4　隔离浏览器验收，核对三端实现范围，在 Linux 实测、文档和回归。不操作真实账户或生产服务。

P1 至 P4 对应实现 `10e7ac7`，领域与规格见 `8f15033`、`b1688eb`。[截图、测试命令及验收范围](../../review/desktop/extensions/README.md)记录 Linux 实测。Windows、macOS 真机验收和兼容的 CookieBridge 发布包联调仍待完成。原插件直连平台的需求见 media_infra 的 `edcb0a0`，本计划不包含服务端开发。

- [x] P5　工作台 `6dda673`、CookieBridge `017ab0c`。[查看实测](../../review/desktop/extensions/README.md#快速找到两个扩展)。验证原插件工程的桌面构建、旧配置上的新建入口、真实扩展列表和两个弹出界面，不改旧配置或启用会话同步。
