# 桌面端实现规格

[桌面领域地图](../ddd/CONTEXT-MAP.md) · [跨仓库方案评审与豆包实测](../../../media_infra/docs/spec/0013_desktop-browser-worker.md)

| 实现范围 | 首次记录 | 最近更新 | 可验收的结果 |
|---|---|---|---|
| [浏览器配置与启停](0001_desktop/0001_browser_profile.md) | 2026-12-27 | 2026-12-29 | 配置增删改查、按浏览器选择首页网站、启停与恢复 |
| [站点身份](0001_desktop/0002_site_account.md) | 2026-12-27 | 2026-12-27 | 人工确认身份、重启复查、切号拦截、解除绑定 |
| [本机执行与交付](0001_desktop/0003_local_worker.md) | 2026-12-27 | 2026-12-27 | 本地替身及 Catalog 图片联调边界，真实站点接单条件另列 |
| [桌面工作台布局](0001_desktop/0004_workspace.md) | 2026-12-27 | 2026-12-29 | 导航、浏览器切换与按需显示的站点入口 |
| [浏览器操作、跨平台扩展与内嵌评审](0001_desktop/0005_embedded-browser.md) | 2026-12-27 | 2026-12-30 | 系统 Chrome 提示与按原设置新建，侧栏与独立插件加载已在 Linux 验收，[CookieBridge 按浏览器启用](0001_desktop/0005_embedded-browser.md#cookiebridge) |
| [Clash 节点刷新](0001_desktop/0006_proxy-refresh.md) | 2026-12-27 | 2026-12-27 | [本机发现、定时更新订阅与独立出口](../review/desktop/proxy-refresh/README.md) |
| [Muse 多图视频](0001_desktop/0007_muse-video.md) | 2026-12-27 | 2026-12-27 | 多张参考图加提示词，在 Muse 生成一条视频 |
| [Infra 登录和配对](0001_desktop/0008_infra.md) | 2026-12-29 | 2026-12-29 | 登录、首次确认、自动重连及注销 |

[开发计划与验收点](../plan/0001_desktop/0001_browser_worker.md)

以上规格只约束 `desktop`。已验收[配置管理](../review/desktop/browser-profile/README.md)、[浏览器启停及模拟站点身份](../review/desktop/browser-session/README.md)、[本机 Catalog 图片复制](../review/desktop/catalog.md)和[站点调用恢复替身](../review/desktop/recovery.md)。正式站点自动提交仍关闭。
