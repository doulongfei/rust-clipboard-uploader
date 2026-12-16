## Rust Clipboard Uploader 1.6.1 · macOS 13+

Apple Silicon（M 系列）请选择 **arm64.dmg**，Intel Mac 请选择 **x86_64.dmg**。

- 概览和历史仅在卡片可见时从当前 HTTPS 图床读取图片，点击查看大图或切换原始尺寸。新预览不写入磁盘。旧版缩略图保留，无法读取图床时用于卡片。
- imgBed 默认启用同源网络预览，通用 HTTP 可在「通用设置」开启。图床文件可能被再次下载。跨域、带查询串、需登录或需重定向的图片请在浏览器打开。
- imgBed 支持从旧地址提取参数并将授权码保存到钥匙串。目录和渠道只填一次。Telegram 截图建议关闭「Telegram 图片压缩」，旧设置继续生效。
- 修复相对图片路径的解析。若队列提示「解析失败」并保留了可用样例，可保存新规则后点「重新解析」，不会再次发送图片。旧版「结果未知」仍需先核对图床。

### 安装与验证

先退出旧版，将 RustClipboardUploader.app 拖入“应用程序”，推出 DMG 后启动。保留原配置和历史目录。初次升级建议备份 config.yaml 与 history.db。登录项请在“应用程序”中设置。

先在“图床与接口”页保存地址并用测试图验证，再按需开启自动监听。通过随附的 .sha256 文件校验下载。完整说明见 [README](https://github.com/doulongfei/rust-clipboard-uploader#readme)。

### 签名与公证

以下是本次流水线记录的签名状态。Ad-hoc 构建没有通过 Apple 公证。如首次打开被阻止，请核实下载来源和校验值后，前往“系统设置 → 隐私与安全性”处理，不要关闭 Gatekeeper。
