# 桌面端实现规格

[桌面领域地图](../ddd/CONTEXT-MAP.md) · [跨仓库方案评审与豆包实测](../../../media_infra/docs/spec/0013_desktop-browser-worker.md)

| 实现范围 | 首次记录 | 最近更新 | 可验收的结果 |
|---|---|---|---|
| [浏览器配置与启停](0001_desktop/0001_browser_profile.md) | 2026-12-27 | 2026-12-27 | 先验收配置增删改查，再独立验收进程、节点与异常恢复 |
| [站点身份](0001_desktop/0002_site_account.md) | 2026-12-27 | 2026-12-27 | 人工确认身份、重启复查、切号拦截、解除绑定 |
| [本机执行与交付](0001_desktop/0003_local_worker.md) | 2026-12-27 | 2026-12-27 | 本地替身及 Catalog 图片联调边界，真实站点接单条件另列 |

[开发计划与验收点](../plan/0001_desktop/0001_browser_worker.md)

三份规格只约束 `desktop`。配置管理与健康检查已可运行，详见[P1 验收记录](../review/desktop/browser-profile/README.md)。启停、站点操作与工作流接单尚未接入。
