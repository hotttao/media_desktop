# Clash 节点刷新和浏览器出口验收

2026-12-27 · Linux / X11 · [操作手册](../../../../README.md#从-clash-verge-选择节点) · [规格](../../../spec/0001_desktop/0006_proxy-refresh.md) · [计划](../../../plan/0001_desktop/0004_proxy-refresh.md)

## 从哪里选节点

选中已停止的浏览器，点最左侧的地球图标「网络代理」，也可以从「浏览器设置 → 网络代理」进入。点击一条线路，在编辑框点「保存修改」。下次打开站点时使用这个出口。浏览器正在运行时，可以刷新列表，更换节点需要先关闭浏览器。

![选择测试线路后在编辑框确认](nodes-choose.png)

## 订阅更新与慢节点

「网络代理 → 订阅自动更新」可选择关闭、每小时、每 6 小时或每天。开启后也可以点「立即更新」。下图使用不可达的回环测试地址验证失败提示，切换间隔后检查临时偏好文件，依次得到 360 和 0 分钟。

![订阅周期与模拟失败提示](subscription.png)

- 通过模拟时间检查 1 小时到期前不下载、到期时更新、无可用节点时保留上次结果，5 分钟后重试。覆盖立即更新、订阅切换、重启、关闭、手工监听优先和编辑表单保护。
- 单独验证一次用户授权的当前 HTTPS 订阅下载，获取 12 个可识别节点，已保存的选项仍能匹配。针对该选项的豆包 CONNECT 出口核对用时约 10.5 秒，未进行网页登录或内容生成。此前观测到上游服务器错误和拨号超时，订阅成功不保证每个节点随时可用。
- 启动核对先检查一次连接列表。未登记时退避等待，独立实例提前断开时允许一次同节点重试，共用 12 秒预算。重复记录、错出口和控制器错误仍会拦截启动。界面错误按配置版本展示。

## 离线浏览器实测

测试使用独立临时资料、虚构节点名称和本地回环 HTTP 代理。代理仅接收测试请求，不连接外部网站。

| 操作 | 结果 |
|---|---|
| 打开「网络代理」，把测试文件从 3 项改为 12 项，保持窗口不操作超过 60 秒 | [初始列表](nodes-start.png)自动更新为[12 个节点](nodes-auto.png)，出现搜索框，原选择不变 |
| 将临时配置改为无效内容，点击「刷新节点」 | [显示刷新失败并保留原有列表](nodes-keep.png)。恢复配置后可再次刷新 |
| 为 Studio 保存「测试线路 02」并打开豆包 | [工作台显示运行中](nodes-running.png)。临时 HTTP 代理收到启动核验和 Chromium 的 CONNECT 请求 |
| 运行时移除已选节点，刷新后再关闭浏览器 | [原出口保持运行](nodes-removed.png)。关闭后独立进程退出、临时目录清空，[保留原引用并禁用站点启动](nodes-stopped.png) |
| 同时运行两个独立 Mihomo 实例 | 两个回环端口分别收到预期的测试标记。关闭一个后原端口不再接受连接，另一条线路仍可传输。全部关闭后临时目录为空 |
| 只读发现本机 Clash Verge 节点 | 12 个引用均可重新解析。另见上方单独授权的订阅与连接检查 |

## 复现检查

```sh
make idl
make check
make smoke
make build
make check-extension
make smoke-extension
cargo test --locked -p media-desktop --bin media-desktop browsers::proxy::isolated::tests::concurrent_local_routes -- --ignored --exact
cargo test --locked -p media-desktop --bin media-desktop clash::tests::local_discovery -- --ignored --exact --nocapture
```

常规检查通过 112 项 Rust 测试，另有 8 项扩展测试。单独执行的 3 项测试分别需要图形环境和受管 Chromium、本机 Mihomo 和 curl、本机有节点的 Clash Verge 配置。最后一项只打印数量。每分钟检查节点列表与订阅到期情况，订阅下载只在用户开启后执行。只由 provider 动态提供的节点可通过手工监听接入。Windows 与 macOS 尚待真机验证。
