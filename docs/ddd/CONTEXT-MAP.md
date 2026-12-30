# Media Desktop 领域地图

[原始需求](../../../media_infra/docs/human/0021_workflow/0002_worker.md) · [选型与豆包实测](../../../media_infra/docs/spec/0013_desktop-browser-worker.md) · [桌面边界](desktop/BOUNDARY.md) · [术语](desktop/CONTEXT.md)

用户可以在 A 中登录豆包甲和 Muse 丙，在 B 中登录豆包乙。A、B 可选不同的 Clash 节点。关闭 A 后仍能找到这组配置，下次启动时须重新核验实际身份。豆包甲的某项权益用尽，仅影响相关操作。已交给甲的调用不能自动换成乙。

本仓库有一个[桌面进程](../../desktop/)。它管理浏览器，也承担 [media_workflow 执行端](../../../media_workflow/docs/ddd/worker/BOUNDARY.md)的本机拉取角色。前者是本仓库新增的业务模型，后者复用已有的执行语义。本页描述设计目标。当前可运行的是浏览器配置管理与 [Volo 本机健康检查](../../idl/desktop/health.proto)，见 [P1 验收记录](../review/desktop/browser-profile/README.md)。

## 服务与决定权

| 上下文 | 代码及定义 | 能作出的最终判断 |
|---|---|---|
| 浏览器托管 | [desktop](../../desktop/) · [对象清单](desktop/BOUNDARY.md) | 本机保留哪些配置、谁占用目录、用户确认了哪个网站身份、是否具备执行条件 |
| 能力执行 | [desktop](../../desktop/) 内的 local_pull 角色 · [调用与回执](../../../media_workflow/docs/ddd/worker/domain/0001-invocation/invocation.md) | 本机实际发起了哪次操作、取得哪些证据、原回执是否还要交付 |
| 资源与流程 | [media_workflow/workflow](../../../media_workflow/docs/ddd/workflow/BOUNDARY.md) | 绑定授权、派发与续租、候选验收、资源可读性 |
| 外部网站 | 豆包、Muse 等 | 当前登录身份、权益、受理和站点结果。客户端保留观察和证据 |
| 运行组件 | Chrome、站点适配器、Mihomo | Chrome 保存登录资料，适配器读取页面，Mihomo 提供节点监听。组件不授予工作流权限 |

```mermaid
flowchart LR
    U[用户] -->|配置与确认身份| D[浏览器托管]
    E[本机能力执行] -->|核对固定目标与占用| D
    D -->|按配置启动| C[独立 Chrome]
    C -->|选用指定监听| M[Mihomo]
    C -->|人工登录或受控操作| S[网站]
    E -->|主动领取、续租、提交回执| W[workflow]
    W -->|绑定、派发、租约与验收结论| E
```

## 决策与依据

- [按浏览器配置隔离登录环境](adr/0001-browser-ownership.md)。站点绑定与配置分开，允许跨站共享，同站切换身份不会继承原授权。
- [沿用 local_pull](../../../media_workflow/docs/ddd/worker/BOUNDARY.md)。本机主动连接工作流。平台保存目标引用，无需读取浏览器目录。桌面窗口、RPC 与辅助进程均属于运行组件，不新增远端控制服务。
- [豆包实测](../../../media_infra/docs/spec/0013_desktop-browser-worker.md#doubao-results)中下载到可播放文件仍未通过首帧验收。保留人工使用与核验能力，未验证的能力不申报自动就绪。

## 网页生图设计

[网页生图与选图](desktop/workflow/0005-chatgpt-image/chatgpt-image.md)由本机持有[生图草稿](desktop/domain/0003-image-draft/image-draft.md)。ChatGPT 是外部站点。本人确认哪份内容交给哪个窗口和选择哪个文件。跨服务时沿用执行端的调用与回执，[Workflow 决定结果归属](../../../media_infra/docs/ddd/workflow/0004-desktop-image/desktop-image.md)。[方案调研](../../../media_infra/docs/spec/0025_chatgpt-image-use.md)区分了实例隔离、账号核验和适用授权。个人版默认由本人操作，自动执行未启用。

## 待验证

1. 每个站点能否稳定识别账号、操作受理凭据、免费条件及合格产物，站点是否允许相应自动化。Muse 尚未实测。
2. 真实节点与监听映射的可靠性、Chrome 异常退出后的占用识别、桌面管理调用方的身份校验。
3. [执行端交付协议](../../../media_workflow/docs/ddd/worker/workflow/0001-delivery/delivery.md)的正式接口及设备凭证发放。这里不定义另一套平台派发协议。
