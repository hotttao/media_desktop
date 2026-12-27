# 浏览器内嵌到工作台

**2026-12-27 · 待评审，仅方案**　[现有布局](0004_workspace.md) · [浏览器生命周期](0001_browser_profile.md) · [站点身份](0002_site_account.md) · [早期选型和豆包实测](../../../../media_infra/docs/spec/0013_desktop-browser-worker.md)

## 建议和使用场景

可以把网页放在右侧，保留 Rust、Iced 和现有三栏布局。建议先用 **CEF（Chromium Embedded Framework）离屏渲染**验证豆包，原有配置继续打开系统 Chrome。两种方式分别使用独立资料目录。若必须原样沿用已登录的系统 Chrome，优先保留外部窗口。

用户选「工作账号」，点「打开豆包」后，右侧从概览切换到可直接操作的网页。再点 Muse，增加一个站点标签。左侧切到「个人账号」时，右侧恢复该配置自己的页面。账号列表、站点标签和网页之间的关系如下。

| 浏览器列表 | 右侧标签 | 登录资料和网络 |
|---|---|---|
| 工作账号 A | 概览、豆包甲、Muse 丙 | A 独占资料目录，两个站点共用 A 的代理，各自登录 |
| 个人账号 B | 概览、豆包乙 | B 独占另一目录，独立选择直连或节点 |

工具栏始终显示当前浏览器名称、真实站点域名、前进、后退和刷新。切换时先清空旧画面，再显示目标页，防止把账号甲的内容短暂显示在乙名下。切回概览只隐藏网页，关闭标签只关闭这一页，「关闭浏览器」才停止整个配置。正在执行的任务单独显示占用状态，人工接管前先让自动操作停在可核实的位置。

## 为什么不能照搬旧项目

