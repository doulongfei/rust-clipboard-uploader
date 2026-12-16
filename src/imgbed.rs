//! The upload endpoint and the web site's defaults have different semantics.
//! Resolve the latter before the first POST. Retrying must not change the plan.
use crate::{
    config::{Config, Pairs},
    upload,
};
use anyhow::{bail, ensure, Context, Result};
use reqwest::{blocking::Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, io::Read, time::Duration};

pub const CHANNELS: [&str; 6] = ["telegram", "cfr2", "s3", "discord", "huggingface", "webdav"];
const ORDINARY: [&str; 4] = ["default", "origin", "index", "short"];

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub follow_folder: bool,
    pub follow_instance: bool,
    pub instance: String,
    pub naming: String,
    pub compress: bool,
    pub failover: bool,
    pub expire: String,
    pub preserve_name: bool,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Defaults {
    pub default_upload_channel: Option<String>,
    pub default_channel_name: Option<String>,
    pub default_upload_folder: Option<String>,
    pub default_upload_name_type: Option<String>,
    pub ai_auto_name_on_upload: Option<bool>,
    pub ai_auto_tag_on_upload: Option<bool>,
    pub file_expiry: Option<Expiry>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Expiry {
    enabled: bool,
    allow_custom: bool,
    default_expire: String,
    options: Vec<String>,
}

type Channels = BTreeMap<String, Vec<String>>;

#[derive(Default, Clone, Serialize)]
pub struct Catalog {
    pub defaults: Option<Defaults>,
    pub channels: Option<Channels>,
    pub errors: Vec<String>,
    pub checked: String,
}

fn channels(v: &Value) -> Result<Channels> {
    let mut result = Channels::new();
    for key in CHANNELS {
        if let Some(items) = v.get(key) {
            let mut names = Vec::new();
            for item in items.as_array().context("渠道列表格式错误")? {
                let name = item["name"].as_str().context("渠道实例缺少名称")?;
                if !name.is_empty() {
                    names.push(name.to_owned());
                }
            }
            result.insert(key.to_owned(), names);
        }
    }
    ensure!(!result.is_empty(), "无法识别渠道列表");
    Ok(result)
}

// Discovery is restricted to the confirmed HTTPS site. Do not send arbitrary
// upload headers, query strings, cookies or custom credentials to read APIs.
fn read(client: &Client, c: &Config, path: &str, auth: bool) -> Result<Value> {
    let mut url = Url::parse(&c.upload_url)?;
    ensure!(
        url.scheme() == "https" && upload::safe_link(&c.upload_url),
        "读取图床配置需要 HTTPS"
    );
    let prefix = url
        .path()
        .trim_end_matches('/')
        .strip_suffix("/upload")
        .context("非标准上传路径，请使用手动设置")?;
    let route = format!("{prefix}/api/{path}");
    url.set_path(&route);
    url.set_query(None);
    url.set_fragment(None);
    let mut request = client.get(url).timeout(Duration::from_secs(6));
    if auth
        && (c.auth.header.eq_ignore_ascii_case("authCode")
            || c.auth.header.eq_ignore_ascii_case("Authorization"))
    {
        request = upload::credential(request, c)?;
    }
    let response = request.send().map_err(|e| {
        anyhow::anyhow!(if e.is_timeout() {
            "读取超时"
        } else {
            "无法连接图床"
        })
    })?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => bail!("请检查授权码或 Token 权限"),
        404 => bail!("接口不可用，可手动配置"),
        code => bail!("HTTP {code}"),
    }
    let mut bytes = Vec::new();
    response.take(524289).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 524288, "配置响应过大");
    let v: Value = serde_json::from_slice(&bytes).context("配置不是有效 JSON")?;
    ensure!(
        v.is_object() && v.get("error").is_none(),
        "无法识别图床配置"
    );
    Ok(v)
}

