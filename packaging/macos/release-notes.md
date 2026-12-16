## Rust Clipboard Uploader 1.5.1 · macOS 13+

- Apple Silicon（M1 / M2 / M3 / M4 及后续机型）下载 arm64.dmg。Intel Mac 下载 x86_64.dmg。本次只发布 Mac 安装包。
- 暂停跨重启保留。暂停期间手动上传不会自动覆盖剪贴板。后台服务异常可从窗口底部重启。
- 更换地址时核对凭证、附加参数与明文 HTTP。支持 imgBed 数字型过期时间。
- 分离目录处理和剪贴板编码。保留原始 PNG 时减少解码，扩展多来源去重，限制冻结图片保留时间。
- 历史读写移到后台，数据库暂时锁定时只重试本地事务。支持运行中日志轮转。
- 从 v1.5.0 升级时，旧版内存中的暂停不会迁移。要保持停止上传，请在退出旧版前关闭自动监听。

### 安装与验证

先退出旧版，将 RustClipboardUploader.app 拖入“应用程序”，推出 DMG 后启动。保留原配置和历史目录。初次升级建议备份 config.yaml 与 history.db。登录项请在“应用程序”中设置。

先在设置页保存地址并用测试图验证，再按需开启自动监听。通过随附的 .sha256 文件校验下载。完整说明见 [README](https://github.com/doulongfei/rust-clipboard-uploader#readme)。

### 签名与公证

以下是本次流水线记录的签名状态。Ad-hoc 构建没有通过 Apple 公证。如首次打开被阻止，请核实下载来源和校验值后，前往“系统设置 → 隐私与安全性”处理，不要关闭 Gatekeeper。
