# 浏览器操作、跨平台扩展与工作台内嵌方案

**2026-12-27 · 扩展已在 Linux 验收，CEF 暂缓**　[现有布局](0004_workspace.md) · [浏览器生命周期](0001_browser_profile.md) · [站点身份](0002_site_account.md) · [早期选型和豆包实测](../../../../media_infra/docs/spec/0013_desktop-browser-worker.md)

## 调整后的建议

**保留可见独立窗口，需加载扩展时使用 Chromium，暂缓 CEF。** 上一版把网页放进 Iced 右侧列为首要目标。补充需求更重视后续操作是否省事、用户是否能像平时一样操作网页，以及网站会不会识别出自动化。嵌入解决窗口布局，仍需单独解决操作可靠性。保留原窗口可以沿用当前配置、登录资料、代理和 Chrome 原生输入、上传、弹窗、视频播放。轻量主要指减少开发和分发成本，多账号运行仍会占用各自的 Chrome 资源。

### 用户怎么操作

1. 用户选「工作账号 → 豆包」。已有对应标签就切回，没有就打开。豆包和 Muse 仍可共用同一配置，第二个豆包账号使用另一配置。登录是否有效由网站决定。
2. 建议工作台在本地展示本次素材、可复制的提示词和结果导入入口。用户在 Chrome 原生页面选素材、核对模型和权益、提交，选择下载好的文件交回工作台。该流程无需识别网页控件，网页改版后仍可使用。导入时核对任务归属和文件，人工导入不代表已经核实指定模型。
3. 本次已把本地任务草稿放进 [Chrome 侧边栏](https://developer.chrome.com/docs/extensions/reference/api/sidePanel)。这样页面和任务同窗并排，主窗口仍由 Chrome 管理。用户点击扩展打开侧栏，展示当前配置的草稿。[Muse 多图视频](0007_muse-video.md)由用户单独触发并授权目标网站。扩展需安装和维护，可通过 [Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging) 连接受限的本机辅助进程。每份配置单独配对，禁止把本机管理凭证、通用浏览器控制权或其他配置的任务交给扩展。仅管理普通浏览器时无需扩展。

## 跨平台扩展交付

目标平台为 Windows、macOS 和 Linux。以下方案只作用于用户选择交给工作台管理的浏览器，日常 Chrome 不改动。区分浏览器程序、扩展代码和浏览器资料。A、B 可共用同一份程序和同一版本扩展，A、B 的启用状态、站点授权、本地扩展数据和账号绑定仍各自独立。A 内增加 Muse 标签无需再装一份扩展，新增网站权限另行确认。

### 普通用户的选择

- **默认保留系统 Google Chrome，扩展可选。** 工作台的打开站点、复用资料和切换标签已通过[私有管道](../../../desktop/src/browsers/pipe.rs)完成。若用户需要侧栏，可为当前配置打开[商店安装页](https://support.google.com/chrome_webstore/answer/2664769?hl=zh-Hans)，每份独立资料首次单独确认。正常重启复用安装，[常规更新由 Chrome 管理](https://developer.chrome.com/docs/extensions/develop/concepts/extensions-update-lifecycle)。升级涉及[新增敏感权限](https://developer.chrome.com/docs/extensions/develop/concepts/permission-warnings)时可能暂停启用。用户移除后不强制装回。
- **若所有新配置都必须自动带上扩展，优先验证应用管理的独立 Chromium。** 用户一次选择默认扩展清单并查看权限。桌面程序管理一份可信的 Chromium 和可随产品分发的扩展目录，各配置启动时按选项加载，继续使用独立浏览器窗口。建议先验证自有侧栏扩展。第三方扩展须分别核对分发许可、来源与更新方式，不能假定任意商店扩展都能打包。旧 Chrome 配置保留原引擎和资料。新引擎新建资料、重新登录。
- **代价。** [Chromium 团队的说明](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/1-g8EFx2BBY)指出从 137 起，正式品牌 Chrome 移除 `--load-extension`，Chromium 保留该加载能力。启动加载按每次启动处理，不依赖首次持久安装。具体发行构建需逐平台验收。自带 [Chromium 构建](https://www.chromium.org/getting-involved/download-chromium/)需要负责分发许可、包体、内核安全更新、媒体兼容和版本回滚。[Chrome for Testing](https://developer.chrome.com/docs/automation-and-testing/chrome-for-testing)与[实验性调试加载接口](https://github.com/ChromeDevTools/devtools-protocol/blob/master/pdl/domains/Extensions.pdl)只考虑用于测试。

### 为什么不统一走系统安装

[Chrome 外部扩展安装规范](https://developer.chrome.com/docs/extensions/how-to/distribute/install-extensions)区分三个系统。下表只描述普通 Chrome 的外部安装入口，不涉及企业策略。

| 平台 | 外部安装方式 | 用户体验 |
|---|---|---|
| Windows | 注册表指向 Chrome 网上应用店 | 需要确认启用 |
| macOS | 外部扩展配置文件指向 Chrome 网上应用店 | 需要确认启用 |
| Linux | 外部扩展配置文件，可使用商店、自托管或本地 CRX | 支持自动安装，但需核实安装范围，不能默认只命中工作台资料 |

系统级安装可能影响用户日常浏览器，首版不采用。[由组织管理的 Chrome](https://support.google.com/chrome/a/answer/6306504?hl=zh-Hans)另有管理员统一安装策略，范围由组织策略决定。工作台创建单独的数据目录不等同于获得企业管理权限。

### 平台适配与验收

- Rust 入口负责查找浏览器、建立私有通道、配置独占与恢复、检查扩展版本和权限。扩展清单只接受受信来源，启用范围对用户可见。若配置需要扩展，启动时核对扩展 ID、版本和当前配置配对，区分浏览器已启动与扩展可用。扩展不可用时仍可手动访问站点。
- [浏览器入口](../../../desktop/src/browsers/pipe.rs)在 Linux 和 macOS 上通过文件描述符传递私有管道，Windows 上由系统 Windows PowerShell 启动子进程，传递[两个继承句柄](https://github.com/chromedp/chromedp/blob/main/docs/decisions/2026-10-04-the-pipe-works-on-windows.md)，检查 [Windows 资料目录锁](https://github.com/chromium/chromium/blob/main/chrome/browser/process_singleton_win.cc)。[代理核验](../../../desktop/src/browsers/proxy.rs)按平台选择系统 curl。Windows 与 macOS 仍需在对应操作系统构建和验收，Linux 的进程残留恢复策略不能推及两者。
- 每个平台分别验收 A、B 冷启动、A 打开两个站点、重启、禁用、升级、回滚、断连和故障恢复。确认 B 没有读到 A 的任务或登录状态，日常 Chrome 未收到安装提示或策略变更。首要决策是是否将“新配置无需逐个安装扩展”列为硬要求。若只是为了管理浏览器，沿用无扩展路径即可。

<a id="cookiebridge"></a>

## CookieBridge 按浏览器启用

[采集需求与服务分工](../../../../media_infra/docs/human/0022_crawler/0001_crawler.md) · 2026-12-27 · 以本节末尾的实施规格为准。当前范围是桌面端与浏览器扩展的交互。采集服务由服务端独立部署，用户电脑无需运行采集后端。

### 建议

把 CookieBridge 放在「浏览器设置 → 扩展」下。新建、编辑浏览器时都能看到。新配置与历史配置默认关闭。例子中只给 A 开启，B 保持关闭。下次启动 A 时加载经过审核的版本，B 仍按原配置运行。关闭 A 时保留开关选择，扩展运行状态随浏览器退出而失效。

| 位置 | 需要呈现的信息 | 由谁确认 |
|---|---|---|
| 配置编辑页 | 是否启用、支持的浏览器、来源、版本和站点权限 | 用户选择并保存，沿用 BrowserProfile 的版本冲突检查 |
| 浏览器详情 | 已关闭、下次启动生效、等待连接、已加载、不可用及原因 | 当前 BrowserSession 核对扩展身份、版本与本次连接 |
| 站点账号 | 打开抖音或小红书、扫码后核对账号、选择授权、单独撤销 | SiteAccount 记录本人确认的站点身份。站点登录和采集授权分别展示 |
| 采集任务 | 当前用户可选的账号、获准用途、有效期和失效原因 | 采集服务确认。工作台不根据插件在线推定可以采集 |

### 启动、连接和退出

1. **保存。** 每份浏览器配置保存自己的选择。首项只列 CookieBridge，不开放任意脚本、安装地址或扩展路径。改动需要重启时，提供「下次启动生效」。正在使用的浏览器不强制退出，未实际停用期间仍提示插件正在运行。
2. **启动。** 自动加载优先验证应用管理的独立 Chromium。所有已选配置共享只读扩展包，数据随各自的浏览器资料隔离。校验来源、版本和完整性，新增权限重新征得同意。继续使用系统 Chrome 的旧配置保留资料。只有存在受支持的安装渠道并由用户确认后才启用，不能自动加载时提前提示。禁止改动用户日常浏览器的策略。
3. **确认。** 建议由扩展通过 [Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging) 与桌面应用附带的小型辅助程序交换状态。它按需启动，无需用户另装服务。只允许受信的扩展 ID。A、B 使用同一扩展 ID，首次关联需用户在对应配置和扩展两端确认，一次性关联请求绑定本次运行并超时失效。重启后重新核对所属配置，拒绝旧运行消息和重复关联。连接只传版本、授权状态和错误类别，不传站点 Cookie、管理令牌、验证码或任意浏览器指令。
4. **授权。** 用户在网站完成扫码，再按站点和用途确认。优先对照[抖音开放平台的扫码授权](https://developer.open-douyin.com/docs/resource/zh-CN/dop/develop/sdk/web-app/web/permission)，仅开放获批范围。网页登录、扩展识别到站点、服务端已授权分别核实。小红书独立评估。切换站点账号时保留旧任务原目标并暂停复核，不把旧授权转给新账号。
5. **退出或撤销。** 断连后允许重新连接，未核实前不展示「已加载」。停用扩展后复查实际状态，原先手工安装的副本仍启用时提示用户处理。服务端授权提供独立的撤销入口，即使插件未在线也能操作。撤销未确认时标明待确认，后续重连不得自动恢复已撤销的授权。

### 现有插件能否直接使用

[当前清单](../../../../../gitee/media_crawler/MediaCrawlerPro-CookieBridge/extension/manifest.json)是 Manifest V3，版本 1.2.0。实际后台只接受回环地址，且保存连接会尝试同步多个站点。与本需求的差异包括用户无需部署本机后端、只授权选定站点、需要回报本次浏览器状态。现有版本未声明 Native Messaging 权限。建议先用只回报版本和状态的测试扩展验证桌面集成，在授权范围、[分发许可](../../../../../gitee/media_crawler/MediaCrawlerPro-CookieBridge/LICENSE)及权限收敛明确前，不将现有包默认分发或启用。若无法获准分发，独立实现只负责引导站点授权与展示状态的扩展。

### 验收顺序

- 配置层用 A 开、B 关验证保存、重启、旧版本冲突和默认值。浏览器层在 Windows、macOS、Linux 分别验证加载成功、错误版本、连接超时、插件被禁用和重启恢复。所有场景均确认普通浏览器仍可用。
- 两份配置都开启时验证错连、迟到消息和撤销。使用模拟站点和虚构身份，验证 A 只授权抖音时，A 的小红书及 B 的抖音均不可用。日志和状态消息不得包含真实登录资料。
- 待确认可分发的扩展版本和站点允许的授权范围，再按站点验收授权与撤销。首次验收不以登录真实账号、上传凭据或发起采集为前提。

### 桌面端实施规格（2026-12-27）

- [扩展选择](../../ddd/desktop/domain/0001-browser-profile/browser-profile.md)随浏览器配置写入。SQL 迁移 0003 在 browser_profiles 增加 side_panel 和 cookie_bridge 两列，严格布尔，默认零。保留原有版本、停止态、占用和退役约束。迁移验证旧库升级和重开。
- 在 browser_profile.proto 中增加 Extensions { side_panel, cookie_bridge }。BrowserProfile 第 7、8 字段为 extensions 和 extension_state。Create、Update 分别追加第 4、5 个可选消息，旧调用创建默认关闭、更新保留。运行状态 Off、Pending、Ready、Unavailable 只在读模型合成。沿用管理鉴权，不下发任意扩展目录。新增 douyin、xiaohongshu 两个固定打开入口，仅供登录，不接入身份探测。
- [启停](../../ddd/desktop/workflow/0001-browser-lifecycle/browser-lifecycle.md)通过独占实例的私有管道检查扩展页，沿用配置和运行身份，替代前述 Native Messaging 配对提议。仅认可随程序发布的固定版本与所选组合。优先使用受管 Chromium，原资料不跨内核迁移。不支持时显示不可用，正常浏览仍可用。
- **按用户确认拆成两个 Manifest V3 包。** 内置 Media Desktop 侧栏使用 Chrome Side Panel API，点击工具栏按钮展开，提供站点入口、可复制提示词和可清空的本地草稿。原 CookieBridge 由 MediaCrawlerPro 独立交付，单独的扩展 ID、权限、数据、图标和升级周期。由它直接连接 media_infra，桌面端和侧栏都不代理该连接。桌面端保留抖音、小红书登录入口。去掉早期合并方案的本机使用意向，不把它当作原版插件或授权。
- **按包核验，互不阻塞。** 通过本机环境指定可信的 CookieBridge 构建目录，不随桌面程序分发第三方源码。只支持经审核的受限权限版本，旧版 1.2.0 涉及全站点会话访问和本地旧服务，显示不兼容。按本次运行检查两个包的独立标识、版本和加载情况。两者都选、仅一项通过时，在第 8 字段分别用 SidePanelOnly、CookieBridgeOnly 表示。只启用一项时该项通过仍为 Ready。缺包、错包和失败均不显示成已授权。不实现插件到平台的通信。
- 桌面入口负责组装、验证和进程生命周期。界面只经已有管理客户端操作，配置表不保存插件内容。见[实施计划](../../plan/0001_desktop/0003_extensions.md)和[验收记录及兼容条件](../../review/desktop/extensions/README.md)。

### 首次发现扩展（2026-12-27）

BrowserProfile 第 9 字段 engine 仅用于展示已有的浏览器类型，旧客户端可忽略。实测旧配置固定于系统 Chrome，两个开关均关闭，运行时原入口只有「已关闭」。增加「新建扩展浏览器」快捷入口，预填独立配置和两个开关，提交前可修改或取消。普通新建与旧配置继续默认关闭。浏览器运行中可点「查看扩展」打开固定的 `chrome://extensions/`，不接受任意网址，不向浏览器发送登录数据。未运行时允许直连配置直接启动扩展管理页，配置代理时先沿用原站点入口验证出口。

由原 CookieBridge 项目提供单独的桌面构建，使用其图标、站点列表和样式，仅提供手动打开七个站点的入口，明确显示平台未接入。不会打包原 1.2.0 的后台、旧服务地址或权限。桌面端先认显式指定的构建目录，否则查找可执行文件旁的 `cookiebridge/`，任何来源均走同样的清单和启动核验。按需在本机准备构建，不把第三方资源提交到桌面工程。

### 系统 Chrome 的扩展提示（2026-12-30）

当现有配置的 `engine` 为 Chrome 且已勾选任一扩展时，启动适配器跳过自动加载。配置页和首页直接说明限制，停止时不再提示下次生效，运行时不再引导用户重复登录或核对插件摘要。原有的扩展管理页仍可查看。受管 Chromium 和未确定内核的配置保留原流程。

「按此设置新建」打开一个新 ID 的创建草稿，预填名称、出口、网站选择和扩展开关。名称最多 80 个字符。取消不写入，提交复用 Create 和原有内核选择逻辑，使用前应安装受管 Chromium。不同内核使用独立目录，不共享登录资料、配对、站点绑定或运行状态。相比直接改原目录的内核标记，单独登录可避免跨内核打开同一资料。

## 网站自动化与 Worker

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

- 验证独立窗口加浏览器侧栏是否满足日常操作。若必须留在 Iced 内，再考虑下列两项。
- 内嵌版是否接受新建内嵌配置时重新登录一次，旧配置继续在系统 Chrome 中使用？建议接受，保留已有资料。
- 内嵌版是否要求完全不依赖 XWayland？建议分别记录工作台窗口与 CEF 宿主的实际后端，先在现用桌面验收，不能将 XWayland 成功记为原生 Wayland 已通过。
