## Rust Clipboard Uploader 1.5.0 · macOS 13+

- Apple Silicon（M1 / M2 / M3 / M4 及后续机型）下载 arm64.dmg。Intel Mac 下载 x86_64.dmg。本次只发布 Mac 安装包。
- 图床地址由用户填写。首次启动不上传，旧版 0x0.st 地址需再次确认。开启监听后，所有可读取的剪贴板图片都会上传，包括普通复制图片。
- 新增 imgBed 预设、通用 HTTP 表单 / 二进制 / JSON Base64、嵌套 JSON 路径与业务条件、离线解析预览、钥匙串凭证。
- 后台队列固定原图和目标，限流按需重试。结果未知时先核对远端。默认智能复制保护新内容。
- 支持暂停、拖放、可选目录监听、无损 WebP、本地历史检索与分页。磁盘缓存和缩略图默认关闭。

### 安装与验证

先退出旧版，将 RustClipboardUploader.app 拖入“应用程序”，推出 DMG 后启动。保留原配置和历史目录。初次升级建议备份 config.yaml 与 history.db。登录项请在“应用程序”中设置。

先在设置页保存地址并用测试图验证，再按需开启自动监听。通过随附的 .sha256 文件校验下载。完整说明见 [README](https://github.com/doulongfei/rust-clipboard-uploader#readme)。

### 签名与公证

以下是本次流水线记录的签名状态。Ad-hoc 构建没有通过 Apple 公证。如首次打开被阻止，请核实下载来源和校验值后，前往“系统设置 → 隐私与安全性”处理，不要关闭 Gatekeeper。
