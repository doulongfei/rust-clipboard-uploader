use crate::config::{self, Config, Mapping};
use crate::imgbed::{self, Plan};
use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{
    blocking::{multipart, Client, RequestBuilder},
    header::{HeaderName, HeaderValue},
    Url,
};
use serde_json::Value;
use std::{io::Read, time::Duration};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Link {
    pub url: String,
    pub original_url: String,
    pub src: String,
    pub public_url: String,
    pub file_name: String,
    pub expires_at: String,
}
impl Link {
    #[cfg(target_os = "macos")]
    pub fn preview<'a>(&'a self, display: &'a str) -> Option<&'a str> {
        (!self.expired()).then_some(if self.original_url.is_empty() {
            display
        } else {
            &self.original_url
        })
    }
    pub fn select(&self, c: &Config, display: &mut String) {
        if c.provider != "imgbed" || self.original_url.is_empty() {
            return;
        }
        if absolute(&self.original_url)
            .is_ok_and(|u| absolute(&c.upload_url).is_ok_and(|v| v.origin() == u.origin()))
        {
            *display = if c.imgbed.prefer_public_url && safe_link(&self.public_url) {
                self.public_url.clone()
            } else {
                self.original_url.clone()
            };
        }
    }
    pub fn expired(&self) -> bool {
        self.expires_at
            .parse::<i64>()
            .ok()
            .is_some_and(|n| n > 0 && n <= chrono::Utc::now().timestamp_millis())
            || chrono::DateTime::parse_from_rfc3339(&self.expires_at)
                .is_ok_and(|t| t <= chrono::Utc::now())
    }
}
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("{0}")]
    Reject(String),
    #[error("{0}")]
    Retry(String, Option<u64>),
    #[error("结果未知，请核对图床后再重试 · {0}")]
    Unknown(String),
    #[error("HTTP {0} · 链接解析失败，图床可能已保存。请调整解析规则后重新解析")]
    Unparsed(u16, String),
}
fn absolute(s: &str) -> Result<Url> {
    ensure!(
        !s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\'),
        "链接包含非法字符"
    );
    let u = Url::parse(s).map_err(|_| anyhow!("需要完整的 HTTP(S) 地址"))?;
    ensure!(
        matches!(u.scheme(), "https" | "http")
            && u.has_host()
            && u.username().is_empty()
            && u.password().is_none(),
        "链接协议或凭证不合法"
    );
    Ok(u)
}
pub fn safe_link(s: &str) -> bool {
    absolute(s).is_ok()
}
fn resolve(s: &str, base: Option<&str>) -> Result<String> {
    if absolute(s).is_ok() {
        return Ok(s.to_owned());
    }
    let b = absolute(base.context("缺少有效的绝对链接或 base_url")?)?;
    ensure!(
        !s.is_empty()
            && !s.starts_with("//")
            && !s.contains('\\')
            && !s.chars().any(char::is_whitespace)
            && Url::parse(s).is_err(),
        "无效相对路径"
    );
    let link = b.join(s)?;
    ensure!(link.origin() == b.origin(), "相对路径跨域");
    absolute(link.as_str())?;
    Ok(link.into())
}
fn pointer(p: &str) -> Result<()> {
    ensure!(
        p.is_empty() || p.starts_with('/'),
        "路径应使用 /data/url 形式"
    );
    let mut chars = p.chars();
    while let Some(ch) = chars.next() {
        if ch == '~' {
            ensure!(
                matches!(chars.next(), Some('0' | '1')),
                "JSON Pointer 转义有误"
            );
        }
    }
    Ok(())
}
fn steps(rule: &str) -> Result<Vec<String>> {
    let s = rule.strip_prefix("json.").unwrap_or(rule);
    if rule == "json" {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for part in s.split('.') {
        ensure!(!part.is_empty(), "响应路径存在空字段");
        let mut it = part.split('[');
        let key = it.next().unwrap_or_default();
        ensure!(!key.contains(']'), "数组下标格式无效");
        if !key.is_empty() {
            out.push(key.to_owned());
        }
        for i in it {
            let idx = i.strip_suffix(']').context("数组下标未闭合")?;
            out.push(idx.parse::<usize>().context("数组下标无效")?.to_string());
        }
    }
    Ok(out)
}
fn simple<'a>(mut v: &'a Value, rule: &str) -> Result<&'a str> {
    let keys = steps(rule)?;
    if keys.is_empty() && v.is_array() {
        v = &v[0];
    }
    for key in keys {
        v = if let Ok(idx) = key.parse::<usize>() {
            &v[idx]
        } else {
            if v.is_array() {
                v = &v[0];
            }
            &v[key.as_str()]
        };
    }
    v.as_str().context("配置路径未指向链接字符串")
}
fn read_field(v: &Value, p: &Option<String>) -> String {
    p.as_ref()
        .and_then(|k| v.pointer(k))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}
