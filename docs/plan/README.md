# 桌面端开发计划

| 计划 | 关联规格 | 首次记录 | 最近更新 | 进度 |
|---|---|---|---|---|
| [浏览器管理与本机执行](0001_desktop/0001_browser_worker.md) | [配置与启停](../spec/0001_desktop/0001_browser_profile.md) · [站点账号](../spec/0001_desktop/0002_site_account.md) · [本机执行](../spec/0001_desktop/0003_local_worker.md) | 2026-12-27 | 2026-12-27 | [独立 Chrome 与站点身份替身](../review/desktop/browser-session/README.md)、[Catalog 图片交付](../review/desktop/catalog.md)及[恢复替身](../review/desktop/recovery.md)均已验收。正式站点身份与自动生成待验证 |
| [桌面工作台改版](0001_desktop/0002_workspace.md) | [界面规格](../spec/0001_desktop/0004_workspace.md) | 2026-12-27 | 2026-12-27 | 已完成，[查看界面验收](../review/desktop/workspace/README.md) |
| [扩展与侧边栏](0001_desktop/0003_extensions.md) | [CookieBridge](../spec/0001_desktop/0005_embedded-browser.md#cookiebridge) | 2026-12-27 | 2026-12-27 | [桌面端 Linux 已验收](../review/desktop/extensions/README.md)，另两端及原插件平台联调待验收 |
| [代理节点](0001_desktop/0004_proxy-refresh.md) | [Clash](../spec/0001_desktop/0006_proxy-refresh.md) | 2026-12-27 | 2026-12-27 | [Linux 订阅更新、启动核对和出口隔离已验收](../review/desktop/proxy-refresh/README.md)，其他平台待测 |
| [Muse 多图视频](0001_desktop/0005_muse-video.md) | [站点操作](../spec/0001_desktop/0007_muse-video.md) | 2026-12-27 | 2026-12-27 | [Linux 多图准备及站内确认](../review/desktop/muse-video/README.md)，其他平台待测 |
| [Infra 登录和配对](0001_desktop/0006_infra.md) | [连接规格](../spec/0001_desktop/0008_infra.md) | 2026-12-29 | 2026-12-29 | Linux 临时 HTTPS 和 Chromium 已通过首次配对、重启、解绑及注销 |

每次验收在对应清单项记录提交号和证据。改动业务规则时先同步领域设计和规格，再更新计划。
