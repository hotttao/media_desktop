# 浏览器扩展验收

2026-12-27 · 桌面端实现 `10e7ac7` · [领域边界](../../../ddd/desktop/BOUNDARY.md) · [设计与取舍](../../../spec/0001_desktop/0005_embedded-browser.md#cookiebridge) · [用户操作](../../../../README.md#在浏览器里打开侧边栏)

## 快速找到两个扩展

本机 2026-12-27 复验使用原 CookieBridge 工程的 [桌面构建](../../../../../gitee/media_crawler/MediaCrawlerPro-CookieBridge/desktop/README.md) `017ab0c`。此构建在独立 Chromium 中实际运行，和自动测试包分开验证。

1. 工作台内按 Ctrl + F，展开「搜索浏览器」下方的列表。点现有浏览器，名称下方显示系统 Chrome 或受管 Chromium。历史配置仍由原有浏览器打开。点「打开豆包」只选择网站。
2. 在右下方点「新建扩展浏览器」，确认名称和两个开关后创建。不复用系统 Chrome 的登录资料。
3. 点「查看扩展」检查两张卡片。用浏览器右上角拼图菜单启动扩展。Media Desktop 展开侧边栏，CookieBridge · Crawler 打开七站登录菜单。平台未接入。

[工作台入口](shortcut.png) · [新建表单](new-confirmed.png) · [启动结果](confirmed-final.png) · [Chromium 扩展列表](catalogue2.png)

![浏览器拼图菜单](ext-menu.png)
![CookieBridge 桌面版的七个登录入口](bridge-real.png)

## 首轮验证记录

在新建或已停止的浏览器中，侧边栏和 CookieBridge 可以分别选择。两者共用浏览器资料的隔离边界，但扩展 ID 和存储各自独立。工作台只在启动时核验所选包。自行从浏览器关闭扩展后，需重开这份浏览器重新检查。

![编辑浏览器时的两个开关](settings.png)

实际启动 Chromium 后，在右上角点「扩展程序 → Media Desktop」。点图钉可以固定图标。侧栏能保存本机草稿，复制提示词，打开豆包或 Muse。使用的是独立浏览器窗口和原生 Side Panel API。这里还没有读取工作流任务或向网站发送内容。

![Chromium 中已恢复本机草稿并完成复制](copied.png)

两个开关都打开但 CookieBridge 不可用时，已通过核验的侧栏可以继续工作。用工作台里的登录入口打开网站，不代表平台已有该站点的授权。

![只加载了侧边栏，保留登录入口和排查提示](partial.png)

## 本次验证

| 检查 | 结果 |
|---|---|
| `make idl`、`make check`、`make smoke`、`make build` | Linux 通过。包含 SQLite 旧库迁移和重开、四种选择、版本冲突、运行中禁止修改、旧客户端更新保留选择、运行与 RPC 生命周期 |
| `make check-extension` | Node.js 24 内置测试通过。覆盖消息来源、侧栏行为、失败提示、草稿隔离、清空、复制和站点链接 |
| `make smoke-extension` | 在 Debian 的 X11 虚拟显示和 Chromium 156 上通过。两份临时资料分别启动。A、B 同时选择两个包，A 写入的标记在 B 不可见。随后 A 仅开外部包、全部关闭、仅开侧栏。逐次访问测试扩展页面核对可用性，A 的标记能够恢复 |
| 图形复查 | 用本地示例资料在工作台修改开关，检查缺包状态和两个登录入口。侧栏恢复了上次保存的示例草稿，实际点击复制成功 |
| 尚未验收 | Windows 和 macOS 编译、安装及进程恢复，原生 Wayland，真实站点扫码、原插件直连平台、授权、撤销和采集。没有接入采集服务或使用真实账号 |

图形回归只需要一个支持解压扩展的 Chromium。在当前终端设置 `MEDIA_DESKTOP_CHROMIUM` 指向该程序的绝对路径，再运行 `make smoke-extension`。测试使用临时空白页和[无站点权限的测试包](../../../../desktop/src/browsers/extension/bridge.rs)，不读取开发者指定的真实插件目录。普通的 `make check` 会跳过这一图形测试。

## 提供 CookieBridge 构建的条件

- 外部插件由原项目提供。桌面端从本机环境变量 `MEDIA_DESKTOP_COOKIEBRIDGE_DIR` 读取绝对路径，未设置时查找程序旁的 `cookiebridge/`。只指定可信构建目录，禁止指向仓库根目录或个人数据目录。RPC 和任务均不能指定路径。程序不把原插件代码打入安装包。
- [加载器](../../../../desktop/src/browsers/extension/bridge.rs)接受带有工具栏弹窗的 Manifest V3 构建，名称为 CookieBridge 或以「CookieBridge 」开头。在临时副本中准备启动检查页。已有公开 key 的构建使用自己的 ID，未设置 key 时使用独立的公开标识。扩展 ID 和版本核对用于识别本次加载，不能替代软件来源审查。
- 允许的功能权限为 `storage`、`alarms`、`identity` 的子集，主机权限只接受明确的 HTTPS 主机。禁止站点脚本注入、网页外部消息、读取站点会话等权限。现有 1.2.0 依赖本机旧服务和广泛会话权限，不会启动。桌面构建 0.1.0 仅供手动打开站点。站点授权、撤销和同步结果以后由原插件直接向平台确认。
- 包目录不跟随符号链接，限制为 512 个目录项、16 MiB 和 8 层子目录。配置资料路径含逗号时不传给 Chromium 的扩展列表。这里只使用可信的本地包，未引入商店发布、远程安装或自动更新。
- 正常退出后释放本次扩展副本。扩展数据保存在浏览器自己的资料中，关掉开关不会清除草稿或撤销平台授权。更换插件 ID 后应重新验收数据迁移和授权状态。

## 浏览器选择

应用优先识别 `MEDIA_DESKTOP_CHROMIUM`、可执行文件旁的 `chromium` 子目录和系统安装路径。Linux 查找 `chromium/chromium`，macOS 查找 `chromium/Chromium.app/Contents/MacOS/Chromium`，Windows 查找 `chromium/chrome.exe`。显式指定 `MEDIA_DESKTOP_CHROME` 且未指定 Chromium 时沿用自定义系统 Chrome。

首次运行在资料目录写入引擎类型。旧资料优先保留历史系统 Chrome，已记录类型的浏览器缺少对应程序时会停止启动。开发目录内的 Chromium 仅供本机验证，不随 Git 提交。清理构建产物后，需安装或重新指定相同内核。发布时仍需确定内核分发、更新和回滚方式。
