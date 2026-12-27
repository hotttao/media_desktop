# 浏览器操作与工作台内嵌方案

**2026-12-27 · 待评审，仅方案**　[现有布局](0004_workspace.md) · [浏览器生命周期](0001_browser_profile.md) · [站点身份](0002_site_account.md) · [早期选型和豆包实测](../../../../media_infra/docs/spec/0013_desktop-browser-worker.md)

## 调整后的建议

**先用现有的可见系统 Chrome，暂缓 CEF。** 上一版把网页放进 Iced 右侧列为首要目标。补充需求更重视后续操作是否省事、用户是否能像平时一样操作网页，以及网站会不会识别出自动化。嵌入解决窗口布局，仍需单独解决操作可靠性。保留原窗口可以沿用当前配置、登录资料、代理和 Chrome 原生输入、上传、弹窗、视频播放。轻量主要指减少开发和分发成本，多账号运行仍会占用各自的 Chrome 资源。

### 用户怎么操作

1. 用户选「工作账号 → 豆包」。已有对应标签就切回，没有就打开。豆包和 Muse 仍可共用同一配置，第二个豆包账号使用另一配置。登录是否有效由网站决定。
2. 建议工作台在本地展示本次素材、可复制的提示词和结果导入入口。用户在 Chrome 原生页面选素材、核对模型和权益、提交，选择下载好的文件交回工作台。该流程无需识别网页控件，网页改版后仍可使用。导入时核对任务归属和文件，人工导入不代表已经核实指定模型。
3. 若反复切窗确实影响效率，再评估把任务卡放进 [Chrome 侧边栏](https://developer.chrome.com/docs/extensions/reference/api/sidePanel)。这样页面和任务同窗并排，主窗口仍由 Chrome 管理。用户点击扩展打开侧栏，仅展示本次任务。扩展需安装和维护，可通过 [Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging) 连接受限的本机辅助进程。每份配置单独配对，禁止把本机管理凭证、通用浏览器控制权或其他配置的任务交给扩展。首版无需扩展。

### 网站自动化与 Worker

| 场景 | 建议边界 |
|---|---|
| 豆包网页个人账号 | 先保留人工网页操作。账号核验、站点受理、免费权益和视频合格分别判断。遇到验证、限制或额度不足时停止相应动作，不自动换号或切节点重试 |
| 明确允许网页自动化的站点 | 复用现有受管窗口，按站点封装已验收的操作。用可见控件的名称、角色和页面状态定位，等待目标可操作并核对结果。人工接管前停止写入，恢复时复核身份与任务。无法确认受理时只查原任务，不重复发送 |
| 无人值守视频生成 | 单独评估[火山方舟视频生成 API](https://docs.volcengine.com/docs/ark/video-generation-tutorial?lang=zh)。创建后有独立任务 ID，可查询或接收回调。不假设豆包网页免费权益可抵扣 API 费用，未确认授权和预算前不开通或调用 |

[当前 Rust 控制管道](../../../desktop/src/browsers/pipe.rs)已能管理窗口和站点标签，支持[只读身份探测](../../../desktop/src/browsers/site.rs)，但目前只分发带请求 ID 的响应。复杂操作所需的页面事件、等待条件和中断恢复仍需设计。如果允许自动操作的站点增多，可对比直接扩展 Rust 适配器与 [Playwright 的定位](https://playwright.dev/docs/locators)及[自动等待](https://playwright.dev/docs/actionability)。同一浏览器只保留一个控制方，避免两套驱动同时操作。首版不引入额外运行时。

### 关于识别与验收

可见窗口让人可以直接操作，无法保证网站将程序操作判为人工。[浏览器标准接口](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/webdriver)允许网页获知某些自动化状态，不能据此推断豆包实际采用了何种判断。[豆包用户协议](https://www.doubao.com/legal/terms)第 5、6 节对第三方工具干扰和内容获取等行为有限制，[账号服务须知](https://www.doubao.com/legal/doubao_account_service_terms)也列出账号安全核验情形。未确认网页无人值守操作获准。验收关注用户能接管、不串账号、不误提交、结果能查证，不以规避识别为目标。

[此前八次实测](../../../../media_infra/docs/spec/0013_desktop-browser-worker.md#doubao-results)未确认任何一次由指定的 Seedance 受理。唯一的 MP4 首帧与参考图不符。没有证据能把结果归因于网站识别了自动化。若继续验证，建议先在同一账号、网络、入口和参数下，由本人手动复现第八轮样例，比较任务卡、进度、用量提示和结果首帧。人工也失败时优先查功能入口与账号权益。人工成功只能证明该路径可用，仍需核对操作差异和站点授权。此次未进行网站提交。

## 原内嵌方案（暂缓）

若必须在 Iced 主窗口内直接操作网页，再评估 **CEF（Chromium Embedded Framework）离屏渲染**。原有配置继续打开系统 Chrome。两种方式分别使用独立资料目录。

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
| **Iced + [cef-rs](https://github.com/tauri-apps/cef-rs) 离屏渲染，暂缓** | 真正的 Chromium 网页留在右侧，保留现有 Rust UI，不依赖重挂系统窗口 | 要处理输入法、弹窗、文件、渲染和更新。内嵌版首次需重新登录 |
| **系统 Chrome 独立窗口，首选** | 现有登录资料、代理、浏览器更新和控制管道都可沿用 | 继续作为稳定入口，无法在右侧直接操作 |
| 系统 Chrome + [CDP 画面传输](https://github.com/ChromeDevTools/devtools-protocol/blob/master/pdl/domains/Page.pdl) | 可以预览原会话 | `Page.startScreencast` 是实验接口，要另做输入、文件对话框和弹窗交互。只适合考虑任务预览 |
| [Electron WebContentsView](https://www.electronjs.org/docs/latest/api/web-contents-view) + Rust 服务 | 接近旧项目，原生承载网页，减少自行转发输入的工作 | 需重写 Iced 外壳，重新设计进程间鉴权，增加 Electron 运行时。若离屏交互不过关再比较 |
| [Tauri 3 的 CEF 运行时](https://v3.tauri.app/develop/cef/) | 有 Rust 桌面框架和 Chromium 集成 | 官方文档仍标 Alpha，切换仍涉及界面重做。[Tauri 2 默认 WebView](https://v2.tauri.app/reference/webview-versions/) 在 Linux 使用 WebKitGTK，需重新验证站点和自动化 |

## 若恢复内嵌评估，CEF 的实现边界

1. **一个已启动配置一个 CEF 宿主进程。** 需要时才启动。每个宿主单独管理 Chromium 子进程、[资料根目录](https://github.com/chromiumembedded/cef/blob/master/include/internal/cef_types.h)与消息循环。豆包和 Muse 用同一份持久 [RequestContext](https://github.com/chromiumembedded/cef/blob/master/include/cef_request_context.h)，各自有页面。这样可以按进程指定代理，某一宿主故障时单独恢复。代价是多开时的内存开销，需与同样数量的系统 Chrome 对比。
2. **明确两种资料的归属。** 原型只用新建临时配置。若正式支持两种运行方式，建议创建时固定，旧记录按系统 Chrome 解释，另行评审本机配置字段及兼容迁移。不让 CEF 打开现有 Chrome 目录，不搬运 Cookie，不从旧绑定推断已登录。某个网站不接受内嵌登录时，用户仍能选择独立 Chrome。不得静默换引擎或自动重发任务。按[已有唯一约束](0002_site_account.md)，迁移同一网站身份前先核实旧任务、原绑定和解除条件。
3. **渲染和输入只在本机传递。** CEF 通过 [OnPaint](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h) 提供画面，宿主和 Iced 通过仅双方可访问的共享内存传最新帧，私有通道传递输入、焦点和视口变化。按配置、运行和页面校验归属，丢弃过期帧和事件。网页有焦点时，输入直接转发到目标页，禁止记录按键、剪贴板、登录画面和验证码。允许用户核对第三方登录弹窗来源，网页不获得本机管理权限。
4. **网络和自动化沿用业务规则。** 启动前继续核验 Mihomo 监听与节点。仅在所选宿主设置[固定代理](https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md)，代理失败不降级直连。用 [CEF 的 DevTools 接口](https://github.com/chromiumembedded/cef/blob/master/include/cef_browser.h)接入受控页面，重新验证[顶层来源、隔离执行环境和稳定身份](../../../desktop/src/browsers/site.rs)。当前管道协议和目标页选择逻辑不能直接套用。UI 只处理呈现和交互，管理命令仍经 Volo。画面、键盘输入和调试命令均不进入工作流 RPC。
5. **退出和异常恢复。** 保留配置独占及运行标识。宿主退出时重新确认该配置的进程、资料锁和未决任务，不能直接沿用系统 Chrome 的锁文件判断。证据不足时继续阻止重开和换代理。保留 Chromium 沙箱，发布前明确谁负责内核安全更新与回滚。

属于 `media_desktop` 的 BrowserProfile 管理配置和出口，BrowserSession 负责一次运行及占用，SiteAccount 记录指定站点的预期身份。标签和视口是本机展示状态。无需新增平台服务，也不改变 `media_workflow` 的派发和交付契约。正式站点自动执行仍按[原验收条件](0003_local_worker.md)单独决定。

## CEF 的验证依据和后续验收

本次只核读两份源码、会话类型和上游文档。[cef-rs 的离屏示例](https://github.com/tauri-apps/cef-rs/blob/dev/examples/osr/src/main.rs)包含 Linux 路径，使用 winit 和 wgpu。当前 [Iced 构建](../../../Cargo.toml#L33)用 Tiny Skia。示例能说明技术路径，尚未证明本机输入、性能或豆包登录可用。

| 顺序 | 验证方式 | 通过条件 |
|---|---|---|
| 1. 单页交互 | 先用本机测试页，分别记录 Wayland 和 X11/XWayland。测试缩放、中文组合输入、候选框定位、复制粘贴、焦点、弹窗、[上传](https://github.com/chromiumembedded/cef/blob/master/include/cef_dialog_handler.h)和[下载](https://github.com/chromiumembedded/cef/blob/master/include/cef_download_handler.h) | 在右侧独立完成操作，切换账号后无旧画面、无串键 |
| 2. 豆包最小闭环 | 新建内嵌测试配置，由本人在豆包网页登录，正常退出并重启，测试输入和本地样片播放，不提交生成 | 能再次进入有效会话。核实视频画面和声音。[H.264 与 AAC 支持](https://www.chromium.org/audio-video/)受内核构建影响，须按实际发行包验收 |
| 3. 隔离和恢复 | 本机两站点、两套配置、两条可核实代理，切换、断开代理、结束单一测试宿主，复查只读身份 | 同配置共享出口，不同配置不串身份。代理故障无直连，异常恢复不重复提交 |
| 4. 成本 | 同机对比一套和三套配置的空闲内存、播放 CPU、输入延迟、切换速度及包体 | 若软件渲染卡顿，评估 GPU 合成。若输入、登录、媒体或隔离仍不合格，保留独立 Chrome，再评估替代外壳 |

## 待确认

- 先验证独立窗口加本地任务卡能否满足日常操作。只有来回切换妨碍操作时才考虑浏览器侧栏。若必须留在 Iced 内，再考虑下列两项。
- 内嵌版是否接受新建内嵌配置时重新登录一次，旧配置继续在系统 Chrome 中使用？建议接受，保留已有资料。
- 内嵌版是否要求完全不依赖 XWayland？建议分别记录工作台窗口与 CEF 宿主的实际后端，先在现用桌面验收，不能将 XWayland 成功记为原生 Wayland 已通过。