- 旧项目 `doubao-studio-me@7eeb7b6` 的 [BrowserPanel](../../../../doubao-studio-me/src/components/BrowserPanel.tsx#L700) 动态创建 Electron `webview`，先设置[平台和账号对应的持久分区](../../../../doubao-studio-me/main/ipc/accounts.ts#L43)，再加载网页。它切换的是应用内的视图。[Electron 官方](https://www.electronjs.org/docs/latest/api/webview-tag)已不建议新项目采用这个标签。
- 当前 `media_desktop@6c36f57` 通过[私有管道](../../../desktop/src/browsers/pipe.rs#L65)启动系统 Chrome。Chrome 自己持有窗口、输入焦点和登录资料。当前桌面会话报告为 Wayland，这不能证明每个窗口都运行在原生 Wayland 下。[X11 的窗口重挂](https://manpages.debian.org/bookworm/libx11-doc/XReparentWindow.3.en.html)只适用于相容的 X 窗口。[Wayland 的跨进程父子关系](https://wayland.app/protocols/xdg-foreign-unstable-v2)主要解决顶层窗口的层叠与定位，不能据此把任意 Chrome 窗口裁进面板。[CEF 的原生 Wayland 嵌入议题](https://github.com/chromiumembedded/cef/issues/2804)也需跟踪。
- 本项目隔离的单位是浏览器配置。若按「网站 × 账号」直接复制旧项目的分区方式，会拆散原本希望共用浏览器和代理的两个网站。

## 备选和取舍

| 路线 | 收益 | 成本与结论 |
|---|---|---|
| **Iced + [cef-rs](https://github.com/tauri-apps/cef-rs) 离屏渲染，优先验证** | 真正的 Chromium 网页留在右侧，保留现有 Rust UI，不依赖重挂系统窗口 | 要处理输入法、弹窗、文件、渲染和更新。内嵌版首次需重新登录 |
| 系统 Chrome 独立窗口 | 现有登录资料、代理、浏览器更新和控制管道都可沿用 | 继续作为稳定入口，无法在右侧直接操作 |
| 系统 Chrome + [CDP 画面传输](https://github.com/ChromeDevTools/devtools-protocol/blob/master/pdl/domains/Page.pdl) | 可以预览原会话 | `Page.startScreencast` 是实验接口，要另做输入、文件对话框和弹窗交互。只适合考虑任务预览 |
| [Electron WebContentsView](https://www.electronjs.org/docs/latest/api/web-contents-view) + Rust 服务 | 接近旧项目，原生承载网页，减少自行转发输入的工作 | 需重写 Iced 外壳，重新设计进程间鉴权，增加 Electron 运行时。若离屏交互不过关再比较 |
| [Tauri 3 的 CEF 运行时](https://v3.tauri.app/develop/cef/) | 有 Rust 桌面框架和 Chromium 集成 | 官方文档仍标 Alpha，切换仍涉及界面重做。[Tauri 2 默认 WebView](https://v2.tauri.app/reference/webview-versions/) 在 Linux 使用 WebKitGTK，需重新验证站点和自动化 |

## 推荐方案的边界

1. **一个已启动配置一个 CEF 宿主进程。** 需要时才启动。每个宿主单独管理 Chromium 子进程、[资料根目录](https://github.com/chromiumembedded/cef/blob/master/include/internal/cef_types.h)与消息循环。豆包和 Muse 用同一份持久 [RequestContext](https://github.com/chromiumembedded/cef/blob/master/include/cef_request_context.h)，各自有页面。这样可以按进程指定代理，某一宿主故障时单独恢复。代价是多开时的内存开销，需与同样数量的系统 Chrome 对比。
2. **明确两种资料的归属。** 原型只用新建临时配置。若正式支持两种运行方式，建议创建时固定，旧记录按系统 Chrome 解释，另行评审本机配置字段及兼容迁移。不让 CEF 打开现有 Chrome 目录，不搬运 Cookie，不从旧绑定推断已登录。某个网站不接受内嵌登录时，用户仍能选择独立 Chrome。不得静默换引擎或自动重发任务。按[已有唯一约束](0002_site_account.md)，迁移同一网站身份前先核实旧任务、原绑定和解除条件。
3. **渲染和输入只在本机传递。** CEF 通过 [OnPaint](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h) 提供画面，宿主和 Iced 通过仅双方可访问的共享内存传最新帧，私有通道传递输入、焦点和视口变化。按配置、运行和页面校验归属，丢弃过期帧和事件。网页有焦点时，输入直接转发到目标页，禁止记录按键、剪贴板、登录画面和验证码。允许用户核对第三方登录弹窗来源，网页不获得本机管理权限。
4. **网络和自动化沿用业务规则。** 启动前继续核验 Mihomo 监听与节点。仅在所选宿主设置[固定代理](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md)，代理失败不降级直连。用 [CEF 的 DevTools 接口](https://github.com/chromiumembedded/cef/blob/master/include/cef_browser.h)接入受控页面，重新验证[顶层来源、隔离执行环境和稳定身份](../../../desktop/src/browsers/site.rs)。当前管道协议和目标页选择逻辑不能直接套用。UI 只处理呈现和交互，管理命令仍经 Volo。画面、键盘输入和调试命令均不进入工作流 RPC。
5. **退出和异常恢复。** 保留配置独占及运行标识。宿主退出时重新确认该配置的进程、资料锁和未决任务，不能直接沿用系统 Chrome 的锁文件判断。证据不足时继续阻止重开和换代理。保留 Chromium 沙箱，发布前明确谁负责内核安全更新与回滚。

属于 `media_desktop` 的 BrowserProfile 管理配置和出口，BrowserSession 负责一次运行及占用，SiteAccount 记录指定站点的预期身份。标签和视口是本机展示状态。无需新增平台服务，也不改变 `media_workflow` 的派发和交付契约。正式站点自动执行仍按[原验收条件](0003_local_worker.md)单独决定。

## 验证依据和后续验收

本次只核读两份源码、会话类型和上游文档。[cef-rs 的离屏示例](https://github.com/tauri-apps/cef-rs/blob/dev/examples/osr/src/main.rs)包含 Linux 路径，使用 winit 和 wgpu。当前 [Iced 构建](../../../Cargo.toml#L33)用 Tiny Skia。示例能说明技术路径，尚未证明本机输入、性能或豆包登录可用。

| 顺序 | 验证方式 | 通过条件 |
|---|---|---|
| 1. 单页交互 | 先用本机测试页，分别记录 Wayland 和 X11/XWayland。测试缩放、中文组合输入、候选框定位、复制粘贴、焦点、弹窗、[上传](https://github.com/chromiumembedded/cef/blob/master/include/cef_dialog_handler.h)和[下载](https://github.com/chromiumembedded/cef/blob/master/include/cef_download_handler.h) | 在右侧独立完成操作，切换账号后无旧画面、无串键 |
| 2. 豆包最小闭环 | 新建内嵌测试配置，由本人在豆包网页登录，正常退出并重启，测试输入和本地样片播放，不提交生成 | 能再次进入有效会话。核实视频画面和声音。[H.264 与 AAC 支持](https://www.chromium.org/audio-video/)受内核构建影响，须按实际发行包验收 |
| 3. 隔离和恢复 | 本机两站点、两套配置、两条可核实代理，切换、断开代理、结束单一测试宿主，复查只读身份 | 同配置共享出口，不同配置不串身份。代理故障无直连，异常恢复不重复提交 |
| 4. 成本 | 同机对比一套和三套配置的空闲内存、播放 CPU、输入延迟、切换速度及包体 | 若软件渲染卡顿，评估 GPU 合成。若输入、登录、媒体或隔离仍不合格，保留独立 Chrome，再评估替代外壳 |

## 待确认

- 首版是否接受新建内嵌配置时重新登录一次，旧配置继续在系统 Chrome 中使用？建议接受，保留已有资料。
- 首版是否要求完全不依赖 XWayland？建议分别记录工作台窗口与 CEF 宿主的实际后端，先在现用桌面验收，不能将 XWayland 成功记为原生 Wayland 已通过。