fn expiry(v: &Value, p: &Option<String>) -> String {
    match p.as_ref().and_then(|key| v.pointer(key)) {
        Some(Value::Number(n)) if n.is_u64() => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}
fn resolve_response(c: &Config, s: &str, base: Option<&str>) -> Result<String> {
    let fallback = s.starts_with("/file/").then_some(c.upload_url.as_str());
    resolve(s, base.or(fallback))
}

fn mapped(c: &Config, v: &Value, m: &Mapping) -> Result<Link> {
    if let Some(test) = &m.success {
        if v.pointer(&test.path) != Some(&test.equals) {
            let reason = read_field(v, &m.error_message);
            bail!(
                "业务条件 {} 不满足 {}",
                test.path,
                reason
                    .chars()
                    .filter(|x| !x.is_control())
                    .take(120)
                    .collect::<String>()
            );
        }
    }
    for k in &m.url_paths {
        let s = match v.pointer(k) {
            None | Some(Value::Null) => continue,
            Some(Value::String(s)) if s.trim().is_empty() => continue,
            Some(Value::String(s)) => s,
            _ => bail!("字段 {k} 需要字符串"),
        };
        return Ok(Link {
            url: resolve_response(c, s, m.base_url.as_deref())?,
            original_url: String::new(),
            src: read_field(v, &m.src),
            public_url: read_field(v, &m.public_url),
            file_name: read_field(v, &m.file_name),
            expires_at: expiry(v, &m.expires_at),
        });
    }
    bail!("响应缺少有效链接字段 {}", m.url_paths.join(", "))
}
pub fn parse(c: &Config, text: &str) -> Result<Link> {
    let rule = c.response.as_deref().unwrap_or("text").trim();
    let plain = c.provider == "custom_http"
        && c.response_map.is_none()
        && (rule == "text" || rule.is_empty());
    if plain && !text.trim_start().starts_with(['{', '[']) {
        return Ok(Link {
            url: resolve_response(c, text.trim(), None)?,
            ..Default::default()
        });
    }
    let j: Value = serde_json::from_str(text).context("无效的 JSON 响应")?;
    let item = if j.is_array() { &j[0] } else { &j };
    if c.provider == "imgbed" || c.response_map.is_none() {
        ensure!(
            item["success"] != false
                && item["ok"] != false
                && (item["error"].is_null() || item["error"] == false),
            "图床报告上传失败"
        );
    }
    if plain {
        ensure!(
            item["src"]
                .as_str()
                .is_some_and(|s| s.starts_with("/file/"))
                && item["code"].is_null()
                && item["status"].is_null(),
            "返回了 JSON，请配置响应路径"
        );
    }
    if c.provider == "imgbed" || plain {
        let origin = absolute(&c.upload_url)?.origin();
        let src = item["src"].as_str().unwrap_or_default();
        let public = item["publicUrl"]
            .as_str()
            .filter(|v| safe_link(v))
            .unwrap_or_default();
        let url = item["url"]
            .as_str()
            .filter(|v| safe_link(v))
            .unwrap_or_default();
        let source = resolve(src, Some(&origin.ascii_serialization())).unwrap_or_default();
        let original_url = [url, source.as_str()]
            .into_iter()
            .find(|s| {
                absolute(s).is_ok_and(|u| {
                    u.origin() == origin
                        && u.path().starts_with("/file/")
                        && u.query().is_none()
                        && u.fragment().is_none()
                })
            })
            .unwrap_or_default()
            .to_owned();
        let primary = if c.imgbed.prefer_public_url && c.provider == "imgbed" {
            public
        } else {
            ""
        };
        let url = [
            primary,
            if c.provider == "imgbed" {
                &original_url
            } else {
                ""
            },
            url,
            source.as_str(),
            public,
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .context("响应缺少有效链接")?;
        return Ok(Link {
            url: url.into(),
            original_url,
            src: src.into(),
            public_url: public.into(),
            expires_at: expiry(item, &Some("/expiresAt".into())),
            ..Default::default()
        });
    }
    if let Some(m) = &c.response_map {
        return mapped(c, &j, m);
    }
    let url = resolve_response(c, simple(&j, rule)?, None)?;
    Ok(Link {
        url,
        src: item["src"].as_str().unwrap_or_default().to_owned(),
        ..Default::default()
    })
}
fn json_body(c: &Config, data: &[u8]) -> Result<Value> {
    let mut v = c.request.json.clone();
    let p = &c.request.image_pointer;
    pointer(p)?;
    let (parent, key) = p.rsplit_once('/').context("请指定 JSON 图片字段")?;
    let key = key.replace("~1", "/").replace("~0", "~");
    let obj = v
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .context("图片字段父对象不存在")?;
    ensure!(
        !key.is_empty() && !obj.contains_key(&key),
        "图片字段为空或已有值"
    );
    obj.insert(key, Value::String(STANDARD.encode(data)));
    Ok(v)
}
fn endpoint(c: &Config) -> Result<Url> {
    planned_endpoint(c, &Plan::default())
}
pub fn planned_endpoint(c: &Config, plan: &Plan) -> Result<Url> {
    let mut url = absolute(&c.upload_url)?;
    ensure!(url.fragment().is_none(), "地址不能包含锚点");
    ensure!(
        url.scheme() == "https" || c.confirm_http,
        "请明确确认明文 HTTP 传输"
    );
    let mut pairs = c.request.query.clone();
    if c.provider == "imgbed" {
        imgbed::validate(c)?;
        for (key, val) in &pairs {
            let valid = match key.as_str() {
                "serverCompress" | "autoRetry" => matches!(val.as_str(), "true" | "false"),
                "channelName" => !val.trim().is_empty(),
                "uploadNameType" => {
                    matches!(val.as_str(), "default" | "origin" | "index" | "short")
                }
                "namingPolicy" => val == "auto",
                _ => false,
            };
            ensure!(valid, "请检查 imgBed 专用参数");
        }
        let mut seen = std::collections::HashSet::new();
        for (key, _) in url.query_pairs() {
            ensure!(seen.insert(key), "上传地址包含重复参数，请先提取参数");
        }
        if url.query_pairs().any(|(k, _)| k == "authCode") {
            ensure!(
                !(c.credential_ref.is_some() && c.auth.header.eq_ignore_ascii_case("authCode"))
                    && !c.headers.keys().any(|k| k.eq_ignore_ascii_case("authCode")),
                "请只在一个位置配置 authCode"
            );
        }
        if let Some(params) = &plan.params {
            ensure!(
                c.imgbed.policy.is_some()
                    && params
                        .keys()
                        .all(|k| imgbed::reserved(k) && k != "authCode"),
                "无效的上传计划"
            );
            pairs = params.clone();
        } else {
            let mut path = c.imgbed.upload_folder.trim_matches('/').to_owned();
            if c.imgbed.auto_date_folder {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(&plan.month);
            }
            if !path.is_empty() {
                pairs.insert("uploadFolder".into(), path);
            }
            if !c.imgbed.upload_channel.is_empty() {
                pairs.insert("uploadChannel".into(), c.imgbed.upload_channel.clone());
            }
            if !url.query_pairs().any(|(k, _)| k == "responseFormat") {
                pairs.insert("responseFormat".into(), "object".into());
            }
        }
    }
    for (key, val) in pairs {
        if let Some((_, old)) = url.query_pairs().find(|(k, _)| k == key.as_str()) {
            ensure!(
                c.provider == "imgbed" && old == val,
                "查询参数冲突，请核对地址与表单"
            );
            continue;
        }
        url.query_pairs_mut().append_pair(&key, &val);
    }
    Ok(url)
}
pub fn validate(c: &Config) -> Result<()> {
    endpoint(c)?;
    ensure!(
        matches!(c.provider.as_str(), "custom_http" | "imgbed")
            && matches!(c.method.as_str(), "POST" | "PUT"),
        "未知接口类型或请求方法"
    );
    ensure!(
        matches!(
            c.request.body.as_str(),
            "multipart" | "binary" | "json_base64"
        ),
        "请求体类型错误"
    );
    if c.provider == "imgbed" {
        ensure!(
            c.request.body == "multipart" && c.file_field == "file" && c.method == "POST",
            "imgBed 需要 POST 和 file 表单字段"
        );
    }
    if c.request.body == "multipart" {
        ensure!(
            !c.file_field.trim().is_empty() && !c.request.fields.contains_key(&c.file_field),
            "文件字段为空或冲突"
        );
    } else {
        ensure!(
            c.request.fields.is_empty(),
            "附加表单字段仅适用于 multipart"
        );
    }
    if c.request.body == "json_base64" {
        json_body(c, b"")?;
    }
    ensure!(
        c.request
            .fields
            .keys()
            .chain(c.request.query.keys())
            .all(|s| !s.trim().is_empty()),
        "请填写参数名"
    );
    let mut names = std::collections::HashSet::new();
    for (k, v) in c.headers.iter().chain(
        c.credential_ref
            .iter()
            .map(|_| (&c.auth.header, &c.auth.prefix)),
    ) {
        let name = HeaderName::from_bytes(k.as_bytes())?;
        ensure!(
            !matches!(
                name.as_str(),
                "host" | "content-length" | "content-type" | "transfer-encoding" | "connection"
            ) && names.insert(name),
            "请求头重复或由客户端管理"
        );
        HeaderValue::from_str(v)?;
    }
    if let Some(m) = &c.response_map {
        ensure!(
            c.response.is_none() && m.format == "json" && !m.url_paths.is_empty(),
            "高级映射需要 url_paths，且不可同时配置 response"
        );
        for p in m.url_paths.iter().chain(
            [
                &m.src,
                &m.error_message,
                &m.public_url,
                &m.file_name,
                &m.expires_at,
            ]
            .into_iter()
            .flatten(),
        ) {
            pointer(p)?;
        }
        if let Some(cond) = &m.success {
            pointer(&cond.path)?;
        }
        if let Some(b) = &m.base_url {
            absolute(b)?;
        }
    } else if let Some(r) = &c.response {
        if !r.trim().is_empty() && r.trim() != "text" {
            steps(r.trim())?;
        }
    }
    Ok(())
}
pub fn client(c: &Config) -> Result<Client> {
    Ok(Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(c.upload.timeout_seconds))
        .connect_timeout(Duration::from_secs(c.upload.connect_timeout_seconds))
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(30))
        .build()?)
}
pub fn credential(mut r: RequestBuilder, c: &Config) -> Result<RequestBuilder> {
    if let Some(id) = &c.credential_ref {
        let mut v = HeaderValue::from_str(&format!("{}{}", c.auth.prefix, config::secret(id)?))?;
        v.set_sensitive(true);
        r = r.header(c.auth.header.as_str(), v);
    }
    Ok(r)
}
fn request(client: &Client, c: &Config, data: &[u8], plan: &Plan) -> Result<RequestBuilder> {
    let webp = c.image.format == "webp";
    ensure!(
        c.provider != "imgbed" || c.imgbed.policy.is_none() || plan.params.is_some(),
        "尚未解析上传目标"
    );
    let url = planned_endpoint(c, plan)?;
    let hf = c.provider == "imgbed"
        && url
            .query_pairs()
            .any(|(k, v)| k == "uploadChannel" && v == "huggingface");
    let mut r = if c.method == "PUT" {
        client.put(url)
    } else {
        client.post(url)
    };
    for (k, v) in &c.headers {
        r = r.header(k.as_str(), v.as_str());
    }
    r = credential(r, c)?;
    let (mime, name) = if webp {
        ("image/webp", "clipboard.webp")
    } else {
        ("image/png", "screenshot.png")
    };
    let name =
        if c.provider == "imgbed" && c.imgbed.policy.as_ref().is_some_and(|p| p.preserve_name) {
            format!("{}.{}", plan.name, if webp { "webp" } else { "png" })
        } else {
            name.to_owned()
        };
    Ok(match c.request.body.as_str() {
        "json_base64" => r.json(&json_body(c, data)?),
        "binary" => r.header("Content-Type", mime).body(data.to_vec()),
        _ => {
            let file = multipart::Part::bytes(data.to_vec())
                .file_name(name)
                .mime_str(mime)?;
            let mut form = multipart::Form::new().part(c.file_field.clone(), file);
            if hf {
                let digest = ring::digest::digest(&ring::digest::SHA256, data);
                let mut hex = String::with_capacity(64);
                for byte in digest.as_ref() {
                    use std::fmt::Write;
                    write!(&mut hex, "{byte:02x}")?;
                }
                form = form.text("sha256", hex);
            }
            for (k, v) in &c.request.fields {
                form = form.text(k.clone(), v.clone());
            }
            r.multipart(form)
        }
    })
}
pub fn send(
    client: &Client,
    c: &Config,
    data: &[u8],
    plan: &Plan,
    processing: impl FnOnce(),
) -> std::result::Result<Link, Failure> {
    use Failure::*;
    let req = request(client, c, data, plan).map_err(|e| Reject(e.to_string()))?;
    let resp = req.send().map_err(|e| {
        let mut source: Option<&dyn std::error::Error> = Some(&e);
        while let Some(err) = source {
            let t = err.to_string().to_ascii_lowercase();
            if ["certificate", "tls", "ssl"].iter().any(|p| t.contains(p)) {
                return Reject("TLS 证书或连接错误".into());
            }
            source = err.source();
        }
        if e.is_connect() {
            Retry("无法连接上传服务".into(), None)
        } else if e.is_builder() {
            Reject("请求参数无效".into())
        } else {
            Unknown("连接中断或超时".into())
        }
    })?;
    processing();
    let code = resp.status();
    if code.as_u16() == 429 {
        let delay = resp
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| {
                s.parse().ok().or_else(|| {
                    chrono::DateTime::parse_from_rfc2822(s)
                        .ok()
                        .map(|d| (d.timestamp() - chrono::Utc::now().timestamp()).max(1) as u64)
                })
            });
        return Err(Retry("HTTP 429 限流".into(), delay));
    }
    if code.is_server_error() || code.as_u16() == 202 {
        return Err(Unknown(code.to_string()));
    }
    if !code.is_success() {
        return Err(Reject(format!("HTTP {code}")));
    }
    let max = c.upload.max_response_bytes;
    let mut bytes = Vec::new();
    resp.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Unknown("响应读取失败".into()))?;
    if bytes.len() as u64 > max {
        return Err(Unknown("响应过大".into()));
    }
    let body = std::str::from_utf8(&bytes).map_err(|_| Unknown("返回内容不是 UTF-8".into()))?;
    parse(c, body).map_err(|_| match sample(body) {
        Some(json) => Unparsed(code.as_u16(), json),
        None => Unknown(format!("HTTP {code}，无法解析链接，请核对响应格式")),
    })
}

