//! Main-thread adapter. AppKit callbacks enqueue commands, never borrow App reentrantly.
mod preview;
use super::*;
use crate::macos;
use anyhow::{bail, Context};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    ffi::{c_char, CStr, CString},
};

const DOCUMENT: &str = concat!(
    include_str!("../../web/index.html"),
    "<style>",
    include_str!("../../web/app.css"),
    "</style></head><body>",
    include_str!("../../web/window.html"),
    "<script nonce=\"local-ui\">(()=>{'use strict';\n",
    include_str!("../../web/icons.js"),
    include_str!("../../web/settings.js"),
    include_str!("../../web/imgbed.js"),
    include_str!("../../web/app.js"),
    "})();</script></body></html>"
);

extern "C" {
    fn rcu_web_install(html: *const c_char, receive: extern "C" fn(*const c_char)) -> bool;
    fn rcu_web_publish(json: *const c_char);
    fn rcu_web_token(host: *const c_char);
    fn rcu_web_pick(directory: bool);
}

thread_local! {
    static INBOX: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}
extern "C" fn receive(text: *const c_char) {
    // The Objective-C caller owns the string for the duration of this call.
    let bytes = unsafe { CStr::from_ptr(text) }.to_bytes();
    if let Ok(message) = serde_json::from_slice(bytes) {
        INBOX.with(|q| q.borrow_mut().push(message));
        macos::wake_ui();
    }
}

#[derive(Default)]
pub(super) struct Desktop {
    images: preview::Pool,
    pub catalog_dirty: bool,
    pub installed: bool,
    pub rows: bool,
    pub history: bool,
    pub recent: Vec<Record>,
    pub navigate: Option<usize>,
    online: bool,
    config: Option<Arc<Config>>,
    token_target: String,
    status: String,
    login: i32,
    force_config: bool,
    smoke: bool,
}
impl Desktop {
    pub fn install(&mut self) {
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let page = DOCUMENT.replace("local-ui", &nonce);
        let html = CString::new(page).expect("invalid embedded UI");
        self.installed = unsafe { rcu_web_install(html.as_ptr(), receive) };
        self.smoke = std::env::args().any(|arg| arg == "--macos-ui-test");
        if self.smoke {
            assert!(
                self.installed,
                "Cannot attach WebKit to the application window"
            );
        }
    }
}

fn publish(packet: Value) {
    if let Ok(json) = CString::new(packet.to_string()) {
        unsafe { rcu_web_publish(json.as_ptr()) };
    }
}
fn thumbnail(bytes: Option<&[u8]>) -> Option<String> {
    bytes
        .filter(|image| image.len() <= 256 * 1024)
        .map(|image| STANDARD.encode(image))
}
fn record(r: &Record) -> Value {
    json!({
        "id": r.id.to_string(), "source": r.source, "url": r.url,
        "date": r.date, "src": r.src, "dimensions": r.dimensions,
        "preview":r.link.original_url,"expires":r.link.expires_at,"expired":r.link.expired(),
        "thumb": thumbnail(r.thumb.as_deref())
    })
}
fn task(row: &Row) -> Value {
    let wait = match row.status {
        Status::Waiting(t) => t.saturating_duration_since(Instant::now()).as_millis(),
        _ => 0,
    };
    json!({
        "id":row.id, "state":row.status.label(), "label": row.label, "wait":wait,
        "preview":row.link.original_url,"expires":row.link.expires_at,"expired":row.link.expired(),
        "reason":row.message, "url":row.url, "original":row.original.strong_count()>0
    })
}
fn text<'a>(msg: &'a Value, field: &str) -> Result<&'a str> {
    msg[field].as_str().context("缺少字段")
}

impl App {
    pub(super) fn publish_desktop(&mut self) {
        if !self.web.online {
            return;
        }
        let mut packet = json!({});
        let state = self.state();
        if self.web.status != state {
            self.web.status = state.into();
            packet["state"] = json!(state);
            packet["paused"] = json!(self.paused);
        }
        let current = self.web.config.as_ref();
        if self.web.catalog_dirty || self.web.force_config {
            packet["catalog"] = json!(self.catalog.as_deref());
            self.web.catalog_dirty = false;
        }
        if self.web.force_config || !current.is_some_and(|c| Arc::ptr_eq(c, &self.saved)) {
            self.web.config = Some(self.saved.clone());
            packet["config"] = json!(&*self.saved);
            packet["reset"] = json!(self.web.force_config);
            packet["valid"] = json!(self.valid);
            packet["version"] = json!(env!("CARGO_PKG_VERSION"));
            packet["login"] = json!(self.web.login);
            packet["smoke"] = json!(self.web.smoke);
            self.web.force_config = false;
        }
        if self.web.rows {
            self.web.rows = false;
            packet["tasks"] = Value::Array(self.rows.iter().map(task).collect());
        }
        if self.web.history {
            self.web.history = false;
            packet["history"] = Value::Array(self.history.iter().map(record).collect());
            packet["recent"] = Value::Array(self.web.recent.iter().map(record).collect());
            packet["page"] = json!(self.page);
            packet["query"] = json!(self.search);
        }
        if let Some(page) = self.web.navigate.take() {
            packet["navigate"] = json!(page);
        }
        if !self.notice.is_empty() {
            packet["notice"] = json!(std::mem::take(&mut self.notice));
        }
        if packet.as_object().is_some_and(|o| !o.is_empty()) {
            publish(packet);
        }
    }

