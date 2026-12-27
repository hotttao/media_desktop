# Muse 多图视频实施计划

[规格](../../spec/0001_desktop/0007_muse-video.md) · [流程](../../ddd/desktop/workflow/0004-muse-video/muse-video.md)

- [x] P1　核对已登录 Muse 页面、图像入口、文本控件和站点限制，确定可验证边界。
- [x] P2　实现侧栏本地选图、预览、排序、校验和视频指令，覆盖草稿与文件生命周期。
- [x] P3　接入站点操作。覆盖仅目标页面授权、冲突、重复操作和中途失败，避免将图片发往其他会话。
- [x] P4　更新工作台入口、使用手册和验收记录。在 Chromium 上验证真实扩展，运行 Rust 及扩展回归。

设计提交 `40361f6` · 实现提交 `c1dd719` · [验收步骤、界面与待验范围](../../review/desktop/muse-video/README.md)

## 设备执行

[跨服务计划](../../../../media_infra/docs/plan/0011_worker-capability-mcp.md)。先验收受限领取及回执，对本地站点替身验证自动执行与失败暂停，再核实真实交付。

- [x] 专用设备按部署授权单次或持续领取。离线 Chromium 覆盖手动和自动流程，Rust 覆盖重领和丢回执。
- [x] 从已授权的真实双图测试消息回读原片，分块回传测试 Catalog，核对视频和来源。[结果与边界](../../spec/0001_desktop/0003_local_worker.md#muse-自动执行)
- [ ] 用实际工作区 OAuth 验收一次从 Agent 发起到原 Job 返回资源 ID 的新任务。