impl Catalog {
    pub fn fetch(c: &Config, client: &Client) -> Self {
        let mut result = Self::default();
        match read(client, c, "userConfig", false).and_then(|v| {
            ensure!(
                [
                    "fileExpiry",
                    "defaultUploadChannel",
                    "aiNamingAvailable",
                    "defaultUploadFolder",
                    "defaultUploadNameType",
                    "serverRuntime"
                ]
                .iter()
                .any(|k| v.get(k).is_some()),
                "未识别默认设置"
            );
            serde_json::from_value(v).context("默认设置格式不兼容")
        }) {
            Ok(info) => result.defaults = Some(info),
            Err(e) => result.errors.push(format!("网页设置 · {e}")),
        }
        match read(client, c, "channels", true).and_then(|v| channels(&v)) {
            Ok(list) => result.channels = Some(list),
            Err(e) => result.errors.push(format!("可用渠道 · {e}")),
        }
        result.checked = chrono::Local::now().format("%H:%M:%S").to_string();
        result
    }
}

fn valid_folder(path: &str) -> bool {
    !path.contains("..")
        && !path.split('/').any(|s| s == ".")
        && !path
            .chars()
            .any(|ch| ch.is_control() || "\\:*?\"<>| ()[]{}#%^`~;@&=+$,".contains(ch))
}

pub fn normalize(c: &mut Config) {
    if c.provider == "imgbed" {
        if let Ok(mut url) = Url::parse(c.upload_url.trim()) {
            if url.path() == "/" {
                url.set_path("/upload");
                c.upload_url = url.into();
            }
        }
    }
}

pub fn validate(c: &Config) -> Result<()> {
    let b = &c.imgbed;
    let url = Url::parse(&c.upload_url)?;
    let mut auth = false;
    for (key, value) in url.query_pairs() {
        ensure!(
            !matches!(
                key.as_ref(),
                "chunked"
                    | "merge"
                    | "cleanup"
                    | "initChunked"
                    | "uploadId"
                    | "totalChunks"
                    | "sha256"
                    | "file"
                    | "url"
            ),
            "单图上传不能包含分片或清理参数"
        );
        if key == "uploadChannel" {
            ensure!(CHANNELS.contains(&value.as_ref()), "未知存储渠道")
        }
        if key == "uploadNameType" {
            ensure!(
                ORDINARY.contains(&value.as_ref()) || value == "ai",
                "未知命名方式"
            )
        }
        if matches!(key.as_ref(), "autoRetry" | "serverCompress") {
            ensure!(matches!(value.as_ref(), "true" | "false"), "上传开关值无效")
        }
        if key == "authCode" {
            auth = true;
        }
        if b.policy.is_some() {
            ensure!(!reserved(&key), "请先导入地址中的 imgBed 参数");
        }
    }
    let count = c
        .headers
        .keys()
        .filter(|k| k.eq_ignore_ascii_case("Authorization") || k.eq_ignore_ascii_case("authCode"))
        .count();
    ensure!(
        count + usize::from(auth) + usize::from(c.credential_ref.is_some()) <= 1,
        "请仅配置一种图床凭证"
    );
    ensure!(
        !c.request
            .fields
            .keys()
            .any(|k| reserved(k) || matches!(k.as_str(), "file" | "sha256" | "url")),
        "附加表单包含保留参数"
    );
    let Some(p) = &b.policy else {
        ensure!(
            b.upload_channel.is_empty() || CHANNELS.contains(&b.upload_channel.as_str()),
            "未知存储渠道"
        );
        return Ok(());
    };
    ensure!(
        c.request.query.is_empty(),
        "请将 Query 参数迁移到 imgBed 专用设置"
    );
    ensure!(
        b.upload_channel == "web" || CHANNELS.contains(&b.upload_channel.as_str()),
        "请指定有效渠道"
    );
    ensure!(
        valid_folder(&b.upload_folder),
        "目录包含不支持的字符或相对路径"
    );
    ensure!(
        !p.follow_folder || b.upload_folder.is_empty(),
        "跟随网页时请清空固定目录"
    );
    ensure!(
        !p.follow_instance || p.instance.is_empty(),
        "实例设置有冲突"
    );
    ensure!(
        !p.follow_instance || b.upload_channel == "web",
        "固定渠道不能沿用网页实例"
    );
    ensure!(!p.instance.chars().any(char::is_control), "无效渠道实例");
    ensure!(
        matches!(p.naming.as_str(), "" | "server" | "web" | "legacy:ai")
            || ORDINARY.contains(&p.naming.as_str())
            || p.naming
                .strip_prefix("legacy:")
                .is_some_and(|n| ORDINARY.contains(&n)),
        "未知命名方式"
    );
    Ok(())
}