// Keep only link candidates and status fields in memory. Never retain the raw body.
fn sample(body: &str) -> Option<String> {
    fn scrub(v: &mut Value, found: &mut bool) {
        match v {
            Value::Object(map) => {
                map.retain(|key, _| {
                    let k = key.to_ascii_lowercase();
                    ![
                        "secret",
                        "token",
                        "auth",
                        "password",
                        "cookie",
                        "key",
                        "signature",
                    ]
                    .iter()
                    .any(|name| k.contains(name))
                });
                for item in map.values_mut() {
                    scrub(item, found);
                }
            }
            Value::Array(items) => {
                for item in items {
                    scrub(item, found);
                }
            }
            Value::String(s) => {
                if (safe_link(s) || s.starts_with("/file/")) && !s.contains(['?', '#']) {
                    *found = true;
                } else {
                    *v = serde_json::json!({});
                }
            }
            _ => {}
        }
    }
    if body.len() > 65536 {
        return None;
    }
    let mut value: Value = serde_json::from_str(body).ok()?;
    let item = if value.is_array() { &value[0] } else { &value };
    if item["success"] == false
        || item["ok"] == false
        || !(item["error"].is_null() || item["error"] == false)
    {
        return None;
    }
    let mut found = false;
    scrub(&mut value, &mut found);
    found.then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bed_params_are_sent_once() {
        let mut c = Config {
            provider: "imgbed".into(),
            upload_url: "https://example.org/upload?uploadChannel=telegram&uploadFolder=demo"
                .into(),
            ..Default::default()
        };
        c.imgbed.upload_channel = "telegram".into();
        c.imgbed.upload_folder = "demo".into();
        c.request
            .query
            .insert("serverCompress".into(), "false".into());
        let url = endpoint(&c).unwrap();
        assert_eq!(url.query_pairs().count(), 4);
        assert!(url.as_str().contains("serverCompress=false"));
        c.imgbed.upload_folder = "other".into();
        assert!(endpoint(&c).is_err());
    }

    #[test]
    fn recover_with_edited_rule_without_resending() {
        let body = r#"{"data":{"image":"/file/test.png","token":"https://hidden"},"debug":"secret","url":"https://example.org/path?key=value"}"#;
        let mut c = Config {
            upload_url: "https://example.org/upload?authCode=dummy".into(),
            ..Default::default()
        };
        assert!(parse(&c, body).is_err());
        let clean = sample(body).unwrap();
        for key in ["secret", "hidden", "value"] {
            assert!(!clean.contains(key));
        }
        c.response = Some("json.data.image".into());
        assert_eq!(
            parse(&c, &clean).unwrap().url,
            "https://example.org/file/test.png"
        );
        assert!(sample("not json").is_none());
    }
}
