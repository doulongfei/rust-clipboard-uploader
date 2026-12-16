use anyhow::{bail, ensure, Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub type Pairs = BTreeMap<String, String>;
macro_rules! options {
 ($name:ident { $($(#[$attr:meta])* $key:ident: $ty:ty = $default:expr,)* }) => {
 #[derive(Serialize,Deserialize,Clone,PartialEq)]
 #[serde(default,deny_unknown_fields)]
 pub struct $name { $( $(#[$attr])* pub $key: $ty,)* }
 impl Default for $name {fn default()->Self{Self{$($key:$default,)*}}}
 }
}
options!(Request {
    body: String = "multipart".into(),
    fields: Pairs = Pairs::new(),
    query: Pairs = Pairs::new(),
    json: Value = serde_json::json!({}),
    image_pointer: String = "/image".into(),
});
options!(Auth {
    header: String = "Authorization".into(),
    prefix: String = "Bearer ".into(),
});
options!(ImgBed {
    #[serde(skip_serializing_if = "Option::is_none")]
    policy: Option<crate::imgbed::Policy> = None,
    upload_folder: String = String::new(),
    upload_channel: String = String::new(),
    auto_date_folder: bool = false,
    prefer_public_url: bool = false,
});
options!(Clipboard {
    copy_policy: String = "smart".into(),
    output_format: String = "url".into(),
    active_poll_ms: u64 = 200,
    normal_poll_ms: u64 = 350,
    idle_poll_ms: u64 = 500,
});
options!(Dedup {
    enabled: bool = true,
    window_seconds: u64 = 2,
    manual_bypass: bool = true,
});
options!(Upload {
 concurrency:usize=2,queue_capacity:usize=32,connect_timeout_seconds:u64=10,
 timeout_seconds:u64=90,max_retries:usize=2,retry_delays_seconds:Vec<u64> = vec![2,5],
 max_response_bytes:u64=1048576,
});
options!(Image {
    format: String = "png".into(),
    preserve_original_png: bool = true,
    max_size_mb: usize = 32,
});
options!(Cache {
    mode: String = "memory".into(),
    memory_limit_mb: usize = 128,
    disk_limit_mb: usize = 512,
    failed_retention_minutes: u64 = 10,
    delete_after_success: bool = true,
});
options!(History {
    enabled: bool = true,
    page_size: usize = 50,
    thumbnail_enabled: bool = false,
    #[serde(skip_serializing_if = "Option::is_none")]
    network_preview: Option<bool> = None,
    retention_days: u32 = 0,
});
options!(Logging {
    level: String = "info".into(),
    max_file_size_mb: u64 = 5,
    max_files: usize = 3,
});
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub path: String,
    pub equals: Value,
}
options!(Mapping {
 format:String="json".into(),success:Option<Condition> = None,url_paths:Vec<String>=Vec::new(),
 src:Option<String> = None,public_url:Option<String> = None,file_name:Option<String> = None,
 expires_at:Option<String> = None,error_message:Option<String> = None,base_url:Option<String> = None,
});
options!(Config {
 config_version:u32=2,provider:String="custom_http".into(),upload_url:String=String::new(),
 method:String="POST".into(),file_field:String="file".into(),headers:Pairs=Pairs::new(),
 response:Option<String> = None,response_map:Option<Mapping> = None,
 credential_ref:Option<String> = None,auth:Auth=Auth::default(),request:Request=Request::default(),
 imgbed:ImgBed=ImgBed::default(),clipboard:Clipboard=Clipboard::default(),deduplication:Dedup=Dedup::default(),
 upload:Upload=Upload::default(),image:Image=Image::default(),cache:Cache=Cache::default(),
 history:History=History::default(),logging:Logging=Logging::default(),
 auto_watch:bool=false,auto_retry:bool=true,copy_to_clipboard:bool=false,notify_on_success:bool=false,
 close_to_tray:bool=true,hotkey:String=String::new(),theme_mode:String="system".into(),
 accent_color:String="purple".into(),watch_directory:Option<PathBuf> = None,
 confirm_http:bool=false,confirmed_legacy_host:bool=false,
});
pub fn dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("com", "example", "RustClipboardUploader").context("无法确定用户目录")
}
pub fn data_dir() -> Option<PathBuf> {
    let p = dirs().ok()?.data_dir().to_owned();
    fs::create_dir_all(&p).ok()?;
    Some(p)
}
pub fn path() -> Result<PathBuf> {
    Ok(dirs()?.config_dir().join("config.yaml"))
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("缺少配置目录")?;
    fs::create_dir_all(dir)?;
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
pub fn parse(s: &str) -> Result<Config> {
    let mut v: serde_yaml::Value = serde_yaml::from_str(s).map_err(|e| {
        anyhow::anyhow!(
            "YAML 格式有误，行 {}",
            e.location().map(|x| x.line()).unwrap_or(0)
        )
    })?;
    let m = v.as_mapping_mut().context("需要 YAML 对象")?;
    if !m.contains_key("config_version") {
        m.retain(|_, v| !v.is_null());
        if let Some(headers) = m.get_mut("headers").and_then(|h| h.as_mapping_mut()) {
            for (_, entry) in headers.iter_mut() {
                if !entry.is_string() {
                    *entry = serde_yaml::Value::String(serde_json::to_string(entry)?);
                }
            }
        }
    }
    let mut c: Config = serde_yaml::from_value(v)
        .map_err(|_| anyhow::anyhow!("配置字段或类型不正确，请核对架构文档"))?;
    ensure!(c.config_version == 2, "不支持此配置版本");
    c.method.make_ascii_uppercase();
    c.upload_url = c.upload_url.trim().to_owned();
    crate::imgbed::normalize(&mut c);
    Ok(c)
}
pub fn load() -> Result<Config> {
    let path = path()?;
    match fs::read_to_string(&path) {
        Ok(s) => parse(&s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.into()),
    }
}
impl Config {
    // The raw editor cannot mask values without writing placeholders back to disk.
    pub fn editable_yaml(&self) -> Result<String> {
        fn sensitive(key: &str) -> bool {
            let key = key.to_ascii_lowercase();
            [
                "auth",
                "secret",
                "token",
                "password",
                "key",
                "signature",
                "cookie",
            ]
            .iter()
            .any(|part| key.contains(part))
        }
        fn contains_secret(value: &Value) -> bool {
            match value {
                Value::Object(map) => map.iter().any(|(k, v)| sensitive(k) || contains_secret(v)),
                Value::Array(items) => items.iter().any(contains_secret),
                _ => false,
            }
        }
        ensure!(
            self.headers.is_empty()
                && !self.upload_url.contains('?')
                && !self
                    .request
                    .fields
                    .keys()
                    .chain(self.request.query.keys())
                    .any(|key| sensitive(key))
                && !contains_secret(&self.request.json),
            "地址或附加参数可能含凭证，请先移至钥匙串或移除后再打开 YAML"
        );
        Ok(serde_yaml::to_string(self)?)
    }
    // Confirmation belongs to this exact draft. Editing the URL or payload invalidates it.
    pub fn review_key(&self, saved: &Self) -> Option<String> {
        if self.upload_url == saved.upload_url || self.upload_url.is_empty() {
            return None;
        }
        let carries_parameters = !self.request.query.is_empty()
            || !self.request.fields.is_empty()
            || self.request.json != serde_json::json!({})
            || self.upload_url.contains('?')
            || self.imgbed != ImgBed::default();
        let plaintext = reqwest::Url::parse(&self.upload_url).is_ok_and(|u| u.scheme() == "http");
        (plaintext || carries_parameters || self.legacy()).then(|| self.target())
    }
    pub fn check_change(&self, saved: &Self, review: Option<&str>, replacing: bool) -> Result<()> {
        if self.upload_url == saved.upload_url || self.upload_url.is_empty() {
            return Ok(());
        }
        ensure!(
            replacing || self.credential_ref.is_none(),
            "目标已更改，请重新填写凭证或移除原引用"
        );
        ensure!(
            !saved.headers.iter().any(|(k, v)| {
                self.headers
                    .iter()
                    .any(|(name, value)| name.eq_ignore_ascii_case(k) && value == v)
                    && (!replacing || !k.eq_ignore_ascii_case(&self.auth.header))
            }),
            "目标已更改，请先移除旧请求头"
        );
        if let Some(key) = self.review_key(saved) {
            ensure!(
                review == Some(key.as_str()),
                "请核对新地址、传输协议和全部附加参数，然后确认切换"
            )
        }
        Ok(())
    }
    pub fn legacy(&self) -> bool {
        reqwest::Url::parse(&self.upload_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .as_deref()
            == Some("0x0.st")
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.config_version == 2, "配置版本错误");
        ensure!(
            !self.legacy() || self.confirmed_legacy_host,
            "请确认是否继续使用旧版默认图床"
        );
        let u = &self.upload;
        ensure!(
            (1..=4).contains(&u.concurrency) && (1..=128).contains(&u.queue_capacity),
            "并发 1–4，队列 1–128"
        );
        ensure!(
            (1..=600).contains(&u.timeout_seconds)
                && (1..=120).contains(&u.connect_timeout_seconds)
                && (1..=4194304).contains(&u.max_response_bytes),
            "超时或响应大小无效"
        );
        ensure!(
            u.max_retries <= 5
                && u.retry_delays_seconds.len() >= u.max_retries
                && u.retry_delays_seconds
                    .iter()
                    .all(|d| (1..=3600).contains(d)),
            "重试间隔无效"
        );
        ensure!(
            [
                self.clipboard.active_poll_ms,
                self.clipboard.normal_poll_ms,
                self.clipboard.idle_poll_ms
            ]
            .iter()
            .all(|v| (100..=5000).contains(v)),
            "检测间隔须为 100–5000 ms"
        );
        ensure!(
            matches!(
                self.clipboard.copy_policy.as_str(),
                "smart" | "force" | "disabled" | "manual"
            ) && matches!(
                self.clipboard.output_format.as_str(),
                "url" | "markdown" | "html" | "bbcode"
            ),
            "剪贴板策略错误"
        );
        ensure!(
            matches!(self.image.format.as_str(), "png" | "webp")
                && (1..=128).contains(&self.image.max_size_mb),
            "图片格式或大小错误"
        );
        ensure!(
            (1..=200).contains(&self.history.page_size) && self.history.retention_days <= 36500,
            "历史设置无效"
        );
        ensure!(
            matches!(self.cache.mode.as_str(), "memory" | "disk")
                && (1..=4096).contains(&self.cache.memory_limit_mb)
                && (1..=65536).contains(&self.cache.disk_limit_mb)
                && (1..=43200).contains(&self.cache.failed_retention_minutes)
                && self.cache.delete_after_success,
            "缓存设置无效，成功后须清除原图"
        );
        ensure!(self.deduplication.window_seconds <= 60, "去重窗口过大");
        ensure!(
            (1..=100).contains(&self.logging.max_file_size_mb)
                && (1..=10).contains(&self.logging.max_files)
                && matches!(
                    self.logging.level.as_str(),
                    "off" | "error" | "warn" | "info" | "debug"
                ),
            "日志参数无效"
        );
        if let Some(d) = &self.watch_directory {
            ensure!(d.is_absolute() && d.is_dir(), "请选择可读取的绝对目录");
        }
        if !self.hotkey.is_empty() {
            ensure!(
                crate::parse_hotkey(&self.hotkey).is_some(),
                "快捷键格式错误"
            );
        }
        crate::upload::validate(self)
    }
    pub fn save(&self) -> Result<()> {
        let p = path()?;
        if let Ok(s) = fs::read(&p) {
            if std::str::from_utf8(&s)
                .ok()
                .and_then(|s| parse(s).ok())
                .is_none()
            {
                let backup = p.with_extension(format!("invalid-{}.yaml", uuid::Uuid::new_v4()));
                atomic_write(&backup, &s)?;
            }
        }
        atomic_write(&p, serde_yaml::to_string(self)?.as_bytes())
    }
    // Exclude scheduling and local retention knobs. Preserve the old digest for v1.5.0 pending rows.
    pub fn target(&self) -> String {
        let mut c = self.clone();
        c.upload = Upload::default();
        c.auto_retry = true;
        c.deduplication = Dedup::default();
        c.watch_directory = None;
        c.cache = Cache {
            mode: self.cache.mode.clone(),
            ..Default::default()
        };
        c.legacy_target()
    }
    pub fn legacy_target(&self) -> String {
        let mut c = self.clone();
        c.auto_watch = false;
        c.copy_to_clipboard = false;
        c.notify_on_success = false;
        c.theme_mode.clear();
        c.accent_color.clear();
        c.close_to_tray = false;
        c.hotkey.clear();
        c.history = History::default();
        c.clipboard = Clipboard::default();
        c.logging = Logging::default();
        blake3::hash(&serde_json::to_vec(&c).expect("serializable config"))
            .to_hex()
            .to_string()
    }
    pub fn host(&self) -> String {
        reqwest::Url::parse(&self.upload_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or("未配置".into())
    }
}
#[cfg(target_os = "macos")]
const SERVICE: &str = "com.doulongfei.clipboard-uploader";
#[cfg(target_os = "macos")]
pub fn remove_new_secret(id: &str) {
    let _ = security_framework::passwords::delete_generic_password(SERVICE, id);
}
#[cfg(target_os = "macos")]
pub fn set_secret(id: &str, s: &str) -> Result<()> {
    ensure!(!s.trim().is_empty(), "凭证不能为空");
    security_framework::passwords::set_generic_password(SERVICE, id, s.as_bytes())
        .context("钥匙串保存失败")?;
    if secret(id)? != s {
        bail!("钥匙串校验失败")
    }
    Ok(())
}
#[cfg(target_os = "macos")]
pub fn secret(id: &str) -> Result<String> {
    Ok(String::from_utf8(
        security_framework::passwords::get_generic_password(SERVICE, id)
            .context("无法读取钥匙串，请重新配置凭证")?,
    )?)
}
#[cfg(not(target_os = "macos"))]
pub fn secret(_: &str) -> Result<String> {
    bail!("此平台暂不支持钥匙串引用")
}
