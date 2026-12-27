# Muse 多图视频实施计划

[规格](../../spec/0001_desktop/0007_muse-video.md) · [流程](../../ddd/desktop/workflow/0004-muse-video/muse-video.md)

- [x] P1　核对已登录 Muse 页面、图像入口、文本控件和站点限制，确定可验证边界。
- [x] P2　实现侧栏本地选图、预览、排序、校验和视频指令，覆盖草稿与文件生命周期。
- [x] P3　接入站点操作。覆盖仅目标页面授权、冲突、重复操作和中途失败，避免将图片发往其他会话。
- [x] P4　更新工作台入口、使用手册和验收记录。在 Chromium 上验证真实扩展，运行 Rust 及扩展回归。

设计提交 `40361f6` · 实现提交 `c1dd719` · [验收步骤、界面与待验范围](../../review/desktop/muse-video/README.md)