    pub(super) fn dispatch_desktop(&mut self, ctx: &egui::Context) {
        for msg in INBOX.with(|q| q.take()) {
            if let Err(e) = self.desktop_action(ctx, &msg) {
                publish(json!({"error":e.to_string()}));
            }
        }
    }

    fn desktop_action(&mut self, ctx: &egui::Context, msg: &Value) -> Result<()> {
        let action = text(msg, "action")?;
        let id = msg["id"].as_str().unwrap_or_default();
        match action {
            "image" => self.request_image(msg, id),
            "ready" => {
                self.secret.clear();
                self.web.online = true;
                self.web.rows = true;
                self.web.history = true;
                self.web.force_config = true;
                self.web.login = macos::login_status();
                self.web.status.clear();
                self.web.navigate = Some(self.tab);
            }
            "fallback" => {
                assert!(!self.web.smoke, "WebKit startup failed");
                self.web.installed = false;
                self.secret.clear();
                self.draft = (*self.saved).clone();
                self.notice = "新版窗口加载失败，已切换到兼容界面".into();
            }
            "smoke" if self.web.smoke => {
                assert_eq!(msg["ok"], true, "UI test failed: {}", msg["detail"]);
                println!("WebKit navigation, forms and rendering passed");
                self.quit = true;
            }
            "nav" => {
                self.tab = msg["page"].as_u64().unwrap_or(0).min(5) as usize;
                if self.tab == 3 && self.valid && self.saved.provider == "imgbed" && !self.web.smoke
                {
                    self.service.send(Command::Discover(false));
                }
                if self.tab == 5 {
                    self.web.login = macos::login_status();
                    publish(json!({"login":self.web.login}));
                }
            }
            "list" => {
                self.page = msg["page"].as_u64().unwrap_or(0).min(10000000) as usize;
                self.search = text(msg, "query")?.to_owned();
                self.refresh();
            }
            "upload" | "file" | "test" | "choose" => {
                ensure!(
                    self.valid && !self.stopped,
                    "请先保存有效的图床配置并启动服务"
                );
                match action {
                    "upload" => self.service.send(Command::Read(None)),
                    "file" => {
                        let path = text(msg, "path")?.into();
                        self.service.send(Command::Read(Some(path)));
                    }
                    "test" => self.service.send(Command::Test),
                    _ => unsafe { rcu_web_pick(false) },
                }
                if action != "choose" {
                    self.tab = 1;
                    self.web.navigate = Some(1);
                }
            }
            "watch" => {
                if msg["on"] != self.saved.auto_watch {
                    self.toggle();
                }
            }
            "pause" => {
                let duration = match msg["minutes"].as_i64() {
                    Some(n @ (5 | 15 | 60)) => Some(Duration::from_secs(n as u64 * 60)),
                    _ => None,
                };
                self.service.send(Command::Pause(duration));
            }
            "resume" => self.service.send(Command::Resume),
            "reparse" => self.service.send(Command::Reparse(id.into())),
            "retry" => self.service.send(Command::Retry(id.into())),
            "remove" => self.service.send(Command::Remove(id.into())),
            "clear" => self.service.send(Command::Clear),
            "delete" => self.service.send(Command::Delete(Some(id.parse()?))),
            "purge" => {
                self.page = 0;
                self.service.send(Command::Delete(None));
            }
            "open" => {
                let url = text(msg, "url")?;
                ensure!(upload::safe_link(url), "无法打开此链接");
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            "copy" => self.copy(text(msg, "url")?, text(msg, "format")?),
            "folder" => unsafe { rcu_web_pick(true) },
            "directory" => publish(json!({"directory":msg["path"]})),
            "key" => {
                self.web.token_target = text(msg, "address")?.trim().into();
                let target = &self.web.token_target;
                let url = reqwest::Url::parse(target).context("请先设置上传地址")?;
                let host = CString::new(url.host_str().context("请先设置上传地址")?)?;
                unsafe { rcu_web_token(host.as_ptr()) };
            }
            "importKey" => {
                let address = text(msg, "address")?.trim();
                ensure!(
                    upload::safe_link(address) && address.starts_with("https://"),
                    "导入凭证需要 HTTPS"
                );
                self.web.token_target = address.to_owned();
                self.secret = text(msg, "value")?.into();
                publish(json!({"credential":true}));
            }
            "credential" => {
                self.secret = text(msg, "value")?.into();
                publish(json!({"credential":true}));
            }
            "unlink" => self.secret.clear(),
            "parse" => {
                let config = decode(&msg["config"])?;
                let result = upload::parse(&config, text(msg, "sample")?);
                match result {
                    Ok(link) => publish(json!({"parsed":link.url})),
                    Err(e) => publish(json!({"parseError":e.to_string()})),
                }
            }
            "discover" if self.valid && self.saved.provider == "imgbed" && !self.web.smoke => {
                self.service.send(Command::Discover(true))
            }
            "inspect" => {
                let mut c = decode(&msg["config"])?;
                crate::imgbed::normalize(&mut c);
                ensure!(c.provider == "imgbed", "仅供 imgBed 使用");
                c.validate()?;
                let mut plan = crate::imgbed::Plan::default();
                if c.imgbed.policy.is_some() {
                    let empty = crate::imgbed::Catalog::default();
                    let catalog = if c.upload_url == self.saved.upload_url
                        && c.credential_ref == self.saved.credential_ref
                        && msg["replace"] != true
                    {
                        self.catalog.as_deref().unwrap_or(&empty)
                    } else {
                        &empty
                    };
                    plan.params = Some(crate::imgbed::resolve(&c, catalog, &plan.month, 0)?);
                }
                let mut url = upload::planned_endpoint(&c, &plan)?;
                let params: config::Pairs = url
                    .query_pairs()
                    .filter(|(k, _)| crate::imgbed::reserved(k) && k != "authCode")
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect();
                url.set_query(None);
                publish(
                    json!({"inspection":{"address":url.as_str(),"params":params,"format":c.image.format}}),
                );
            }
            "yaml" => {
                let config = decode(&msg["config"])?;
                ensure!(
                    config.headers.is_empty()
                        && config.request.fields.is_empty()
                        && !config.upload_url.contains('?')
                        && (config.provider == "imgbed" || config.request.query.is_empty()),
                    "地址或附加参数可能含凭证，请先移至钥匙串或移除后再打开 YAML"
                );
                publish(json!({"yaml":serde_yaml::to_string(&config)?}));
            }
            "import" => publish(json!({"draft":config::parse(text(msg, "yaml")?)?})),
            "save" => self.save_desktop(msg)?,
            "login" => {
                let result = macos::set_login(msg["on"] == true);
                self.web.login = macos::login_status();
                publish(json!({"login":self.web.login}));
                result?;
            }
            "system" => macos::open_login_settings(),
            "restart" if self.stopped => {
                self.service.shutdown();
                self.ready = false;
                self.stopped = false;
                self.rows.clear();
                self.web.rows = true;
                self.service = Service::start(self.saved.clone(), ctx.clone());
                self.refresh();
            }
            "quit" => self.quit = true,
            _ => bail!("操作不可用"),
        }
        Ok(())
    }

    fn save_desktop(&mut self, msg: &Value) -> Result<()> {
        let mut c = decode(&msg["config"])?;
        c.upload_url = c.upload_url.trim().into();
        crate::imgbed::normalize(&mut c);
        ensure!(
            c.credential_ref.is_none() || c.credential_ref == self.saved.credential_ref,
            "请通过钥匙串重新关联凭证"
        );
        if msg["replace"] != true {
            self.secret.clear();
        } else {
            ensure!(
                !self.secret.is_empty() && self.web.token_target == c.upload_url,
                "请为当前地址重新输入凭证"
            );
        }
        self.reviewed = None;
        if msg["confirmed"] == true {
            self.reviewed = c.review_key(&self.saved);
        }
        self.draft = c;
        self.save()?;
        if self.saved.provider == "imgbed" && !self.web.smoke {
            self.service.send(Command::Discover(false));
        }
        self.web.force_config = true;
        publish(json!({"saved":true}));
        Ok(())
    }
}

fn decode(value: &Value) -> Result<Config> {
    serde_json::from_value(value.clone()).context("配置字段或类型不正确，请检查数字和必填项")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_wire_round_trip() {
        let c = Config::default();
        let mut data = json!(c);
        assert!(decode(&data).unwrap() == c);
        data["upload"]["concurrency"] = json!(-1);
        assert!(decode(&data).is_err());
    }
}
