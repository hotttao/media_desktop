# Media Desktop

独立的 Rust 桌面工程，为 media_workflow 的本地 Worker 提供工作台。[方案与选型](../media_infra/docs/spec/0013_desktop-browser-worker.md#desktop-framework)保存在相邻的 media_infra 仓库。

[领域地图](docs/ddd/CONTEXT-MAP.md) · [对象与职责](docs/ddd/desktop/BOUNDARY.md) · [业务术语](docs/ddd/desktop/CONTEXT.md) · [实现规格](docs/spec/README.md) · [开发计划](docs/plan/README.md)

## 配置每个浏览器的首页网站

1. 在左侧选中一个浏览器，运行中先保存网页并点「关闭浏览器」。在「快捷访问」右侧点「管理网站」。新建或编辑浏览器时也能切换到「关联网站」。
2. 勾选想显示的网站，点「保存修改」。可以全部取消。再次点「管理网站」就能恢复入口。选择按浏览器独立保存，不清除网站登录或账号绑定。
3. 默认保留豆包和 Muse。启用 CookieBridge 扩展后还可选抖音、小红书、快手、哔哩哔哩、微博、百度贴吧和知乎，其中抖音和小红书默认勾选。关闭扩展会隐藏这组入口，再次启用时沿用上次勾选。

首页选择只控制工作台的「快捷访问」。站点账号页、扩展弹窗和网站授权仍独立管理。新版首次启动会将本机配置库升级到版本 4，请先退出旧版。

## 登录豆包

1. 运行 `make run`，从左侧选择已有浏览器。首次打开时点「新建浏览器」，输入如「工作账号」的名称，选择直连或已配置的 Clash 节点，点「创建浏览器」。
2. 在右侧「快捷访问」点「打开豆包」。工作台会拉起一个独立的 Chrome 或 Chromium 窗口，在网页中自行完成登录。工作台不接收密码、验证码或 Cookie。
3. 保持当前浏览器选中，点「打开 Muse」，在同一 Chrome 中打开另一个标签页。再次打开已有站点会切到该页。第二个豆包账号需要单独新建浏览器。
4. 点「关闭浏览器」会退出当前浏览器的所有标签页。正常退出工作台也会关闭由它启动的实例。下次仍选原浏览器，Chrome 复用本地资料，登录有效期由网站决定。
5. 按 Ctrl + F 搜索名称或短标识，点列表的筛选图标只看运行中。点击浏览器名称旁的笔形图标编辑。右上角「…」可查看 ID、复制标识或退役。退役需要确认，保留磁盘资料并永久停用该 ID。

[查看工作台界面和键盘操作](docs/review/desktop/workspace/README.md)

「运行中」代表浏览器受工作台控制。「站点账号 → 管理绑定」可尝试只读识别、确认绑定、复核或在关闭后解除绑定。登录不要求先绑定。无法识别时仍可手动使用网站。如果重启后显示「待复核」，请先打开对应站点。只在有明确身份依据时接受绑定，换号不会覆盖旧绑定。正式站点稳定身份与自动生成视频尚未验收。

[浏览器和代理实测](docs/review/desktop/browser-session/README.md) · [早期配置管理验收](docs/review/desktop/browser-profile/README.md)

## 在浏览器里打开侧边栏

1. 启动工作台前准备一个支持加载解压扩展的 Chromium。已安装到标准路径时自动发现。也可以把 `MEDIA_DESKTOP_CHROMIUM` 设为可信 Chromium 可执行文件的绝对路径。关闭旧工作台后运行 `make run`。
2. 回到工作台按 Ctrl + F 展开「搜索浏览器」下方的列表。旧配置未开扩展时，在右侧「浏览器设置 → 扩展」点「新建扩展浏览器」，确认两个开关，点「创建浏览器 → 查看扩展」。也可点工作台左上角的「＋」按需开启。选了代理时先打开站点核对出口。浏览器右上角点拼图形的「扩展程序 → Media Desktop」可展开侧边栏。点图钉可固定图标。
3. 填入标题和提示词，点「保存草稿」。草稿随当前浏览器资料保存在本机，重启后仍在。点「复制」再粘贴到创作网页，提交由本人操作。点「清空」可删除草稿。
4. 停用前先关闭这份浏览器，在工作台「浏览器设置 → 扩展」修改开关。关闭侧栏不会删除草稿，也不改变其他浏览器的设置。

**原有系统 Chrome 资料保留。** 原来用 Google Chrome 登录的配置继续使用原来的资料。打开扩展开关只保存偏好。工作台会提示「系统 Chrome 无法自动加载」，可在首页点「按此设置新建」，确认名称、代理、网站和扩展开关后创建独立配置。新浏览器需要自行登录网站和配对。不要让两个内核共用同一资料目录。历史上显式指定的 `MEDIA_DESKTOP_CHROME` 仍表示系统 Chrome，若要在新配置中优先选择 Chromium，请同时指定 `MEDIA_DESKTOP_CHROMIUM`。

**CookieBridge 是独立的外部插件。** 给需要的浏览器单独打开它。工作台在「快捷访问」提供已勾选的网站入口，授权流程和后续直连 `media_infra` 由原插件负责。[原工程的独立桌面构建](../../gitee/media_crawler/MediaCrawlerPro-CookieBridge/desktop/README.md)提供站点登录入口和可选的 Infra 个人连接。不随桌面仓库分发。把该构建放在可执行文件旁的 `cookiebridge/`，也可将 `MEDIA_DESKTOP_COOKIEBRIDGE_DIR` 设为含 `manifest.json` 的可信构建目录绝对路径。显式配置优先。现有 1.2.0 使用旧本机服务和广泛会话权限，不能通过此版检查。缺包时侧栏仍可使用。启动核验结果与网站是否登录、平台是否授权各自独立。

[查看界面、兼容条件和实测范围](docs/review/desktop/extensions/README.md) · [桌面端规格](docs/spec/0001_desktop/0005_embedded-browser.md#cookiebridge)

## 在桌面登录 Infra

这是[可选的个人连接验证](docs/spec/0001_desktop/0008_infra.md)。默认使用本机模式。平台模式需要可用的系统浏览器、系统 curl、支持解压扩展的 Chromium 和已启用桌面授权的 Infra 服务。

安装后，`make run`、`cargo run -p media-desktop` 和桌面菜单可共用[数据目录](#数据目录与默认出口)下的 `infra.json`。文件包含 `origin`（平台来源）、`cookiebridge_dir`（联网构建的绝对路径）、`cookiebridge_sha256`（审核过的 64 位小写十六进制摘要），无需存储账号或令牌。显式设置 `DESKTOP_INFRA_ORIGIN` 时使用下方整组环境变量。两种配置均缺失时保持离线模式。

窗口标题为「Media Desktop · Infra」时，请先登录，再启动浏览器。代理配置先打开站点核对出口，然后在拼图菜单打开 CookieBridge。若显示「平台未接入」，当前浏览器仍在使用离线包，请关闭它并从联网工作台重新打开。

本机开发网关可用 `DESKTOP_INFRA_ORIGIN=http://127.0.0.1:18000`，CookieBridge 必须按同一地址构建并更新摘要。这是唯一允许的 HTTP 地址，不能改用 localhost、其他端口或尾斜杠。请先确认端口由可信本机服务占用，其他环境使用 HTTPS。

1. 关闭桌面工作台。设置 `DESKTOP_INFRA_ORIGIN` 为审核过的完整来源，例如 `https://infra.example`，不要加末尾斜杠。设置 `MEDIA_DESKTOP_COOKIEBRIDGE_DIR` 为对应来源的 [CookieBridge 桌面构建](../../gitee/media_crawler/MediaCrawlerPro-CookieBridge/desktop/README.md)绝对路径，`MEDIA_DESKTOP_COOKIEBRIDGE_SHA256` 使用该可信构建发布的摘要。可用 `MEDIA_DESKTOP_CHROMIUM` 指定浏览器。首次验证请用独立的 `MEDIA_DESKTOP_DATA_DIR`。
2. 运行 `make run`，检查右上角平台地址，点「登录 Infra」。在系统浏览器中登录并同意授权，3 分钟内返回桌面。桌面只保留本次会话，退出应用或令牌到期须重新登录。
3. 新建直连浏览器 A，单独打开 CookieBridge 开关并保存。点「查看扩展」，在 Chromium 拼图菜单中打开 CookieBridge。核对两边配对码、浏览器名和 Infra 用户后，回桌面点「确认配对」。只检查个人连接，不授予采集权限。
4. 关闭 A，再点「查看扩展」，同一用户及密钥应自动重连。点「解除绑定」停止后续自动连接。点「退出 Infra」撤销桌面和扩展会话，离线时在进程内重试。网站登录仍会保留，请关闭所有网站窗口，换号时新建配置。

已运行的浏览器不会热加载扩展。登录后若没有连接提示，请关闭并重启该配置。摘要、权限或目标来源不符时不加载该插件。测试专用 CA 可通过 `CURL_CA_BUNDLE` 指定，系统浏览器和 Chromium 也需信任此测试服务。

联调测试使用临时 HTTPS 回环服务、临时专用 OAuth 授权程序和测试 Chromium。确认这些环境均已就绪后才运行 `cargo test --locked -p media-desktop --bin media-desktop management::tests::infra_pair_reopen_unbind -- --ignored --exact`。测试自行建立临时资料，只打开扩展管理页。

## 用指定的浏览器在 ChatGPT 生图

1. 选中要使用的浏览器，进入「ChatGPT 生图」。本机创作时输入提示词，可添加 0 至 4 张有序的 PNG、JPEG 或 GIF，每张最多 16 MiB、1200 万像素。点「保存草稿」。从 App 接单时点「领取任务」，核对已锁定的提示词和参考图。
2. 点「确认并打开」，在指定浏览器新开的页面核对站点与账号。本人将提示词和参考图交给网页，自行发送并保存图片。工作台不会向网站自动提交、抓取结果或切到其他浏览器。目标关闭、重启或换号后先核对原操作，避免重复生成。
3. 在工作台选择保存的文件，检查预览后点「确认选图」。本机草稿到此完成。远端任务再点「交付结果」，返回 Media App 查看资源。Workflow 的参考图和交付图只支持 PNG、JPEG，每张最多 1 MiB、1200 万像素。回执只证明本人选图，不能证明网站、账号或模型来源。

### 从 Media App 领取交互式任务

本机创作无需这一步。接单前按 [Workflow 设备说明](../media_workflow/workflow/biz/workflow/runtime/README.md) 和 [App 授权说明](../media_app/deploy/0001_platform/README.md) 为同一托管用户发布 `chatgpt.image`，由一台设备独占 `pull:chatgpt`。令牌只给该主体和队列的 Worker。工作台登录 Infra 和浏览器登录网站均不能代替设备凭据。

在浏览器资料右上角「…」复制完整的 32 位浏览器 ID。退出工作台，使用同一桌面用户和数据目录，在 Bash 中执行下列命令。示例使用本机 Workflow 的回环地址，按部署端口调整。把工作目录留给这一组浏览器、队列和凭据独占。

```bash
(
  export MEDIA_CATALOG_URL=http://127.0.0.1:18093/mcp
  export MEDIA_CATALOG_DEVICE=chatgpt
  export MEDIA_CATALOG_STATE_DIR="$HOME/.local/state/media-desktop/chatgpt-worker"
  install -d -m 700 "$MEDIA_CATALOG_STATE_DIR"
  read -r -p '浏览器 ID ' MEDIA_CHATGPT_PROFILE
  read -rs -p '设备令牌 ' CATALOG_WORKER_TOKEN
  printf '\n'
  export MEDIA_CHATGPT_PROFILE CATALOG_WORKER_TOKEN
  make run
)
```

需要限定任务时在启动前设置 `MEDIA_CATALOG_JOB_ID` 为完整任务 UUID。设备只在主动领取后续租，每 20 秒续租一次。30 分钟后尝试暂停。失租或断线时保留原目录和已选图片，核对任务状态后用「恢复接单」继续原操作。已取消的任务不能再交付。详见[本机交接与恢复](docs/ddd/desktop/workflow/0005-chatgpt-image/chatgpt-image.md)。

## 在 Muse 用多张图生成视频

1. 升级后保存网页内容，退出旧工作台，再运行 `make run`。选中原来登录 Muse 的受管 Chromium，打开侧边栏开关，点击「打开 Muse」。保持已选的 Clash 节点和系统 Clash 正常运行。
2. 在 Muse 首页打开空白输入框，点浏览器拼图菜单里的「Media Desktop → Muse 视频」。选图或拖入 2–8 张 JPG、PNG 或 WebP，每张不超过 8 MB，合计不超过 24 MB。这是侧栏的保护限制。网站实际接受数量及可用额度以页面为准。
3. 用缩略图下的箭头排好顺序，写明每张图的用途。例如「图 1 的陶杯放在图 2 的窗台上，镜头缓慢推近，热气向上飘，竖屏 5 秒」。标题与文字可保存为本地草稿，图片仅在当前侧栏预览。
4. 点「上传并填入 Muse」。首次需允许侧栏访问 `https://muse.ai/*`。此时网站就可能收到素材。等待上传完成，核对图号、内容、登录账号和用量后，在 Muse 网页点击发送。到原对话中查看和下载结果。
5. 若出现冲突、上传不明或页面改版，请先查看网页中的现有内容，避免重复添加。也可以点「复制视频指令」自行粘贴，再手动按顺序补齐图片。移除本地图片不会撤回已上传的内容。

[侧栏界面与实测边界](docs/review/desktop/muse-video/README.md)

## 启动

在 Linux 上准备 [Rustup](https://rust-lang.org/tools/install/)、C 链接器、Make、Git 和 Python 3（测试使用其标准库中的 SQLite 3.37 或更新版本）。使用当前 stable 工具链，包含 rustfmt 和 Clippy。图形模式还需要 X11 或 Wayland 会话和中文字体。打开站点使用 Linux 的 Google Chrome 或 Chromium，可用 `MEDIA_DESKTOP_CHROME` 指向本机可信程序的绝对路径。控制通道使用继承管道，不需要安装 Node.js、WebDriver 或开放调试端口。本机验证使用 Debian、Rust 1.101.0、X11 与 Noto Sans CJK。

```sh
make install-hooks
make build
make smoke
make run
```

首次构建需要下载 Cargo.lock 中的依赖。使用 Rustup 默认安装路径时，Makefile 会自动找到 Cargo。没有图形环境时执行 `make smoke` 即可，成功会打印 `Serving media-desktop`、端口和耗时。日常开发运行 `make check`。

## 数据目录与默认出口

图形应用启动时在用户私有的数据目录下创建 `desktop.sqlite3`。Linux 默认为 `$XDG_DATA_HOME/media_desktop`，未设置时使用 `~/.local/share/media_desktop`。可通过 `MEDIA_DESKTOP_DATA_DIR` 指向独立的绝对路径，使用新目录或仅当前用户可访问的目录（Unix 权限 0700）。使用前备份已有数据。未知库版本或迁移失败会停用管理功能，健康检查仍可用。无界面的 `make smoke` 不会建库。

### 从 Clash Verge 选择节点

1. 让 Clash Verge 加载你的配置。工作台启动时读取一次节点，此后每分钟检查一次。默认使用 Clash Verge 已加载的配置。
2. 在工作台选中一个浏览器。如果正在运行，先点「关闭浏览器」。点最左侧的地球图标「网络代理」，或点「浏览器设置 → 网络代理」。列表超过 8 个节点时可以搜索。
3. 点击节点，在编辑框确认并点「保存修改」。下次点「打开豆包」等站点按钮时生效。新建或编辑浏览器时也能从「网络代理」下拉框选择。点「刷新节点」可以立即重读列表。[查看界面与实测](docs/review/desktop/proxy-refresh/README.md)

**独立更新订阅**　如果 Clash Verge 当前使用 HTTPS 远程订阅，打开「网络代理 → 订阅自动更新」。可选关闭、每小时、每 6 小时或每天。开启后立即下载一次，工作台运行期间按所选周期更新，重新打开应用也会下载一次。「立即更新」强制拉取当前订阅，「刷新节点」检查本机列表与更新是否到期。应用退出时不在后台更新。无需改系统代理或重启 Clash Verge。

工作台只保存更新间隔与来源摘要至私有数据目录下的 `clash-update.json`。订阅内容只在内存中使用。下载超时、内容无效或没有可用节点时保留本次会话内的上次成功结果，5 分钟后重试。首次下载失败时尝试使用本机列表。下载只支持可以直接通过 HTTPS 取得的 Clash YAML 内联节点，忽略远程规则、脚本和分组。订阅切换后需重新启用。自动更新不会续费或恢复已到期的服务。

刷新不切换运行中的出口，不覆盖未保存的表单。读取失败时保留上次列表。节点删除或改名后，原选择仍保留，重新启动前需刷新或重选。若启动时无法核对出口，浏览器不会改走直连。连接登记可能需要几秒，探测预算 12 秒。独立代理在登记前断开时最多重试一次。若界面提示超时或代理不可用，可点「立即更新」后再试，仍失败时请确认该节点可用或重选。

自动发现读取 Clash Verge Rev 数据目录下的 `clash-verge.yaml`。从 `proxies` 里提取独立节点，排除策略组和依赖其他代理的节点。Unix 下存在同目录的 `verge-mihomo.sock` 时，另外通过本机只读接口核对名称。默认位置以外可用 `MEDIA_DESKTOP_CLASH_CONFIG` 和 `MEDIA_DESKTOP_MIHOMO` 分别指定可信配置文件和本机 Mihomo 程序的绝对路径，设置环境变量后重启工作台。

每个使用自动发现节点的浏览器会额外运行一个本机 Mihomo 进程，关闭时释放。各浏览器可以同时选不同节点，无需修改 Clash 的全局策略。启动需要本机 Mihomo 和 curl。节点出现在列表中仅代表本机可以识别，还需在打开站点时核对连接。没有节点时仍可选择直连。

### 手工配置独立监听

如果出口仅来自动态 provider，或已有固定监听，在工作台数据目录放置 `nodes.json`。该文件优先于自动发现，空数组表示清空列表。文件内容更新后点「刷新节点」即可。以下为测试示例，名称与端口应当对应本机实际的独立监听。

```json
[
  {"node_ref":"node-a","name":"节点一","listener":"127.0.0.1:18101"},
  {"node_ref":"node-b","name":"节点二","listener":"127.0.0.1:18102"}
]
```

键、名称和监听地址分别唯一，监听只接受回环 IP 与非零端口。节点键使用 1 至 128 个 ASCII 字母、数字、下划线或连字符。禁止在文件中填写凭据。目录格式无效时保留上次列表，启动时重新核对文件。每个 listener 都要是独立的本机 HTTP 或 mixed 监听，绑定到固定的具体节点。name 要和 Mihomo 实际连接链的出口名称一致。手工配置的监听由你在 Mihomo 中维护。

例如，在你维护的 Mihomo 配置中，两个节点存在时可给它们分配不同入口。以下仅展示 listeners 部分。

```yaml
listeners:
  - { name: studio-a, type: http, listen: 127.0.0.1, port: 18101, proxy: 节点一 }
  - { name: studio-b, type: http, listen: 127.0.0.1, port: 18102, proxy: 节点二 }
```

在同一私有应用目录中放置 `mihomo.json`，例如 `{"address":"127.0.0.1:9090"}`。地址为本地控制器。控制器启用密钥时，在这个私有文件中另设 `secret` 字段并将文件权限设为 0600。不要提交该文件。地址、端口均按自己的实际设置填写。依赖 `/usr/bin/curl`。启动前只向目标站点发起 CONNECT 探测，通过本机控制器核对实际连接与出口。核对失败不打开浏览器。直连配置不需要这两个文件。

若浏览器状态待确认，请先手动关闭对应 Chrome，稍后刷新。不要删除资料、锁文件或重建配置来替代恢复。工作台验证启动时刻的映射。外部修改代理、监听或配置前先关闭对应 Chrome，修改后重开。

## 本地 Worker 验证

工作台启动时不主动领取任务。按照 [Catalog 接入和实测记录](docs/review/desktop/catalog.md) 准备本机测试服务、独立队列、测试凭据和私有状态目录后运行 `make worker-once`。每次只处理一项 `builtin.copy` 图片复制。没有任务时直接退出。断线时保留原请求键和状态，用相同配置再次运行。入口只接受回环 HTTP，依赖 `/usr/bin/curl`。

该命令与浏览器账号分离。站点操作的就绪判定和中断恢复由[本机替身验收](docs/review/desktop/recovery.md)。Muse 自动执行有单独的启动入口。

## Muse 自动执行

先在[Workflow 管理端](../media_workflow/workflow/biz/workflow/runtime/README.md#通过-mcp-直接调用-worker)发布 `muse.video`，使用独立的 `pull:desktop` 队列。工作台中选定专用浏览器，登录 Muse，确认使用的账号、代理和免费权益。保存要保留的内容，停止该受管浏览器。无需停止系统 Clash。用相同系统用户、图形会话和桌面数据目录执行下列命令。

```bash
export MEDIA_CATALOG_URL=http://127.0.0.1:18093/mcp
export MEDIA_CATALOG_DEVICE=desktop
export MEDIA_CATALOG_STATE_DIR="$HOME/.local/state/media-desktop/muse-worker"
export MEDIA_MUSE_PROFILE='<工作台中该配置的 32 位十六进制 ID>'
export MEDIA_MUSE_AUTO=free-only
read -r -s -p '专用 worker 令牌 ' CATALOG_WORKER_TOKEN
export CATALOG_WORKER_TOKEN
make muse-worker
```

- `make muse-once` 只处理一次。可用 `MEDIA_CATALOG_JOB_ID` 指定一项作业。常驻模式空队列每 8 秒轮询，串行执行。只启动桌面窗口不会自动领取。当前联调入口要求本机 IPv4 回环和 `/usr/bin/curl`，仅在 Linux 验收。不要向 Agent 提供设备令牌。
- 启用即允许该队列的任务将有序图片和提示词发送到所选资料中已登录的 Muse。要求使用仅有免费权益的专用账号。程序会检查可见的登录、付款和确认提示，无法读取可靠的剩余免费额度、静默扣费记录或持久账号 ID。不要在该配置中切换账号或绑定自动付款方式。
- 视频框出现后程序等待同一轮回复中的唯一视频，核对预览文件名和播放器，读取完整 MP4 并交付。站点若只给文字、要求付费或需要登录，任务会暂停。单次结果等待上限 10 分钟。浏览器或网络故障时保留私有状态目录，用相同端点、令牌、设备和配置重启。已有提交意图时不会再次点击发送。
- Agent 查询 `get_job`。成功取 `outputs.video`。paused 时查看 `error`，仅确定未上传的登录和启动问题允许管理员修复后 `resume_job`。其他情况先核对原消息。不要换请求键碰运气。没有收到回执的文件可能保留在权限 0700 的状态目录中，确认任务处理完再清理。
- 用 `make smoke-muse` 运行离线页面测试。用 `make check` 验证重复领取、分片和回执丢失。详见[本地执行规格](docs/spec/0001_desktop/0003_local_worker.md#muse-自动执行)。

## 从一次调用读代码

1. [进程入口](desktop/src/main.rs)把只读健康检查与[管理服务](desktop/src/management.rs)放在不同的回环端口。每次启动生成新的随机凭证，仅在进程内传给管理客户端。
2. [Iced 窗口](desktop/ui/src/profiles.rs)异步调用[管理客户端](desktop/biz/shared/client/browser_profile/src/lib.rs)，请求超时 3 秒。结果不明时按原 ID 查询。
3. [Volo 接口](idl/desktop/browser_profile.proto)经[管理端鉴权](desktop/biz/handler/browser_profile/src/lib.rs)后进入[应用服务](desktop/biz/service/browser_profile/src/lib.rs)。[领域规则](desktop/biz/domain/browser_profile/src/lib.rs)校验名称、代理、版本和占用，[SQLite 仓储](desktop/biz/dal/repo/browser_profile/src/lib.rs)负责事务、条件更新和并发控制。
4. [管理回环测试](desktop/tests/profiles.rs)覆盖鉴权、端口隔离、跨连接写入争用、重启读取和退役保留。[健康探针测试](desktop/tests/loopback.rs)独立验证只读服务。

## 开发入口

- [AGENTS.md](AGENTS.md) 定义开发顺序和验收要求。
- [架构规则](harness/contributing/architecture.md)包含 Cargo 依赖方向和检查范围。
- [程序设计与配置](harness/contributing/program-design.md)、[IDL](harness/contributing/idl.md)、[错误与日志](harness/contributing/logging.md)、[测试与提交](harness/contributing/unit-test.md)约束新功能。
- [仓库与评审约定](harness/contributing/repository.md)说明文档、代码生成与根目录命令。
