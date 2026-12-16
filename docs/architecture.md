# Rust Clipboard Uploader 架构设计与实施方案

> 设计基线为 [v1.0.8 · c3a7ea4](https://github.com/doulongfei/rust-clipboard-uploader/tree/c3a7ea44fad4ef627433ef603e5c3e389b450888)，评审日期为 2026-12-16。本文记录目标设计和验收标准。v1.5.0 已合并交付 macOS 客户端与第二版配置。各阶段版本号代表原计划，性能数字仍是待实机验证的目标。使用说明见 [README](../README.md)。

[产品边界](#产品边界) · [运行架构](#运行架构) · [剪贴板监听](#剪贴板监听) · [任务与重试](#任务与重试) · [通用上传接口](#通用上传接口) · [配置与迁移](#配置与迁移) · [存储与界面](#存储与界面) · [实施与验收](#实施与验收)

## v1.7.0 macOS 窗口

- `src/ui/desktop.rs` 在编译时嵌入 `web/` 的页面、图标和样式。用户端不需要 Node、浏览器扩展或本地 HTTP 服务。`native/desktop.m` 在原窗口中托管系统 WKWebView，保留 eframe 事件循环、菜单栏、单实例和登录项。非 macOS 平台继续使用原有 egui 界面。
- WebKit 使用非持久化数据存储，只加载内置文档。内容策略禁止页面直连网络，图片通过内置资源或本机的 `rcu-preview` 协议加载。消息只接受主框架，系统文件选择、拖放与安全输入框独立产生事件。原生回调入队后唤醒 UI，Rust 在下一帧处理。返回包作为具名参数传入脚本。
- 页面只维护显示状态、筛选和设置草稿。上传、重试、删除、暂停、响应解析、YAML 和配置校验沿用 Rust 实现。钥匙串令牌在原生输入框录入，页面只收到关联状态。旧版明文 Header 仍属于配置，查看高级 YAML 时须注意保密。
- 历史查询同时返回当前页和最近记录，概览不受历史筛选影响。历史只新增元数据，不再写预览图。界面收到变更时更新对应数据，后台事件不会重置未保存的草稿。网页进程异常后尝试重载，加载失败后回到兼容界面。
- 预览只传记录 ID。原生端通过当前任务、最近记录和历史页查找图片，未完成任务使用快照弱引用。历史图像只读同源 HTTPS，imgBed 限 `/file/`，不接受凭证、查询参数、片段或重定向。独立客户端不带上传鉴权。3 个读取线程、48 个等待位置、15 秒超时、单张 32 MiB 与 4000 万像素上限。只允许 PNG、JPEG、WebP。
- 进入视口时才发起卡片请求，在内存串行缩至最长边 768 像素。大图另取图床文件，支持原始尺寸。WebKit 采用非持久化存储，响应设置 `Cache-Control: no-store`。关闭应用不会留下新增的预览文件。旧缩略图只用作降级展示。`history.network_preview` 未指定时仅 imgBed 默认开启。
- 两个 macOS 架构均在打包前运行应用的窗口测试，验证本地页面加载、六个导航目标、两种接口表单、专用参数提取、解析弹窗、JSON 样例往返和图像协议的卡片及原图尺寸。真实图床、菜单栏交互及系统权限仍需安装后验证。

## v1.5.1 稳定性修订

| 边界 | 实现与验证 |
| --- | --- |
| 暂停 | `src/pause.rs` 在配置旁原子保存手动标记或 UTC 截止秒数。启动时先读取再建立监听基线。损坏时保持暂停，写入失败时提示本次暂停无法保证跨重启。v1.5.0 的进程内暂停无法迁移。 |
| 地址切换 | 设置页拒绝沿用旧凭证引用和未修改的静态请求头。附加参数或非加密地址需要针对新草稿单独确认。重新编辑请求后确认失效。配置文件是本机可信输入，直接改文件不会弹出交互确认。 |
| 采集 | 轮询线程读版本和原始字节，剪贴板编码队列容量 2。独立线程处理目录、拖放与测试图。没有缩略图或转码需求时，PNG 检查尺寸、数据块边界、CRC 和结束块，保留原字节，不解压完整像素。平台回退读取 RGBA 仍可能在采集线程转换。 |
| 重试和内存 | 仅保留最近 128 条短时指纹，不保留原图。冻结与失败使用相同保留设置。恢复时继承磁盘截止时间。并发、超时、保留时长等调整不会改变上传目标摘要，兼容旧摘要。切换缓存模式仍会冻结旧任务。 |
| 服务和历史 | 调度线程持有 SQLite，分页和删除通过消息异步执行，查询序号防止旧结果覆盖新页。远端成功后本地事务最多尝试 3 次，失败不重发 HTTP。后台异常时停止显示监听中，提供手动重启，内存中的任务无法恢复。 |
| 协议与日志 | imgBed 的毫秒时间戳和字符串有效期都写入结果元数据，不改变原始值。运行期间每分钟检查日志轮转阈值。 |
| 验证边界 | 1,000 次本机 HTTP 上传使用生成图，限制未完成请求数，逐条解析成功响应并核对 SQLite 唯一 URL 数。另测限流后原图重试、数据库锁、只读失败及暂停重启。4K / 8K 纯色 PNG 压测与常规测试分开。生产图床联调、真实剪贴板检测延迟和 72 小时常驻指标待实机验证。 |

## v1.5.0 实现说明

- 当前发布范围为 macOS 13 及以上，Apple Silicon 和 Intel 各一份 DMG。Windows、Linux 保留源码，原生事件后端与出包暂缓。下文跨平台部分记录后续方向。
- 采集、调度、接口、持久化、配置与界面分别位于 `src/capture.rs`、`src/service.rs`、`src/upload.rs`、`src/storage.rs`、`src/config.rs` 与 `src/ui.rs`。两个接口共享请求与响应函数，macOS 凭证直接使用 Security Framework。
- SQLite 沿用原 history 表，metadata 存放结果详情。启用磁盘缓存后 pending 保存待处理图片和目标摘要，重启核对后由用户手动恢复。未启用时重启不会恢复内存任务。任务尝试记录保留在运行状态与脱敏日志中。
- 可选目录配置为顶层 `watch_directory` 绝对路径，设置为 null 时关闭。旧默认站点确认字段为 `confirmed_legacy_host`，明文 HTTP 需另行确认 `confirm_http`。现有图床无需升级，客户端不假设服务端提供幂等上传。

## 产品边界

用户配置图床并开启监听后，系统截图、聊天软件和浏览器复制的图片、编辑器复制的图片都走同一条上传路径。只判断剪贴板能否提供支持的图片数据，不分析图片内容，不追踪来源应用。纯文本、普通文件路径、HTML 中的远程图片地址不触发下载或上传。截图仅保存到文件时，可另行启用指定目录监听。

| 决策 | 目标行为 |
| --- | --- |
| 首次启动 | 上传地址为空，自动监听和自动复制关闭。占位地址 `https://img.example.com/upload` 仅显示在界面和文档中。 |
| 手动触发 | 主窗口、托盘、全局快捷键统一创建新任务。仅有有效且已保存的目标时允许发送。 |
| 自动触发 | 开启前明确告知所有可读取的剪贴板图片都可能发往当前域名。托盘持续显示状态，允许随时暂停。 |
| 上传目标 | 通用 HTTP 是独立能力。[imgBed](https://github.com/doulongfei/imgBed) 提供配套预设，用户也可以接入其他服务。 |
| 数据所有权 | 一个任务绑定一份图片快照和一个上传目标。重试不得重新读取剪贴板，不得跟随配置切换到其他域名。 |
| 后台运行 | 隐藏主窗口后仍能上传、重试和记录结果。退出时停止采集并处理在途任务。 |

### 当前实现与改造重点

| v1.0.8 的行为 | 后续改造 |
| --- | --- |
| [默认值和加载失败回退](https://github.com/doulongfei/rust-clipboard-uploader/blob/c3a7ea44fad4ef627433ef603e5c3e389b450888/src/main.rs#L146-L164) 带第三方地址 | 默认留空，加载失败禁止发送并保留原配置 |
| [监听线程](https://github.com/doulongfei/rust-clipboard-uploader/blob/c3a7ea44fad4ef627433ef603e5c3e389b450888/src/main.rs#L3456-L3528) 最长休眠 5 秒 | 可中断等待、监听代次校验和平台适配 |
| [重试分支](https://github.com/doulongfei/rust-clipboard-uploader/blob/c3a7ea44fad4ef627433ef603e5c3e389b450888/src/main.rs#L1992-L2036) 会在缓存为空时读取当前剪贴板 | 固定快照，过期后只能新建任务 |
| [请求与解析](https://github.com/doulongfei/rust-clipboard-uploader/blob/c3a7ea44fad4ef627433ef603e5c3e389b450888/src/main.rs#L433-L538) 已支持自定义地址、表单、请求头和路径，但解析失败会回退到整段文本 | 可配置请求体、业务成功条件、严格字段提取和 URL 校验 |
| [GUI 处理后台结果](https://github.com/doulongfei/rust-clipboard-uploader/blob/c3a7ea44fad4ef627433ef603e5c3e389b450888/src/main.rs#L3559-L3648) | 核心服务独立调度，GUI 订阅状态 |

## 运行架构

保留 Rust、eframe/egui、arboard、reqwest blocking、SQLite/rusqlite、原生 macOS 生命周期桥接、托盘和全局快捷键。先采用单个 Cargo Package、单进程和有界线程池。新增依赖按阶段引入，避免为了拆分文件同时更换 UI 或网络运行时。

```mermaid
flowchart TD
    U["窗口、托盘和快捷键"] -->|命令| C["核心调度器"]
    P["剪贴板版本检测"] --> B["原始快照队列"]
    B --> S["图片处理"]
    F["目录与拖放线程"] --> S
    S -->|已捕获图片| C
    C --> Q["去重与有界队列"]
    Q --> W["上传线程池"]
    W --> A["通用 HTTP 与 imgBed 预设"]
    A --> H["目标图床"]
    H --> R["校验并映射响应"]
    R -->|任务结果| C
    C --> D["SQLite 与可选磁盘缓存"]
    C -->|状态通知| U
    C -->|条件写回| P
```

| 运行单元 | 职责和边界 |
| --- | --- |
| GUI 主线程 | egui、托盘、窗口、平台要求的主线程操作。通过命令修改状态，接收通知后唤醒 UI。 |
| 平台适配器 | 等待变化、读取版本号与图片、写回链接。遵守原生 API 的线程要求，编码与网络工作交给后台。 |
| 核心调度线程 | 唯一写入任务状态，管理监听开关、队列、重试截止时间和有序退出。数据库连接由明确的所属线程使用。 |
| 上传线程池 | 默认 2 个 Worker，最多 4 个。共享 HTTP Client，连接池空闲数量与任务并发数分别设置。 |
| 可选文件监听 | 仅监听用户指定目录，文件稳定后生成快照。恢复或事件合并时对目录做增量核对。 |

通过 `crossbeam-channel` 或同等有界通道传递任务。控制命令、完成事件与大图片分开传输，避免队列已满时无法暂停、取消或退出。调度器按最近一次截止时间等待，不为每次重试创建休眠线程。当前只允许一个任务同时有一次在途尝试，工作线程回传任务 ID，按任务状态和配置代次限制写回。

### 源码组织

| 源码 | 职责 |
| --- | --- |
| `src/main.rs`、`src/ui.rs` | 应用启动、托盘、配置草稿、队列与历史视图 |
| `src/service.rs`、`src/pause.rs` | 调度、状态机、暂停策略与上传线程池 |
| `src/capture.rs` | 剪贴板、文件扫描、快照和格式转换 |
| `src/imgbed.rs` | 站点配置读取、字段校验、上传计划生成和重试前核对 |
| `src/upload.rs` | 通用 HTTP 请求、imgBed 预设、JSON 映射与错误分类 |
| `src/config.rs`、`src/storage.rs` | 校验、凭证、持久化、SQLite 迁移与缓存 |
| `src/macos.rs`、`native/` | macOS 生命周期、登录项、单实例、日志 |
| `src/tests.rs`、`src/service_tests.rs`、模块内测试 | 回归场景、回环服务与资源测试 |

## 剪贴板监听

### macOS 的事件边界

以 macOS 13 及以上公开 API 为兼容基线。AppKit 的 [NSPasteboard](https://developer.apple.com/documentation/appkit/nspasteboard) 提供 [changeCount](https://developer.apple.com/documentation/appkit/nspasteboard/changecount)。所有权变化时计数会改变，当前公开接口未提供适用于任意其他应用写入通用剪贴板的全局通知。[UIPasteboard.changedNotification](https://developer.apple.com/documentation/uikit/uipasteboard/changednotification) 属于 UIKit，不能据此为本项目的 AppKit 后端设计订阅接口。

| 触发源 | 推荐机制 | 边界 |
| --- | --- | --- |
| 任意应用写入剪贴板 | 可取消的定时器只检查 `NSPasteboard.general.changeCount`，值变后才取类型和图片 | 上次检查后被覆盖的中间图片无法从计数器恢复 |
| 上传快捷键、菜单点击 | 事件直接请求读取当前图片 | 只响应用户明确触发的上传动作，不能覆盖右键复制和程序写入 |
| 暂停、恢复、系统唤醒 | 事件唤醒调度器并同步监听状态 | 暂停期间的图片不补传。恢复时重建基线 |
| 专用截图目录 | [FSEvents](https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/Introduction/Introduction.html) 或 Rust `notify` | 只覆盖落盘文件。事件可能合并，按已处理文件标识核对 |

有第三方工具使用[私有剪贴板服务事件](https://deckclip.app/newsroom/clipboard-monitoring)。该协议缺少公开兼容保证，本项目不依赖它，也不通过拦截全局复制按键来推断图片变化。平台适配层保留未来接入公开事件源的能力。

建议在最近有变化时每 200 ms 检查一次，普通状态 350 ms，空闲 500 ms，节能模式可延至 1 秒。关闭、暂停或未配置时取消定时器。通过实机测量确定最终间隔。现有实现读取计数时也会查类型，新版本将这两步拆开。系统限制访问时提示用户检查权限，避免重复弹窗或持续重试。

### 跨平台采集协议

Windows 使用 `AddClipboardFormatListener` 和 `WM_CLIPBOARDUPDATE`，Linux X11 优先 XFixes，Wayland 根据合成器和桌面环境能力启用。无法后台读取时明确显示不可用并提供手动入口。无法可靠获得版本的后端不执行智能自动写回。

1. 启用或恢复时记录当前版本作为基线，增加监听代次。关闭或暂停立即使旧代次失效。不要上传开关开启前已经存在的图片。
2. 收到变化后先检查监听代次和版本，再查图片类型。优先使用有效的原始 PNG，其他受支持的图片获取像素后统一编码。限制解码尺寸、总像素和编码后字节，防止大图耗尽内存。
3. 读取前后核对版本。若数据尚未就绪，在同一版本内有限重读。若版本已变，丢弃不一致结果并重新检查。只在处理完成后提交已处理版本。
4. 快照记录 UUID、触发方式、捕获时间、代次、版本、尺寸、MIME、BLAKE3 和 `Arc<[u8]>` 或受控缓存引用。读取和编码只做一次。
5. 入队和开始发送前检查代次及目标。暂停时冻结尚未发送的自动任务及重试，恢复时对已冻结任务提供继续或丢弃选项。已发出的请求可能已经被服务端接收，取消只能尽力完成。
6. 同一版本的重复通知只处理一次。默认 2 秒哈希窗口只合并重复信号和确认为同次采集的多来源事件。新版本明确复制相同图片仍可上传。手动操作允许再次上传。哈希只衡量字节一致性，不进行内容分类。

## 任务与重试

任务保存 `task_id`、快照引用、目标标识与配置版本、尝试编号、重试次数、下次执行时间、结果和脱敏错误。配置版本包含解析规则与凭证引用，不把 Token 写入任务表。更换域名、凭证或上传路径后，旧任务暂停等待用户处理，不自动改投新地址。

```mermaid
stateDiagram-v2
    [*] --> Captured
    Captured --> Queued
    Queued --> Uploading
    Uploading --> Processing
    Processing --> Success
    Uploading --> RetryWaiting
    Processing --> RetryWaiting
    RetryWaiting --> Queued
    Uploading --> Unknown
    Processing --> Unknown
    Processing --> Unparsed
    Unparsed --> Success: 使用保存的规则重新解析
    Unparsed --> Expired: 样例过期
    Uploading --> Failed
    Processing --> Failed
    Unknown --> Queued: 确认后重试
    Failed --> Queued: 快照仍有效
    Failed --> Expired: 缓存到期
    Queued --> Cancelled
    RetryWaiting --> Cancelled
    Success --> [*]
    Cancelled --> [*]
    Expired --> [*]
```

`Processing` 包括等待和校验响应。收到响应头不代表服务器已完成业务处理，此时必须保留快照。请求返回有效结果后先记录成功，再执行历史写入、通知和条件写回。历史保存失败单独提示并重试本地写入，不重复上传图片。

| 场景 | 处理 |
| --- | --- |
| DNS 临时错误、建立连接超时、明确未发送 | 最多重试 2 次，默认等待 2 秒和 5 秒，可加少量抖动 |
| HTTP 429 | 遵循可用的 `Retry-After`，过长时显示等待时间并允许取消 |
| 5xx、连接中断、读响应超时 | 先判断服务端是否可能已存储。支持幂等或明确未写入时有限重试，否则标记结果未知，提示重复风险 |
| HTTP 400、401、403、404、413，证书或配置错误 | 不自动重试，分别提示参数、鉴权、地址、大小或证书问题 |
| 2xx 返回业务失败、字段错误、无有效链接 | 不记成功，不写回，不自动重发。允许对脱敏样例重新测试解析 |
| 图片已过期或丢失 | 标记 Expired，禁止重读当前剪贴板补齐原任务 |

解析失败时仅从不超过 64 KiB 的 JSON 中保留过滤后的链接候选和状态信息，排除带查询串或片段的链接、凭证字段以及普通文本。样例只在内存中存在，随任务到期、移除或成功而释放。重新解析要求上传地址摘要一致，直接写历史，不进入 HTTP 上传线程，也不自动写剪贴板。磁盘恢复后仍按未确认请求处理。

客户端的任务 ID 只有在服务端识别并复用已完成结果时才能保证幂等。可与 imgBed 后续协商按鉴权主体和任务 ID 绑定内容哈希与结果。当前不假设服务器支持幂等，不能用本地去重承诺远端只写入一次。

### 智能写回

`copy_to_clipboard` 为总开关。关闭时仍可在历史中手动复制。开启时默认 `smart`，仅最新捕获的剪贴板任务、原始版本仍匹配并且用户未暂停时才写回。文件上传不自动覆盖剪贴板。将最后一次版本检查放在写入前，使用平台能提供的最强保护。检查和写入不具备原子性的系统仍存在极小竞态，无法取得可信版本时跳过写回。

可显式选择 `force` 允许覆盖，界面需提示影响。支持 URL、Markdown、HTML 和 BBCode 输出，按目标格式转义。只有写入 API 成功才提示已复制，写回失败时保留上传结果。程序写入的文本不会触发图片上传。

## 通用上传接口

用户可以在设置中直接配置任意兼容的 HTTP(S) 接口，修改请求和解析规则无需重新编译。`CustomHttpProvider` 提供通用实现，`ImgBedProvider` 将服务端约定转换成同一套请求与响应配置。两者共享超时、认证、重试、错误分类和链接校验。需要多步签名、分片或专有协议时才增加独立适配器。

### v1.0.8 可用的配置

以下示例使用保留示例域名，填写自己的地址和鉴权信息后使用。当前版本以 multipart 发送 PNG，已经支持 POST / PUT、自定义文件字段、请求头、URL 查询参数及简单 JSON 路径。现有 GUI 对请求头等字段的编辑支持有限，可通过 `config.yaml` 配置。

```yaml
upload_url: "https://img.example.com/upload?uploadFolder=screenshots"
method: POST
file_field: file
headers:
  Authorization: "Bearer YOUR_UPLOAD_TOKEN"
response: "[0].url"
auto_watch: false
auto_retry: false
copy_to_clipboard: false
```

按 [imgBed 的实际响应函数](https://github.com/doulongfei/imgBed/blob/769d07cb817d97aa3d4ee0b7991c869a95405d09/functions/upload/uploadTools.js#L28-L35)，默认返回数组，`src` 可为相对路径，`url` 为完整链接。若在 URL 中增加 `responseFormat=object`，将 `response` 改为 `json.url`。配置公开前缀时还可能有 `publicUrl`。普通第三方接口返回 `{"data":{"link":"https://cdn.example.com/a.png"}}` 时，可将 `response` 设置为 `json.data.link`。

### 目标版 HTTP 配置契约

以下带 `config_version: 2` 的示例适用于 v1.5.0。请勿交给 v1.0.8，它可能忽略新字段。前端和配置文件应使用同一套验证器。

| 字段 | 规则 |
| --- | --- |
| `provider`、`upload_url` | 默认 `custom_http`。只接受绝对 HTTP(S) 地址，默认优先 HTTPS，明文 HTTP 需显式确认风险 |
| `method` | POST 或 PUT，未知方法拒绝保存，避免静默改为 POST |
| `headers`、`credential_ref` | 静态请求头与系统凭证引用。凭证仅在发送时解析，默认作为 Bearer，也可通过 `auth` 配置自定义头名和前缀 |
| `request.query` | 字符串键值，按 URL 规则编码，在地址已有参数之外追加。冲突键报错，避免重复参数含义不明 |
| `request.body` | 默认 `multipart`，另支持 `binary` 原始字节、`json_base64` JSON 内的 Base64 图片 |
| `file_field`、`request.fields` | multipart 文件字段名及附加文本字段，禁止同名覆盖。文件名与 MIME 跟随实际编码，不手写 multipart boundary |
| `request.image_pointer`、`request.json` | JSON 模式在指定对象字段填入标准 Base64 字符串，父对象须存在且目标字段不得已占用。不得执行脚本或任意模板 |
| `response` | 保留原有简写。可用 `text`、`json.url`、`json.data.link`、`[0].url`，新增 `json.data[0].url` |
| `response_map` | 高级映射，和顶层 `response` 二选一。支持业务成功条件、URL 候选列表、相对链接基址、错误消息与可选返回字段 |

任务可共享下述接口。凭证、HTTP Client 和已验证的目标配置由构造函数注入，避免面向某一家图床硬编码。

```rust
pub trait UploadProvider: Send + Sync {
    fn validate_config(&self) -> Result<(), ConfigError>;
    fn upload(&self, request: UploadRequest) -> Result<UploadResult, UploadError>;
}
```

### 示例 A · 第三方表单接口和嵌套 JSON

```yaml
config_version: 2
provider: custom_http
upload_url: "https://api.example.com/v1/images"
method: POST
credential_ref: "clipboard-uploader/example"
auth:
  header: X-Api-Key
  prefix: ""
headers:
  Accept: application/json
file_field: image
request:
  body: multipart
  query:
    format: json
  fields:
    album: "notes"
response_map:
  format: json
  success:
    path: "/code"
    equals: 0
  url_paths:
    - "/data/files/0/publicUrl"
    - "/data/files/0/url"
  src: "/data/files/0/path"
  file_name: "/data/files/0/name"
  error_message: "/message"
```

成功样例应提取 `https://cdn.example.com/a.png`，同时记录 `src` 和文件名。

```json
{"code":0,"data":{"files":[{"url":"https://cdn.example.com/a.png","path":"/a.png","name":"a.png"}]}}
```

即使 HTTP 状态为 200，下面的响应也应给出业务失败。若存在看似有效的 URL，仍须先检查 `code`。

```json
{"code":403,"message":"upload denied","data":{"files":[{"url":"https://cdn.example.com/invalid.png"}]}}
```

### 示例 B · 二进制 PUT 和相对路径

```yaml
config_version: 2
provider: custom_http
upload_url: "https://api.example.com/images/new"
method: PUT
request:
  body: binary
response_map:
  format: json
  url_paths: ["/0/src"]
  base_url: "https://cdn.example.com/"
```

请求体为原始图片字节，`Content-Type` 使用实际 MIME。下面的响应应生成 `https://cdn.example.com/file/b.png`。

```json
[{"src":"/file/b.png"}]
```

### 示例 C · JSON Base64 请求和路径简写

```yaml
config_version: 2
provider: custom_http
upload_url: "https://api.example.com/pictures"
method: POST
request:
  body: json_base64
  json:
    payload:
      album: "work"
  image_pointer: "/payload/image"
response: "json.data[0].url"
```

发送 JSON 时将编码后的字符串写入 `payload.image`，保留 `payload.album`。Base64 带来的额外内存计入缓存预算。下面的响应应提取 `https://cdn.example.com/c.png`。

```json
{"data":[{"url":"https://cdn.example.com/c.png"}]}
```

### 响应解析规则

1. 先检查 HTTP 状态和响应体读取结果。默认响应体上限建议 1 MiB，按流累计，不信任单独的 Content-Length。超限、超时、空响应或 HTML 页面不能作为成功链接。202 若只有任务号，应标记待确认，需另外适配异步查询。
2. `text` 只接受去除首尾空白后的单个有效 URL。JSON 模式只解析一次，按配置读取。高级路径采用 [RFC 6901 JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901)，可用 `serde_json::Value::pointer`。`/data/files/0/url` 表示数组第一项，键名中的 `/` 和 `~` 分别写作 `~1` 和 `~0`。
3. 旧式简写通过兼容层编译成取值步骤。保留旧配置的根数组、数字下标、隐式首项等既有行为。新版显式路径严格执行，不猜测其他字段，不支持脚本、通配符或任意表达式。旧式 `json` 仅当根值或兼容首项为 URL 字符串时成功。
4. 若配置 `success`，必须找到对应字段并按 JSON 类型精确比较，例如数字 `0` 与字符串 `"0"` 不相等。缺失、类型错误或条件不满足都不成功，错误字段仅用于脱敏后的提示。
5. `url_paths` 按顺序选择。缺失、null 或空字符串允许继续，已存在但类型错误或内容非法则报错。禁止将 JSON 对象、数组、数字或整段响应转为链接。`src`、`public_url`、`file_name`、`expires_at` 是可选元数据。
6. 绝对链接仅接受带主机名、不含凭证的 HTTP(S) URL。相对路径仅在配置显式 `base_url` 时按 URL 规则合并，拒绝协议相对地址和解析后更换来源的相对输入。允许独立 CDN 域名作为显式绝对链接。不得自动访问返回链接来验证可用性。
7. 解析成功后返回统一的 `UploadResult`。路径不存在时提示具体路径和预期类型，不把完整响应写入日志。设置页提供离线样例解析器，粘贴 JSON 即可预览字段，无需读取剪贴板和上传图片。

### imgBed 预设

v1.7.0 保持配置版本 2。存在 `imgbed.policy` 时，专用表单只提交用户选择。Rust 的 `imgbed::resolve` 生成有效参数，`upload::planned_endpoint` 供请求预览和实际发送共用。传输固定为 POST 和 multipart 的 `file` 字段。对象结果使用 `responseFormat=object`，同时兼容旧数组。后端的 `returnFormat=full` 仅影响 src 形式。

| 配置 | 规则 |
| --- | --- |
| `upload_channel` | `web` 解析网页默认，或填写 telegram、cfr2、s3、discord、huggingface、webdav。网页渠道必须可用。 |
| `policy.follow_instance`、`policy.instance` | 仅跟随网页渠道时可跟随网页实例。空实例交给图床分配。非空值必须匹配对应渠道中的实例。 |
| `policy.follow_folder` | 为真时读取网页目录，否则 `upload_folder` 为空对应根目录。按入队时间追加年月。参数只编码一次。 |
| `policy.compress`、`policy.failover` | 对应 Telegram 专用 serverCompress 和服务端 autoRetry。关闭时明确发送 false。Hugging Face 自动附加内容 SHA-256。 |
| `policy.naming` | server 同时省略 uploadNameType 和 namingPolicy。web 读取网页普通命名规则，或指定 default、index、origin、short，发送普通规则和 namingPolicy=auto。legacy: 前缀保留旧语义，不附加命名策略。 |
| `policy.preserve_name` | 新表单默认开启，剪贴板配时间戳，文件仅取清理后的名称主体，扩展名匹配编码。旧版保持固定名称。 |
| `policy.expire` | 空值不传。自选期限须在后台启用且允许自选，同时出现在 options 中。 |

服务线程按保存目标复用配置。后台线程只访问该 HTTPS 站点下的 `/api/userConfig` 和 `/api/channels`，后者可使用钥匙串中的上传授权码或 API Token。不转发上传 URL 查询参数和附加头，不跟随跳转。正常结果复用 5 分钟，读取失败后 30 秒可再次自动尝试，也可手动刷新。接口不可用时仍允许不依赖元数据的固定设置。已返回的空渠道列表与请求失败分开处理。

旧版没有 policy 的配置仍可直接使用。显式导入旧地址后，核对冲突项、额外网关参数与目标。凭证只在保存时写入钥匙串，配置保存失败时尝试回滚本次新增凭证。专用参数不再重复放入 `request.query`。新任务首次发送前确定有效参数，选择磁盘恢复时将计划写入 `pending_plans`，清理任务时一起删除。变更目标或凭证后旧任务不能自动改投。任务重试使用原计划，失效的渠道、实例或期限会拦截发送。图床可自行调度，客户端仅显示预期位置。

```yaml
config_version: 2
provider: imgbed
upload_url: "https://img.example.com/upload"
method: POST
file_field: file
credential_ref: "clipboard-uploader/imgbed"
imgbed:
  upload_folder: screenshots
  upload_channel: telegram
  auto_date_folder: false
  prefer_public_url: true
  policy:
    naming: server
    compress: false
    failover: false
    preserve_name: true
```

新预设请求对象响应，优先取 `/publicUrl`，缺失时回退至 `/url`。不偏好公开域名时使用 `/url`。保留 `/src` 和可用的 `/expiresAt`。兼容既有数组响应时按相同规则读取首项。自定义响应结构可切换到通用模式。

## 配置与迁移

建议的 v2 新安装默认配置如下。留空的地址不发起请求，`provider` 切换到 imgBed 时由预设管理其专用参数。切换到高级映射时移除 `response` 简写。

```yaml
config_version: 2
provider: custom_http
upload_url: ""
method: POST
file_field: file
headers: {}
credential_ref: null
request:
  body: multipart
response: text
auto_watch: false
auto_retry: true
copy_to_clipboard: false
notify_on_success: true
close_to_tray: true
hotkey: ""
clipboard:
  copy_policy: smart
  output_format: url
  active_poll_ms: 200
  normal_poll_ms: 350
  idle_poll_ms: 500
deduplication:
  enabled: true
  window_seconds: 2
  manual_bypass: true
upload:
  concurrency: 2
  queue_capacity: 32
  connect_timeout_seconds: 10
  timeout_seconds: 90
  max_retries: 2
  retry_delays_seconds: [2, 5]
  max_response_bytes: 1048576
image:
  format: png
  preserve_original_png: true
  max_size_mb: 32
cache:
  mode: memory
  memory_limit_mb: 128
  disk_limit_mb: 512
  failed_retention_minutes: 10
  delete_after_success: true
history:
  enabled: true
  page_size: 50
  thumbnail_enabled: false
  retention_days: 0
theme_mode: system
accent_color: blue
logging:
  level: info
  max_file_size_mb: 5
  max_files: 3
```

### 配置生效与凭证

- 编辑草稿与运行配置分离。先校验、写同目录临时文件、同步并原子替换，保存成功后发布新版本。失败保留旧配置。路径不可用时明确报错，退出不得覆盖未确认的草稿。
- 沿用原 `ProjectDirs` 和 `history.db`。无版本号按旧版读取，保留自定义地址、请求头、方法、文件字段、响应规则、开关、主题和快捷键。对旧版默认 `0x0.st` 保留原值并暂停上传，待用户明确确认。损坏文件或未知高版本禁止静默回退和覆盖。
- 使用 `keyring` 对接 macOS Keychain、Windows Credential Manager 或 Linux Secret Service。旧版明文 Header 可兼容导入，确认新凭证可读且新配置保存成功后再移除旧明文。凭证服务不可用时明确提示，不自动降低保护级别。
- 请求头名大小写不敏感，鉴权字段冲突报错。禁止手工覆盖 Host、Content-Length 和由编码器生成的 Content-Type。默认禁用跨来源上传重定向，阻止凭证、图片随重定向发送到未确认目标。地址发生变化时重新确认凭证绑定。
- 日志使用 `tracing`，只记录任务标识、阶段、耗时、状态码和脱敏错误。屏蔽请求正文、响应正文、Token、敏感查询参数、剪贴板内容及完整私有链接。配置测试默认离线，用户明确点击真实上传测试后才发送本地生成的测试图。

## 存储与界面

### 缓存与历史

默认只在内存保留原图，32 个排队任务与 128 MiB 缓存预算同时生效，单张编码后建议不超过 32 MiB。超限明确提示，不能静默丢弃。为解码缓冲、Base64 和 HTTP 发送单独预留峰值空间。缓存预算不等于整个进程的内存上限。

| 数据表 | 主键和关键字段 |
| --- | --- |
| `upload_tasks` | `id`、来源、哈希、目标版本、状态、宽高、大小、重试计数、捕获时间 |
| `upload_results` | `task_id`、url、src、public_url、完成时间、耗时、链接有效期 |
| `upload_attempts` | `id`、task_id、attempt_id、HTTP 状态、脱敏错误码、尝试时间 |
| `image_cache` | `task_id`、仅持久模式的受限本地路径、过期时间、完整性哈希 |

通过 `PRAGMA user_version` 管理数据库迁移。迁移前使用一致性备份，事务内导入旧 `history(id, url, src, uploaded_at)`，核对记录数量和关键字段再递增版本。缺失的旧字段允许为空，不伪造捕获时间或哈希。迁移失败回滚并保留备份。历史按时间和 ID 分页，默认每页 50 条，保留天数 0 表示不按日清理。

成功释放原图，失败缓存从最终失败开始计时，禁止回收正在处理的快照。不再写入新的历史缩略图。启用持久化后限制目录权限、磁盘容量和保留期限，重启校验文件、哈希与目标。内存任务重启后标记过期，已发送但未确认的任务标记结果未知。删除本地历史不删除远程文件。

### 页面与托盘

| 入口 | 主要交互 |
| --- | --- |
| 概览 | 监听开关、已保存的目标域名、最近结果、今日成功和失败统计 |
| 上传 | 读取剪贴板、队列、重试、移除、可选拖拽。后台捕获不强制切换用户当前页面 |
| 活动与历史 | 按时间和状态筛选、分页、按需网络预览、复制 URL 或 Markdown、浏览器打开 |
| 设置 | 图床、请求、响应解析预览、剪贴板、队列、缓存、系统、外观、关于。保存和取消与编辑放在同页 |
| 托盘 | 显示窗口、上传、监听开关、暂停 5 分钟 / 15 分钟 / 1 小时 / 手动恢复、最近 5 条、复制最近链接、设置和退出 |

托盘清楚区分未配置、关闭、监听中、暂停、不可用和错误。最近链接按完整值检测变化，按字符安全截断展示，禁止按任意字节切片。注册热键时报告冲突，只处理一次按下事件。无托盘时保留可操作窗口。延续 macOS 登录项与单实例行为，Windows 和 Linux 分阶段补齐。

### README 联动计划

在 README 增加「配套图床」与「自定义 HTTP」两条快速配置路径，关联 [imgBed](https://github.com/doulongfei/imgBed) 和 [imgFront](https://github.com/doulongfei/imgFront)。说明不同响应结构、仅上传权限 Token、暂停监听、历史保留和升级策略。示例只使用保留域名和占位凭证。按实际发布版本标注功能，避免提前宣传未落地的 v2 字段。

## 实施与验收

| 阶段 | 建议版本 | 交付重点 | 阶段验收 |
| --- | --- | --- | --- |
| S1 | 1.0.9 | 空默认地址、固定快照、写回保护、解析失败、UTF-8 截断、暂停竞态、README 关联 | 不发往未配置目标，不上传错图，旧配置可读 |
| S2 | 1.1.0 | 拆分模块、核心调度、线程池、队列、结构化日志 | 隐藏窗口仍能完成任务，有界队列可取消，无失控线程增长 |
| S3 | 1.2.0 | 平台适配、监听代次、BLAKE3、暂停与多种输出格式 | 复制普通图片可上传，重复事件合并，连续操作保护新内容 |
| S4 | 1.3.0 | 通用 HTTP 配置、路径映射、离线预览、imgBed 预设、凭证管理 | 本文所有请求与响应样例通过模拟服务验证，补齐 README |
| S5 | 1.4.0 | SQLite、可选离线缓存、历史分页、设置和托盘优化 | 升级可回滚，重启不盲目重发，清理符合保留策略 |
| S6 | 1.5.0 | 跨平台自启动、可选目录监听和拖拽、可选 WebP、性能验证 | 在真实桌面会话和多平台发布流水线验收 |

### 必测用例

| 测试输入或故障 | 预期结果 |
| --- | --- |
| 地址为空、配置损坏、未确认旧默认地址 | 所有发送入口均产生 0 个上传请求 |
| 普通复制图片、系统截图、文字、文件路径 | 前两项可上传，后两项忽略。关闭后不再接收新自动任务 |
| 同一次变化多次通知，不同内容但同尺寸同前缀 | 前者合并，后者逐张处理。手动重传允许重复 |
| 读取期间内容改变、延迟提供图片、休眠唤醒 | 无跨版本错配，有限重读，恢复基线符合策略 |
| A 上传失败后复制 B，再重试 A | 服务端收到 A 的原字节，B 保持独立。缓存过期不发请求 |
| A 和 B 乱序完成、用户中途复制代码、写回失败 | 旧结果不覆盖新内容，不误报已复制 |
| 请求模拟 | 校验方法、查询编码、文件字段、额外表单、原始字节、Base64、鉴权、超时和重定向 |
| 响应模拟 | 覆盖数组、嵌套对象、转义键、空字段、类型不符、HTTP 200 业务失败、HTML、无效协议和超大响应 |
| 401、413、429、503、已存储但响应丢失 | 按错误分类处理，未知结果不盲目重发，重试次数有上限 |
| 数据库只读、磁盘满、旧库升级失败 | 明确提示，远端成功不重发，旧数据仍可恢复 |
| 中文长链接、热键冲突、重复启动、隐藏窗口 | 无字符串切片崩溃，不重复监听，状态和通知可见 |

### 验证与发布

使用模拟剪贴板、可控时钟、临时 SQLite 和本地模拟 HTTP 服务测试，CI 不上传真实剪贴板图片。拉取请求运行 `cargo fmt --check`、`cargo check --locked`、Clippy、`cargo test --locked` 和平台原生测试。当前只发布 macOS arm64 与 Intel 版本，执行 DMG 检查和签名流程。发布仍由版本和标签控制，文档变更无需更新 Cargo 版本。

建议用 1,000 次模拟任务和 72 小时常驻测试观察队列、内存趋势、唤醒次数和错误率。记录硬件、系统版本、显示分辨率与网络条件。初始目标为后台空闲平均 CPU 低于 0.5%、macOS 空闲内存争取低于 100 MiB、活跃时 macOS 变化检测 P95 低于 300 ms、Windows 低于 100 ms、空闲无业务网络请求。检测耗时从剪贴板写入到识别版本变化计算，单独报告编码和网络耗时。这些是待验证目标。错误图片重试、未配置发送和重复通知导致的重复上传都要求为零。
