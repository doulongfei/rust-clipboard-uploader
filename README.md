# Rust Clipboard Uploader

用 Rust 编写的剪贴板图片上传助手。配置自己的 HTTP 图床后，可通过菜单栏、快捷键、拖放或自动监听上传图片，并复制 URL、Markdown、HTML 或 BBCode。

**[下载最新 Mac 安装包](https://github.com/doulongfei/rust-clipboard-uploader/releases/latest)** · [配套图床 imgBed](https://github.com/doulongfei/imgBed) · [架构与配置示例](docs/architecture.md)

## 安装与升级

1. 需要 macOS 13 或更新版本。在“关于本机”中查看芯片。Apple Silicon（M 系列）选择 `macos-arm64.dmg`，Intel 选择 `macos-x86_64.dmg`。本版只发布这两种 Mac 安装包。
2. 可下载对应 `.sha256` 到同一目录，并运行 `shasum -a 256 -c <校验文件名>`。升级前先从菜单栏退出旧版并备份配置和历史。
3. 打开 DMG，将 `RustClipboardUploader.app` 拖入“应用程序”，推出 DMG，再从“应用程序”启动。重复启动会恢复已有窗口。
4. 在“图床与接口”中选择图床、填写地址并保存。按需启用登录项，若 macOS 提示，前往系统设置批准。登录后仅常驻菜单栏，关闭窗口默认继续运行。
5. 发布页会注明实际签名和公证状态。Ad-hoc 签名未通过 Apple 公证。如系统拦截，先核对来源与校验值，再到“隐私与安全性”处理。无需关闭 Gatekeeper。

**从 1.5.0 升级**　原配置和历史沿用。旧版只在内存中记录暂停，无法迁移这项状态。如果暂时不希望上传，请在退出旧版前关闭自动监听。新版设置的暂停可以跨重启保留。

## v1.7.0 的 macOS 工作区

| 页面 | 使用方法 |
| --- | --- |
| 概览 | 核对目标域名、暂停或恢复监听。最近三条记录可直接复制，点开卡片切换 URL、Markdown、HTML 或 BBCode。左下角提供快捷操作。 |
| 上传队列 | 按进行中、待处理和已完成筛选。进度条表示正在处理，状态来自上传服务。结果未知时先核对远端，再决定是否重新发送。 |
| 上传历史 | 用 ⌘K 搜索链接或日期，切换网格和列表。清空历史只影响本机，不删除图床文件。 |
| 图床与接口 | 配置 imgBed 或通用 HTTP，关联钥匙串、离线解析响应或确认发送测试图。高级 YAML 先应用到草稿，再点击保存。 |
| 自动化 | 管理剪贴板及截图目录、链接写回、图片编码、并发和重试。 |
| 通用设置 | 管理登录项、快捷键、主题和本地存储。登录项由系统立即处理，其他设置按页面提示保存。 |

### 图片预览

概览和历史中的可见卡片按需读取图片，点击打开大图，再点「原始尺寸」查看截图文字。新上传不再向历史库写入缩略图。升级保留旧记录，链接有效的旧图片也能预览。旧版缩略图仅在卡片无法加载时备用，大图不会拉伸小图。

- imgBed 默认开启网络预览，通用 HTTP 默认关闭。在「通用设置 → 本地数据 → 从图床加载预览」可调整。
- 仅自动读取当前上传地址同源的 HTTPS 图片，imgBed 限定 `/file/` 路径。不跟随重定向，不携带上传凭证，不自动请求带查询串的链接。其他域名、需要登录的图片或超限图片可尝试「在浏览器打开」。
- 图床未提供独立缩略图时，加载卡片也会下载图床文件，在内存缩放。切换页面或再次打开大图可能重新下载。预览不写磁盘，离线时可能无法显示。旧记录与可选的未完成任务恢复数据独立保留。

## 首次使用

新安装的地址为空，自动监听、自动复制和磁盘缓存均关闭。示例地址仅供替换。若地址为空、配置损坏或旧版默认站点尚未确认，上传入口暂停。

- **先验证接口**。在“图床与接口 → 解析样例”粘贴响应内容，可按当前草稿离线解析。保存后，点击“测试上传”并确认会向已保存的目标发送一张本地生成的测试图片。它会在远端创建文件。
- **手动上传**。复制一张图片，点击“上传剪贴板”，或拖入 PNG、JPEG、TIFF、WebP 文件。全局快捷键可设为 `cmd+shift+u`，保存后重启生效。
- **自动监听**。开启后，截图和普通复制图片都会发往已保存的目标。macOS 截图快捷键加 Control 可直接复制到剪贴板。仅保存到文件的截图可配置专用目录，监听开启后会上传该目录顶层新增或修改的图片。请勿填写包含其他私人图片的目录。
- **暂停与恢复**。菜单栏支持暂停 5、15、60 分钟或直到手动恢复。定时暂停按原截止时间恢复，手动暂停持续到明确恢复。暂停时可手动上传，结果不会自动写回。恢复时以当前内容为基线，不补传暂停期间的剪贴板内容。被冻结的排队任务在“上传队列”中手动继续。已发送的请求可能已经到达服务器。
- **复制链接**。智能模式仅在任务仍为最新且剪贴板版本未变化时写回。强制模式可能覆盖后来复制的内容。也可从历史和菜单栏手动复制。
- **监听边界**。macOS 定时检查 `NSPasteboard.changeCount`，只在版本变化后读取图片。极快连续复制时，已被覆盖的中间图片可能无法获取。需要保存每次截图时建议使用专用目录。

## 配套图床

推荐搭配 [doulongfei/imgBed](https://github.com/doulongfei/imgBed) 与 [imgFront](https://github.com/doulongfei/imgFront)。客户端只负责提交图片和解析结果，命名、存储及 AI 处理由图床完成。

选择 **imgBed**，填写站点根地址或完整的 `https://你的域名/upload`。首次保存前核对目标，使用反向代理时请给出含前缀的完整上传路径。无内置服务器。切换到通用 HTTP 时不会自动带入地址、请求模板、解析规则或凭证。未保存的凭证需重新输入。

### 从旧版本升级

1. 旧配置仍按原参数上传。若地址中有上传参数，点 **导入旧地址**，核对差异并应用到草稿。相同参数合并，冲突项可逐项选择。未保存时可以撤销。旧版未指定的渠道和目录按 Telegram 与根目录处理。
2. URL 中的 `authCode` 在保存时转入 macOS 钥匙串，使用同名请求头。API Token 请选择 Bearer，只输入值。无需鉴权时不关联凭证。更换目标需重新关联。旧备份可能含明文凭证，请妥善保管。
3. 保存后点 **刷新配置** 检查网页默认、渠道和 AI 状态。此操作只读取配置。**查看实际请求** 根据草稿显示脱敏的参数。**测试上传** 会按保存值上传一张 16 × 16 图片，确认成功再开启自动监听。
4. 只需指定 Telegram 和固定目录时，设置 **存储渠道 → Telegram**、**上传目录 → 指定目录**，URL 无需填写这两项。截图建议关闭压缩和跨渠道切换。旧配置中的开关会保留，升级后请核对。

| 选项 | 生效规则 |
| --- | --- |
| 上传位置 | 目录可跟随网页、使用根目录或固定。年月归档按任务入队时间追加。固定渠道独立于网页偏好，跟随模式依赖可读取的默认设置。 |
| 渠道实例 | 手动选定的实例需在渠道列表中匹配。无法确认时暂停该任务，刷新设置后手动重试。服务端决定实际落盘位置。 |
| Telegram 图片压缩 | 新配置默认关闭。达到 10 MiB 或保留的 PNG 含动画时按文件发送。已被图床压缩的图片无法恢复细节。 |
| 允许失败后切换存储渠道 | 新配置默认关闭。开启允许图床失败后改用其他服务。客户端连接和限流重试仍在「自动化」中配置。 |
| AI 与普通命名 | AI 命名和标签由后台管理。普通命名默认沿用后台策略，可改为跟随网页或指定回退规则。旧版固定和强制 AI 命名单独标记。 |
| 文件有效期 | 取图床允许选择的值，默认交给后台。过期记录跳过网络预览。本地历史保留时间独立设置。 |
| 优先复制公开链接 | 优先复制有效的 `publicUrl`，缺失时回退原站。预览按记录中可信的原站链接加载，不自动请求第三方 CDN。 |

示例为新建的专用配置。缺少 `imgbed.policy` 时按旧版兼容逻辑处理。

```yaml
config_version: 2
provider: imgbed
upload_url: "https://img.example.com/upload"
imgbed:
  upload_folder: screenshots
  upload_channel: telegram
  auto_date_folder: true
  prefer_public_url: false
  policy:
    naming: server
    compress: false
    failover: false
    preserve_name: true
auto_watch: false
copy_to_clipboard: true
```

## 自定义 HTTP 接口

响应中的 `/file/…` 可按上传地址的源补全，原地址中的授权参数不会复制到图片链接。HTTP 成功但链接提取失败时，若有可用样例，修改并保存解析规则后在队列点「重新解析」。该操作只重读内存中的脱敏字段，不会再次发送图片或覆盖剪贴板。更换上传地址、退出或快照过期后不可用。旧版「结果未知」没有保留样例，请先检查图床。

在“设置 → 通用 HTTP”选择 POST 或 PUT。请求体可选 multipart 表单、原始图片或 JSON Base64。可设置文件字段、请求头、查询参数和附加表单。高级 YAML 可编辑完整草稿，包括 JSON 模板与多字段映射。保存后配置才生效，不跟随 HTTP 重定向。

| 服务端返回 | 简单解析规则 |
| --- | --- |
| 纯文本图片链接 | `text` |
| `{"url":"https://cdn.example.com/a.png"}` | `json.url` |
| `{"data":{"link":"https://cdn.example.com/a.png"}}` | `json.data.link` |
| `[{"url":"https://cdn.example.com/a.png"}]` | `[0].url` |
| `{"data":[{"url":"https://cdn.example.com/a.png"}]}` | `json.data[0].url` |

### 高级映射

`response` 与 `response_map` 二选一。高级映射使用 JSON Pointer。下面的接口要求数字 `code` 等于 `0`，优先取 CDN 地址，缺失时使用普通地址。

```yaml
config_version: 2
provider: custom_http
upload_url: "https://api.example.com/images"
method: POST
file_field: image
request:
  body: multipart
  query:
    format: json
  fields:
    album: notes
response_map:
  format: json
  success:
    path: /code
    equals: 0
  url_paths:
    - /data/files/0/cdn_url
    - /data/files/0/url
  error_message: /message
```

可用以下内容在设置页进行离线测试，预期为 `https://cdn.example.com/a.png`。

```json
{"code":0,"data":{"files":[{"url":"https://cdn.example.com/a.png"}]}}
```

相对路径需要配置 `response_map.base_url`。非法链接、HTML、空结果和业务错误不会写回剪贴板。更多请求体和映射见[接口契约](docs/architecture.md#通用上传接口)。

## 可靠性与数据管理

- 默认并发 2，最多 4。队列默认最多容纳 32 份未释放快照，原图缓存预算 128 MiB，单张编码后图片默认上限 32 MiB。解码、编码和发送会占用额外内存。
- 连接失败和 HTTP 429 默认最多自动重试两次，间隔 2 秒和 5 秒，优先遵循可用的 Retry-After。5xx、发送后断连和不确定响应需核对图床后再手动重试。重试固定原图和上传配置，过期后不能用当前剪贴板代替。
- 默认只在内存保留原图，失败或冻结后默认约 10 分钟释放。可选磁盘模式会将未完成的图片写入本地 SQLite，重启后需手动确认恢复。队列缓存和旧版历史缩略图均未进行应用层加密。成功后清除原图缓存。删除本地历史不会删除图床文件。
- 更换地址后请移除旧请求头、重新关联凭证。含查询参数、附加表单、JSON 模板、imgBed 目录参数或明文 HTTP 时还需核对新目标并确认。直接修改 YAML 文件的用户需自行核对整套请求参数。钥匙串引用不包含 Token。旧 YAML 中的明文 Header 保持兼容，填入新的钥匙串 Token 并保存可替代对应明文鉴权头。不要分享含凭证的配置或日志。
- 旧版配置路径保持不变。未知版本或无法解析的配置不会自动覆盖。数据库升级保留原历史表，并在旧数据库旁创建迁移备份。

| macOS 文件 | 路径 |
| --- | --- |
| 配置 | `~/Library/Application Support/com.example.RustClipboardUploader/config.yaml` |
| 暂停标记 | `~/Library/Application Support/com.example.RustClipboardUploader/watch.pause` |
| 历史与可选缓存 | `~/Library/Application Support/com.example.RustClipboardUploader/history.db` |
| 日志 | `~/Library/Logs/RustClipboardUploader/app.log` |

后台服务异常时，界面和菜单栏会显示异常状态。可在窗口底部重启后台服务。重启会丢失仅在内存中的未完成任务，请先核对图床。日志按启动时的配置每分钟检查大小，允许短暂超出轮转阈值。

## 开发与 CI

使用稳定版 Rust 和 Xcode Command Line Tools。

```bash
cargo fmt --check
cargo check --locked
cargo test --locked
node scripts/test-ui.cjs
cargo run --locked
```

`src/main.rs` 管理启动与菜单栏，`src/ui.rs` 负责界面，`src/service.rs` 调度队列和重试，`src/capture.rs` 处理图片采集，`src/upload.rs` 负责 HTTP 与解析，`src/config.rs` 管理配置和钥匙串，`src/storage.rs` 负责本地数据。接口测试在回环地址运行，不需要生产凭证。默认测试包含 1,000 次生成图上传和入库。大图测试单独运行，避免影响其他测试的内存测量。

```bash
cargo test --locked --release capture::tests::png_4k_8k -- --ignored --exact --nocapture
```

大图样本由程序生成，覆盖 4K、8K 纯色 PNG 原始字节保留路径。该测试的进程峰值包含样本生成开销。WebP 转码、真实桌面剪贴板、长时间后台运行需在实际 Mac 上单独验证。

## CI / Release

项目内置 GitHub Actions 发布流程，定义在 [`.github/workflows/release.yml`](.github/workflows/release.yml)。

触发方式：

- 推送主分支：仅构建 macOS 两种架构；如果 `Cargo.toml` 版本对应的 tag 尚不存在，全部检查通过后自动创建 tag 和 Release。
- 推送 `v*` tag：版本必须与 `Cargo.toml` 一致，构建后发布。
- 手动触发 `workflow_dispatch`：默认仅构建，勾选 `release` 才发布。

编译依赖通过提交的 `Cargo.lock` 固定，CI 使用 `--locked`。macOS 分别在原生 arm64 和 Intel runner 构建，验证原生启动事件、应用包、签名与 DMG 完整性，并附带 SHA-256 校验文件。

本地 macOS 打包：

```bash
export MACOSX_DEPLOYMENT_TARGET=13.0
rustup target add aarch64-apple-darwin
cargo build --locked --release --target aarch64-apple-darwin
bash scripts/package-macos.sh aarch64-apple-darwin
```

Intel Mac 将目标替换为 `x86_64-apple-darwin`。脚本会执行目标二进制做 smoke test，因此建议在对应架构的 Mac 上构建。

可选的 GitHub Actions Secrets：

| Secret | 用途 |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | Developer ID Application 证书及私钥的 P12 文件，Base64 编码 |
| `MACOS_CERTIFICATE_PASSWORD` | P12 密码 |
| `MACOS_SIGNING_IDENTITY` | 完整的 Developer ID Application 签名身份 |
| `APPLE_ID` | 公证用 Apple ID |
| `APPLE_TEAM_ID` | Apple Developer Team ID |
| `APPLE_APP_PASSWORD` | Apple 应用专用密码 |

证书齐备时自动签名；公证凭据也齐备时，自动提交公证并为 `.app` 和 `.dmg` staple。未配置时生成 ad-hoc 签名 DMG，并在 Release 中明确标注。签名或公证步骤配置后失败会阻止发布，不会悄悄降级。

发布下一版时，更新 `Cargo.toml`，运行 `cargo check` 同步 `Cargo.lock`，然后提交并推送主分支即可。**无需先手动创建 tag。**

macOS 手工验收：安装后手动打开、关闭并恢复窗口、重复打开、启用自启动并注销/登录、在系统设置中禁用、覆盖升级后保留配置和历史。CI 验证不替代真实用户会话的登录验收。

## 许可

MIT
