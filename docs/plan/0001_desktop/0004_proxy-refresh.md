# 代理节点实施计划

[规格](../../spec/0001_desktop/0006_proxy-refresh.md) · [领域](../../ddd/desktop/domain/0001-browser-profile/browser-profile.md)

- [x] P1　节点目录读取端口、稳定引用、刷新 RPC 和兼容测试。
- [x] P2　定时与手动刷新、配置编辑与节点消失提示。
- [x] P3　Clash Verge 本机发现、独立代理生命周期与失败检查。
- [x] P4　离线集成、真实本机只读发现、界面及回归。

P1 至 P4 的领域与规格见 `f9fd16d`，实现见 `dab251c`。[Linux 验收记录、截图与测试命令](../../review/desktop/proxy-refresh/README.md)涵盖本机只读发现、离线双出口、运行中移除节点和目录回收。其他平台和真实外网连通性尚未验证。

- [x] P5　修复慢节点在 CONNECT 成功后暂未出现在控制器列表时的启动误判。核对等待、超时、错出口、版本隔离、界面错误和本机选定节点。

- [x] P6　网络代理页可启用当前订阅独立更新，验证间隔、立即更新、失败保留、来源切换、旧协议兼容及安全边界。

P5 启动时序修复见 `cbd0c53`。P6 及 P5 的[实测与失败截图](../../review/desktop/proxy-refresh/README.md#订阅更新与慢节点)包含工作台更新频率和单节点出口核对结果。
