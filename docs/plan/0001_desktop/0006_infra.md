# Infra 登录与配对验收

2026-12-29 · [实现规格](../../spec/0001_desktop/0008_infra.md)

1. 使用本地替身验证授权回调、用户隔离、超时和注销。
2. 在现有启动副本验算摘要，测试来源不符、内容篡改和关闭清理。未启用的配置不登记。
3. 接入 Iced 登录和配对按钮。私有临时 Chromium 仅连接本地测试服务，检查首次手动批准、重启重连、解绑与退出。
4. 回归 make check、make smoke 及扩展测试，按平台记录未验收项。

## 2026-12-29 Linux 验收

- [启动方式](../../../README.md#在桌面登录-infra)和[联调测试](../../../desktop/src/management/tests.rs)。本机临时 HTTPS、隔离测试用户、系统打开程序替身和 Chromium 独立资料。测试登录后新建 A，只启用 CookieBridge，等待双方配对请求，明确批准，检查扩展确实加载并已连接。再次打开管理页不重复登记，关闭后重启自动连接。解绑并关闭后检查桌面注销回执。
- `make check`、`make smoke`、`make check-extension` 和 `make smoke-extension` 在 Linux 通过。真实网站、macOS、Windows、正式发布包及系统凭据库存储未验收。