pub fn reserved(key: &str) -> bool {
    matches!(
        key,
        "uploadChannel"
            | "uploadFolder"
            | "channelName"
            | "authCode"
            | "serverCompress"
            | "autoRetry"
            | "uploadNameType"
            | "namingPolicy"
            | "expire"
            | "returnFormat"
            | "responseFormat"
    )
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Plan {
    pub month: String,
    pub name: String,
    pub params: Option<Pairs>,
}
impl Default for Plan {
    fn default() -> Self {
        let now = chrono::Local::now();
        Self {
            month: now.format("%Y/%m").to_string(),
            name: now.format("clipboard-%Y%m%d-%H%M%S-%3f").to_string(),
            params: None,
        }
    }
}

// Only a preserved PNG can contain an animation after capture and encoding.
pub fn animated_png(data: &[u8]) -> bool {
    let Some(mut rest) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    while rest.len() >= 12 {
        match &rest[4..8] {
            b"acTL" => return true,
            b"IDAT" | b"IEND" => return false,
            _ => {}
        }
        let size = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        let Some(next) = rest.get(size.saturating_add(12)..) else {
            return false;
        };
        rest = next;
    }
    false
}

pub fn resolve(c: &Config, catalog: &Catalog, month: &str, bytes: usize) -> Result<Pairs> {
    let b = &c.imgbed;
    let p = b.policy.as_ref().context("尚未迁移的配置")?;
    let web = || {
        catalog
            .defaults
            .as_ref()
            .context("网页默认值不可用，请刷新配置或指定本机选项")
    };
    let channel = if b.upload_channel == "web" {
        web()?
            .default_upload_channel
            .as_deref()
            .filter(|s| !s.is_empty())
            .context("网页默认渠道未配置，请选择固定渠道")?
    } else {
        &b.upload_channel
    };
    ensure!(CHANNELS.contains(&channel), "未知的网页默认渠道");
    let list = catalog.channels.as_ref().and_then(|ch| ch.get(channel));
    if b.upload_channel == "web" || catalog.channels.is_some() {
        ensure!(
            list.is_some_and(|l| !l.is_empty()),
            "所选渠道不可用，请刷新或选择其他渠道"
        );
    }
    let mut out = Pairs::new();
    out.insert("uploadChannel".into(), channel.into());
    let instance = if p.follow_instance {
        web()?.default_channel_name.as_deref().unwrap_or_default()
    } else {
        p.instance.trim()
    };
    if !instance.is_empty() {
        ensure!(
            list.is_some_and(|l| l.iter().any(|s| s == instance)),
            "指定实例不可用或无法核对，请刷新渠道列表"
        );
        out.insert("channelName".into(), instance.into());
    }
    let folder = if p.follow_folder {
        web()?
            .default_upload_folder
            .as_deref()
            .context("网页目录未知，请选择根目录或指定目录")?
    } else {
        &b.upload_folder
    };
    ensure!(valid_folder(folder), "目录包含不支持的字符或相对路径");
    let mut segments: Vec<_> = folder.split('/').filter(|part| !part.is_empty()).collect();
    if b.auto_date_folder {
        segments.push(month);
    }
    if !segments.is_empty() {
        out.insert("uploadFolder".into(), segments.join("/"));
    }
    if channel == "telegram" {
        out.insert(
            "serverCompress".into(),
            (p.compress && bytes < 10 * 1024 * 1024).to_string(),
        );
    }
    out.insert("autoRetry".into(), p.failover.to_string());
    match p.naming.as_str() {
        "" | "server" => {}
        mode if mode.starts_with("legacy:") => {
            out.insert("uploadNameType".into(), mode[7..].into());
        }
        mode => {
            let name = if mode == "web" {
                web()?
                    .default_upload_name_type
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("default")
            } else {
                mode
            };
            ensure!(ORDINARY.contains(&name), "无法识别网页命名规则");
            out.insert("uploadNameType".into(), name.into());
            out.insert("namingPolicy".into(), "auto".into());
        }
    }
    if !p.expire.is_empty() {
        let expiry = web()?.file_expiry.as_ref().context("图床不支持有效期")?;
        ensure!(
            expiry.enabled && expiry.allow_custom && expiry.options.contains(&p.expire),
            "文件有效期已不可用，请重新选择"
        );
        out.insert("expire".into(), p.expire.clone());
    }
    out.insert("responseFormat".into(), "object".into());
    Ok(out)
}

// The scheduler owns this cache. Network work never runs on the event loop.
#[derive(Default)]
pub struct Discovery {
    pub ready: Option<(std::time::Instant, std::sync::Arc<Catalog>)>,
    pub loading: bool,
}
impl Discovery {
    pub fn refresh(
        &mut self,
        c: &std::sync::Arc<Config>,
        client: &Client,
        tx: &crossbeam_channel::Sender<(String, std::sync::Arc<Catalog>)>,
        force: bool,
    ) {
        if self.loading || c.provider != "imgbed" {
            return;
        }
        if !force
            && self.ready.as_ref().is_some_and(|(at, info)| {
                at.elapsed().as_secs() < if info.errors.is_empty() { 300 } else { 30 }
            })
        {
            return;
        }
        self.loading = true;
        self.ready = None;
        let client = client.clone();
        let tx = tx.clone();
        let c = c.clone();
        std::thread::spawn(move || {
            let info = Catalog::fetch(&c, &client);
            let _ = tx.send((c.target(), std::sync::Arc::new(info)));
        });
    }
}

pub fn verify_pinned(params: &Pairs, catalog: &Catalog) -> Result<()> {
    let channel = params.get("uploadChannel").context("上传计划缺少渠道")?;
    ensure!(CHANNELS.contains(&channel.as_str()), "渠道无效");
    let list = catalog.channels.as_ref().and_then(|c| c.get(channel));
    if catalog.channels.is_some() {
        ensure!(list.is_some_and(|l| !l.is_empty()), "原渠道不可用");
    }
    if let Some(name) = params.get("channelName") {
        ensure!(list.is_some_and(|l| l.contains(name)), "原实例不可用");
    }
    if let Some(expire) = params.get("expire") {
        ensure!(
            catalog
                .defaults
                .as_ref()
                .and_then(|d| d.file_expiry.as_ref())
                .is_some_and(|e| e.enabled && e.allow_custom && e.options.contains(expire)),
            "原文件有效期已不可用"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn config() -> Config {
        crate::config::parse("provider: imgbed\nupload_url: https://img.example.org\nimgbed:\n  upload_channel: telegram\n  policy: {}").unwrap()
    }
    fn info() -> Catalog {
        Catalog{
            defaults:Some(serde_json::from_value(json!({"defaultUploadChannel":"s3","defaultChannelName":"one","defaultUploadFolder":"wall","defaultUploadNameType":"short","aiAutoNameOnUpload":true,"fileExpiry":{"enabled":true,"allowCustom":true,"options":["1d","7d"],"defaultExpire":"7d"}})).unwrap()),
            channels:Some(channels(&json!({"telegram":[{"name":"tg"}],"s3":[{"name":"one"},{"name":"two"}],"webdav":[]})).unwrap()),
            ..Default::default()
        }
    }

    #[test]
    fn naming_tracks_server_or_explicit_fallback() {
        let mut c = config();
        assert_eq!(c.upload_url, "https://img.example.org/upload");
        assert!(c == crate::config::parse(&serde_yaml::to_string(&c).unwrap()).unwrap());
        for (mode, expected, auto) in [
            ("server", "", false),
            ("web", "short", true),
            ("default", "default", true),
            ("origin", "origin", true),
            ("index", "index", true),
            ("short", "short", true),
            ("legacy:origin", "origin", false),
            ("legacy:ai", "ai", false),
        ] {
            c.imgbed.policy.as_mut().unwrap().naming = mode.into();
            let out = resolve(&c, &info(), "2026/12", 1).unwrap();
            assert_eq!(
                out.get("uploadNameType").map_or("", String::as_str),
                expected
            );
            assert_eq!(out.contains_key("namingPolicy"), auto);
        }
    }

    #[test]
    fn web_defaults_and_revoked_permissions() {
        let mut c = config();
        c.imgbed.upload_channel = "web".into();
        let p = c.imgbed.policy.as_mut().unwrap();
        p.follow_instance = true;
        p.follow_folder = true;
        p.expire = "1d".into();
        assert!(resolve(&c, &Catalog::default(), "", 1).is_err());
        let mut site = info();
        let out = resolve(&c, &site, "", 1).unwrap();
        assert_eq!(out["uploadChannel"], "s3");
        assert_eq!(out["uploadFolder"], "wall");
        assert_eq!(out["channelName"], "one");
        assert_eq!(out["expire"], "1d");
        assert!(!out.contains_key("serverCompress"));
        site.defaults
            .as_mut()
            .unwrap()
            .file_expiry
            .as_mut()
            .unwrap()
            .allow_custom = false;
        assert!(verify_pinned(&out, &site).is_err());
        assert!(resolve(&c, &site, "", 1).is_err());
        let mut site = info();
        site.channels
            .as_mut()
            .unwrap()
            .get_mut("s3")
            .unwrap()
            .remove(0);
        assert!(resolve(&c, &site, "", 1).is_err());
        assert!(verify_pinned(&out, &site).is_err());
        site.defaults.as_mut().unwrap().default_upload_channel = None;
        assert!(resolve(&c, &site, "", 1).is_err());
    }

    #[test]
    fn manual_fallback_empty_list_and_compression() {
        let mut c = config();
        let mut site = Catalog::default();
        let out = resolve(&c, &site, "", 1).unwrap();
        assert!(!out.contains_key("uploadFolder"));
        c.imgbed.policy.as_mut().unwrap().compress = true;
        assert_eq!(resolve(&c, &site, "", 1).unwrap()["serverCompress"], "true");
        assert_eq!(
            resolve(&c, &site, "", 10 * 1024 * 1024).unwrap()["serverCompress"],
            "false"
        );
        assert!(animated_png(b"\x89PNG\r\n\x1a\n\0\0\0\x08acTL1234"));
        assert!(!animated_png(b"\x89PNG\r\n\x1a\n\0\0\0\x08IDATacTL"));
        site.channels = Some(channels(&json!({"telegram":[]})).unwrap());
        assert!(resolve(&c, &site, "", 1).is_err());
        assert!(channels(&json!({"error":"Unauthorized"})).is_err());
    }

    #[test]
    fn reserved_input_is_rejected() {
        for query in [
            "uploadChannel=external",
            "authCode=test",
            "merge=true",
            "uploadFolder=test",
            "initChunked=true",
            "sha256=test",
        ] {
            let mut c = config();
            c.upload_url.push('?');
            c.upload_url.push_str(query);
            assert!(c.validate().is_err());
        }
        let mut c = config();
        c.imgbed.upload_folder = "../a".into();
        assert!(c.validate().is_err());
        c.imgbed.upload_folder.clear();
        c.request.fields.insert("sha256".into(), "fixed".into());
        assert!(c.validate().is_err());
    }
}
