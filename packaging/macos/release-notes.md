## Rust Clipboard Uploader 1.6.0 · macOS 13+

Apple Silicon（M 系列）请选择 **arm64.dmg**，Intel Mac 请选择 **x86_64.dmg**。

- 全新侧栏与六个页面，支持浅色、深色和跟随系统。概览可直接暂停监听、复制最近链接和查看待处理任务。
- 上传历史支持网格、列表、⌘K 搜索和四种链接格式。缩略图默认关闭，开启后只为新记录生成本地预览。
- imgBed 与通用 HTTP 分开配置。支持系统文件和目录选择、原生凭证输入、响应样例离线解析和高级 YAML 草稿。
- 继续沿用原有配置、钥匙串引用、历史和暂停状态。升级不会主动开启图片监听。测试上传会在已保存的图床创建一张图片。

### 安装与验证

先退出旧版，将 RustClipboardUploader.app 拖入“应用程序”，推出 DMG 后启动。保留原配置和历史目录。初次升级建议备份 config.yaml 与 history.db。登录项请在“应用程序”中设置。

先在“图床与接口”页保存地址并用测试图验证，再按需开启自动监听。通过随附的 .sha256 文件校验下载。完整说明见 [README](https://github.com/doulongfei/rust-clipboard-uploader#readme)。

### 签名与公证

以下是本次流水线记录的签名状态。Ad-hoc 构建没有通过 Apple 公证。如首次打开被阻止，请核实下载来源和校验值后，前往“系统设置 → 隐私与安全性”处理，不要关闭 Gatekeeper。
