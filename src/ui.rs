#[cfg(target_os = "macos")]
mod desktop;
use crate::{
    capture,
    config::{self, Config},
    service::{Command, Event, Row, Service, Status},
    storage::Record,
    upload, Tray,
};
use anyhow::{ensure, Result};
use crossbeam_channel::Receiver;
use egui::{self, Color32, RichText, Ui};
use std::{
    collections::{hash_map::Entry, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

pub struct App {
    #[cfg(target_os = "macos")]
    web: desktop::Desktop,
    catalog: Option<Arc<crate::imgbed::Catalog>>,
    saved: Arc<Config>,
    draft: Config,
    valid: bool,
    paused: bool,
    service: Service,
    events: Receiver<String>,
    tray: Option<Tray>,
    first: bool,
    quit: bool,
    tab: usize,
    rows: Vec<Row>,
    history_seq: u64,
    stopped: bool,
    reviewed: Option<String>,
    ready: bool,
    history: Vec<Record>,
    latest: Vec<String>,
    page: usize,
    search: String,
    notice: String,
    secret: String,
    advanced: Option<String>,
    example: String,
    preview: String,
    textures: HashMap<i64, egui::TextureHandle>,
    confirm_clear: bool,
}
fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::Frame::group(ui.style())
        .rounding(12.)
        .inner_margin(18.)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 9.;
            body(ui);
        });
}
fn pick(ui: &mut Ui, key: &str, val: &mut String, choices: &[(&str, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(key);
        for &(value, label) in choices {
            ui.selectable_value(val, value.to_owned(), label);
        }
    });
}
fn field(ui: &mut Ui, name: &str, text: &mut String, hint: &str) {
    ui.label(name);
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
}
#[cfg(target_os = "macos")]
fn pairs(ui: &mut Ui, label: &str, entries: &mut config::Pairs, mask: bool) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            ui.strong(label);
            if ui.small_button("添加").clicked() {
                entries.entry(String::new()).or_default();
            }
        });
        let mut rename = None;
        let mut remove = None;
        for (k, v) in entries.iter_mut() {
            ui.horizontal(|ui| {
                let mut key = k.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut key)
                            .desired_width(160.)
                            .hint_text("字段名"),
                    )
                    .changed()
                {
                    rename = Some((k.clone(), key));
                }
                ui.add(
                    egui::TextEdit::singleline(v)
                        .desired_width(220.)
                        .hint_text("值")
                        .password(mask),
                );
                if ui.small_button("删除").clicked() {
                    remove = Some(k.clone());
                }
            });
        }
        if let Some(k) = remove {
            entries.remove(&k);
        }
        if let Some((old, new)) = rename {
            if !entries.contains_key(&new) {
                if let Some(v) = entries.remove(&old) {
                    entries.insert(new, v);
                }
            }
        }
    });
}
fn accent(name: &str) -> Color32 {
    match name {
        "green" => Color32::from_rgb(19, 145, 98),
        "orange" => Color32::from_rgb(199, 97, 15),
        "pink" => Color32::from_rgb(200, 58, 118),
        "purple" => Color32::from_rgb(129, 80, 202),
        _ => Color32::from_rgb(27, 106, 210),
    }
}
fn button(label: &str, color: Color32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.to_owned())
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(color)
    .rounding(8.)
    .min_size(egui::vec2(118., 34.))
}
impl App {
    pub fn new(
        ctx: &egui::Context,
        saved: Arc<Config>,
        tray: Option<Tray>,
        mut notice: String,
    ) -> Self {
        let valid = saved.validate().is_ok();
        if !valid && notice.is_empty() {
            notice = if saved.upload_url.is_empty() {
                "请先填写图床地址并保存，配置前不会上传".into()
            } else {
                saved.validate().unwrap_err().to_string()
            }
        }

        let mut app = Self {
            #[cfg(target_os = "macos")]
            web: desktop::Desktop::default(),
            catalog: None,
            service: Service::start(saved.clone(), ctx.clone()),
            events: crate::events(ctx),
            tray,
            first: true,
            quit: false,
            draft: (*saved).clone(),
            saved,
            valid,
            paused: false,
            tab: if valid { 0 } else { 3 },
            rows: vec![],
            history_seq: 0,
            stopped: false,
            reviewed: None,
            ready: false,
            history: vec![],
            page: 0,
            search: String::new(),
            latest: vec![],
            notice,
            secret: String::new(),
            advanced: None,
            example: String::new(),
            preview: String::new(),
            textures: HashMap::new(),
            confirm_clear: false,
        };
        app.refresh();
        app
    }
    fn refresh(&mut self) {
        let size = self.saved.history.page_size.clamp(1, 200);
        self.history_seq += 1;
        self.service.send(Command::List(
            self.history_seq,
            self.page * size,
            size,
            self.search.clone(),
        ));
    }
    fn draft_value(&self) -> Result<Config> {
        if let Some(yaml) = &self.advanced {
            config::parse(yaml)
        } else {
            Ok(self.draft.clone())
        }
    }
    fn save(&mut self) -> Result<()> {
        let mut c = self.draft_value()?;
        c.upload_url = c.upload_url.trim().to_string();
        crate::imgbed::normalize(&mut c);
        c.check_change(
            &self.saved,
            self.reviewed.as_deref(),
            !self.secret.is_empty(),
        )?;
        if !self.secret.is_empty() {
            c.headers
                .retain(|k, _| !k.eq_ignore_ascii_case(&c.auth.header));
            c.credential_ref = Some(uuid::Uuid::new_v4().to_string());
        }
        let ready = !c.upload_url.is_empty();
        if ready {
            c.validate()?;
        } else {
            c.auto_watch = false;
            c.headers.clear();
            c.request = Default::default();
            c.confirm_http = false;
            c.confirmed_legacy_host = false;
            c.credential_ref = None;
            ensure!(self.secret.is_empty(), "请先配置地址");
        }
        #[cfg(target_os = "macos")]
        if !self.secret.is_empty() {
            let id = c.credential_ref.as_deref().unwrap();
            if let Err(e) = config::set_secret(id, &self.secret) {
                config::remove_new_secret(id);
                return Err(e);
            }
        }
        let hot = c.hotkey != self.saved.hotkey;
        if let Err(e) = c.save() {
            #[cfg(target_os = "macos")]
            if !self.secret.is_empty() {
                config::remove_new_secret(c.credential_ref.as_deref().unwrap());
            }
            return Err(e);
        }
        if c.target() != self.saved.target() {
            self.catalog = None;
        }
        self.secret.clear();
        self.valid = ready;
        self.reviewed = None;
        self.draft = c.clone();
        self.advanced = None;
        self.saved = Arc::new(c);
        self.service.send(Command::Apply(self.saved.clone()));
        self.notice = if hot {
            "已保存 · 快捷键重启生效"
        } else {
            "设置已保存"
        }
        .into();
        self.page = 0;
        self.refresh();
        Ok(())
    }
    fn toggle(&mut self) {
        if !self.valid {
            self.tab = 3;
            self.notice = "请先保存图床配置".into();
            return;
        }
        let mut c = (*self.saved).clone();
        c.auto_watch = !c.auto_watch;
        if c.save().is_err() {
            self.notice = "修改监听状态失败".into();
            return;
        }
        self.draft.auto_watch = c.auto_watch;
        self.saved = Arc::new(c);
        self.service.send(Command::Apply(self.saved.clone()));
    }
    fn copy(&mut self, url: &str, fmt: &str) {
        self.notice = if capture::copy(&capture::formatted(fmt, url)) {
            "已复制"
        } else {
            "无法写入剪贴板"
        }
        .into();
    }
    fn run_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.service.rx.try_recv() {
            match event {
                Event::Rows(rows, p) => {
                    self.ready = true;
                    self.rows = rows;
                    #[cfg(target_os = "macos")]
                    {
                        self.web.rows = true;
                    }
                    self.paused = p
                }
                Event::Catalog(key, info) => {
                    if key == self.saved.target() {
                        self.catalog = Some(info);
                        #[cfg(target_os = "macos")]
                        {
                            self.web.catalog_dirty = true;
                        }
                    }
                }
                Event::Notice(msg) => self.notice = msg,
                Event::Refresh => self.refresh(),
                Event::History(seq, rows, links) => {
                    if seq == self.history_seq {
                        self.textures.clear();
                        self.history = rows;
                        self.latest = links.iter().map(|r| r.url.clone()).collect();
                        #[cfg(target_os = "macos")]
                        {
                            self.web.recent = links;
                            self.web.history = true;
                        }
                    }
                }
                Event::Stopped(e) => {
                    self.stopped = true;
                    self.notice = e;
                }
            }
        }
        while let Ok(id) = self.events.try_recv() {
            match id.as_str() {
                "quit" => self.quit = true,
                "watch" => self.toggle(),
                "upload" => self.service.send(Command::Read(None)),
                "5" | "15" | "60" => self.service.send(Command::Pause(Some(Duration::from_secs(
                    id.parse::<u64>().unwrap_or(5) * 60,
                )))),
                "pause" => self.service.send(Command::Pause(None)),
                "resume" => self.service.send(Command::Resume),
                "history" | "settings" | "show" => {
                    if id == "history" {
                        self.tab = 2;
                        self.refresh()
                    } else if id == "settings" {
                        self.tab = 3
                    }
                    #[cfg(target_os = "macos")]
                    {
                        self.web.navigate = Some(self.tab);
                    }
                    crate::show_main_window(ctx);
                }
                "md" | "url" => {
                    if let Some(url) = self.latest.first().cloned() {
                        self.copy(&url, if id == "md" { "markdown" } else { "url" })
                    }
                }
                _ => {
                    if let Some(url) = id
                        .strip_prefix("link")
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|i| self.latest.get(i))
                        .cloned()
                    {
                        self.copy(&url, "url")
                    }
                }
            }
        }
    }
    fn state(&self) -> &'static str {
        if self.stopped {
            "服务异常"
        } else if !self.ready {
            "正在启动"
        } else if !self.valid {
            "待配置"
        } else if !self.saved.auto_watch {
            "手动模式"
        } else if self.paused {
            "已暂停"
        } else {
            "监听中"
        }
    }
    fn overview(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(self.saved.host());
                ui.label(self.state());
            });
            ui.label("开启监听后，截图和普通复制的图片都会自动上传到此地址。");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.valid,
                        egui::Button::new(if self.saved.auto_watch {
                            "关闭自动监听"
                        } else {
                            "开启自动监听"
                        }),
                    )
                    .clicked()
                {
                    self.toggle();
                }
                if self.saved.auto_watch {
                    if self.paused {
                        if ui.button("立即恢复").clicked() {
                            self.service.send(Command::Resume);
                        }
                    } else {
                        for n in [5, 15, 60] {
                            if ui.button(format!("暂停 {n} 分钟")).clicked() {
                                self.service
                                    .send(Command::Pause(Some(Duration::from_secs(60 * n))));
                            }
                        }
                    }
                }
                if ui.button("图床设置").clicked() {
                    self.tab = 3;
                }
            });
        });
        card(ui, |ui| {
            ui.strong("本次运行");
            let active = self.rows.iter().filter(|r| r.status.active()).count();
            let ok = self
                .rows
                .iter()
                .filter(|r| r.status == Status::Success)
                .count();
            ui.label(format!(
                "处理或排队 {active}     已完成 {ok}     待处理 {}",
                self.rows.len() - active - ok
            ));
            if let Some(row) = self.rows.first() {
                ui.label(format!("{} · {}", row.status.label(), row.label));
                ui.label(&row.message);
            }
        });
        card(ui, |ui| {
            ui.heading("最近上传");
            if self.latest.is_empty() {
                ui.weak("上传后的链接将显示在这里。");
            }
            for url in self.latest.clone() {
                self.link(ui, &url);
            }
        });
    }
    fn link(&mut self, ui: &mut Ui, url: &str) {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("复制").clicked() {
                self.copy(url, "url");
            }
            if ui.small_button("Markdown").clicked() {
                self.copy(url, "markdown");
            }
            if upload::safe_link(url) {
                ui.hyperlink_to(crate::short(url), url).on_hover_text(url);
            } else {
                ui.label(crate::short(url));
            }
        });
    }
    fn tasks(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("上传队列");
            if ui.button("清除已完成和已过期").clicked() {
                self.service.send(Command::Clear);
            }
        });
        if self.rows.is_empty() {
            ui.label("暂无任务。可上传剪贴板或拖入本地图片。");
        }
        for row in self.rows.clone() {
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if row.status.running() {
                        ui.spinner();
                    }
                    ui.strong(row.status.label());
                    ui.label(&row.label);
                    if let Status::Waiting(t) = row.status {
                        ui.label(format!(
                            "{} 秒后重试",
                            t.saturating_duration_since(Instant::now()).as_secs() + 1
                        ));
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                    if row.status == Status::Unparsed && ui.button("重新解析").clicked() {
                        self.service.send(Command::Reparse(row.id.clone()));
                    }
                    if row.status.retry()
                        && ui
                            .button(if row.status == Status::Unknown {
                                "确认重新发送"
                            } else {
                                "继续上传"
                            })
                            .clicked()
                    {
                        self.service.send(Command::Retry(row.id.clone()));
                    }
                    if !row.status.running() && ui.small_button("移除").clicked() {
                        self.service.send(Command::Remove(row.id.clone()));
                    }
                });
                if !row.message.is_empty() {
                    ui.label(row.message);
                }
                if !row.url.is_empty() {
                    self.link(ui, &row.url);
                }
            });
        }
    }
    fn history(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(egui::TextEdit::singleline(&mut self.search).hint_text("按日期或链接检索"))
                .changed()
            {
                self.page = 0;
                self.refresh();
            }
            if ui
                .add_enabled(self.page > 0, egui::Button::new("上一页"))
                .clicked()
            {
                self.page -= 1;
                self.refresh();
            }
            ui.label(format!("第 {} 页", self.page + 1));
            if ui
                .add_enabled(
                    self.history.len() == self.saved.history.page_size,
                    egui::Button::new("下一页"),
                )
                .clicked()
            {
                self.page += 1;
                self.refresh();
            }
            if ui.button("清空本地历史").clicked() {
                self.confirm_clear = true;
            }
        });
        if self.confirm_clear {
            ui.horizontal(|ui| {
                if ui.button("确认清空所有页").clicked() {
                    self.page = 0;
                    self.service.send(Command::Delete(None));
                    self.confirm_clear = false;
                }
                if ui.button("取消").clicked() {
                    self.confirm_clear = false;
                }
            });
        }
        let mut remove = None;
        if self.history.is_empty() {
            ui.weak("本页暂无记录");
        }
        for i in 0..self.history.len() {
            let row = &self.history[i];
            let url = row.url.clone();
            let id = row.id;
            let detail = format!("{}  {}  {}", row.date, row.source, crate::short(&row.src));
            if let Some(bytes) = &row.thumb {
                if let Entry::Vacant(entry) = self.textures.entry(id) {
                    if let Ok(img) = capture::decode(bytes) {
                        let rgba = img.to_rgba8();
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width() as usize, img.height() as usize],
                            &rgba,
                        );
                        entry.insert(ui.ctx().load_texture(
                            id.to_string(),
                            color,
                            Default::default(),
                        ));
                    }
                }
            }
            card(ui, |ui| {
                if let Some(tex) = self.textures.get(&id) {
                    ui.image(tex);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(detail);
                    if ui.small_button("删除").clicked() {
                        remove = Some(id);
                    }
                });
                self.link(ui, &url);
            });
        }
        if let Some(id) = remove {
            self.service.send(Command::Delete(Some(id)));
        }
    }
    fn settings(&mut self, ui: &mut Ui) {
        let change = self
            .draft_value()
            .ok()
            .and_then(|c| c.review_key(&self.saved).map(|key| (key, c.host())));
        if let Some((key, host)) = change {
            let mut checked = self.reviewed.as_ref() == Some(&key);
            ui.checkbox(&mut checked,format!("已核对协议和旧凭证，确认向 {host} 发送图片和所有附加参数（含 URL、表单与 JSON）"));
            self.reviewed = checked.then_some(key);
        } else {
            self.reviewed = None;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(button("保存设置", accent(&self.draft.accent_color)))
                .clicked()
            {
                if let Err(e) = self.save() {
                    self.notice = format!("未保存 · {e}");
                }
            }
            if ui.button("撤销修改").clicked() {
                self.draft = (*self.saved).clone();
                self.secret.clear();
                self.advanced = None;
            }
            if ui.button("恢复默认草稿").clicked() {
                self.draft = Config::default();
                self.secret.clear();
                self.advanced = None;
            }
            if self.draft != *self.saved || self.advanced.is_some() || !self.secret.is_empty() {
                ui.strong("未保存");
            }
        });
        if let Some(yaml) = &mut self.advanced {
            ui.label("高级 YAML · 包括请求头、查询参数、附加表单、JSON 模板、响应映射和资源限制。旧配置可能含明文凭证，请勿分享。");
            ui.add(
                egui::TextEdit::multiline(yaml)
                    .code_editor()
                    .desired_rows(22)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("应用到草稿并返回").clicked() {
                match config::parse(yaml) {
                    Ok(c) => {
                        self.draft = c;
                        self.advanced = None
                    }
                    Err(e) => self.notice = e.to_string(),
                }
            }
        } else {
            let c = &mut self.draft;
            card(ui, |ui| {
                ui.heading("上传接口");
                let before = c.provider.clone();
                pick(
                    ui,
                    "类型",
                    &mut c.provider,
                    &[("custom_http", "通用 HTTP"), ("imgbed", "imgBed")],
                );
                if before != c.provider {
                    c.headers.clear();
                    c.auth = Default::default();
                    c.credential_ref = None;
                    c.imgbed = Default::default();
                    if c.provider == "imgbed" {
                        c.imgbed.upload_channel = "telegram".into();
                        c.imgbed.policy = Some(crate::imgbed::Policy {
                            naming: "server".into(),
                            preserve_name: true,
                            ..Default::default()
                        });
                    }
                    c.upload_url.clear();
                    self.secret.clear();
                    c.method = "POST".into();
                    c.request = Default::default();
                    c.file_field = "file".into();
                    c.response = None;
                    c.response_map = None;
                }
                ui.label("上传地址");
                let mask = c.upload_url.contains('?');
                ui.add(
                    egui::TextEdit::singleline(&mut c.upload_url)
                        .password(mask)
                        .hint_text("https://img.example.com/upload")
                        .desired_width(f32::INFINITY),
                );
                if c.legacy() {
                    ui.checkbox(
                        &mut c.confirmed_legacy_host,
                        "确认继续使用旧版第三方站点 0x0.st",
                    );
                }
                if c.upload_url.starts_with("http://") {
                    ui.checkbox(
                        &mut c.confirm_http,
                        "确认使用未加密的 HTTP，图片和凭证将明文传输",
                    );
                }
                if c.provider == "imgbed" {
                    field(ui, "上传目录", &mut c.imgbed.upload_folder, "screenshots");
                    let previous = c.imgbed.upload_channel.clone();
                    field(
                        ui,
                        "存储渠道",
                        &mut c.imgbed.upload_channel,
                        "telegram / cfr2 / s3 / discord / huggingface / webdav",
                    );
                    if self.saved.provider == "imgbed"
                        && self.valid
                        && ui.button("刷新已保存站点的图床配置").clicked()
                    {
                        self.service.send(Command::Discover(true));
                    }
                    if let Some(info) = &self.catalog {
                        ui.label(format!(
                            "已读取 {} {}",
                            info.checked,
                            info.errors.join(" · ")
                        ));
                    }
                    if let Some(policy) = &mut c.imgbed.policy {
                        if previous != c.imgbed.upload_channel {
                            policy.instance.clear();
                            policy.follow_instance = c.imgbed.upload_channel == "web";
                            policy.compress = false;
                        }
                        ui.checkbox(&mut policy.follow_folder, "跟随网页目录");
                        if policy.follow_folder {
                            c.imgbed.upload_folder.clear();
                        }
                        if c.imgbed.upload_channel == "telegram" {
                            ui.checkbox(&mut policy.compress, "Telegram 图片压缩");
                        }
                        ui.checkbox(&mut policy.failover, "允许失败后切换存储渠道");
                        ui.label("命名和有效期可在高级配置中修改");
                    }
                    ui.checkbox(&mut c.imgbed.auto_date_folder, "按年和月份分目录");
                    ui.checkbox(&mut c.imgbed.prefer_public_url, "优先使用 publicUrl");
                } else {
                    pick(
                        ui,
                        "方法",
                        &mut c.method,
                        &[("POST", "POST"), ("PUT", "PUT")],
                    );
                    pick(
                        ui,
                        "请求体",
                        &mut c.request.body,
                        &[
                            ("multipart", "表单"),
                            ("binary", "原始图片"),
                            ("json_base64", "JSON Base64"),
                        ],
                    );
                    if c.request.body == "multipart" {
                        field(ui, "文件字段", &mut c.file_field, "file");
                    }
                    if c.request.body == "json_base64" {
                        field(ui, "图片写入路径", &mut c.request.image_pointer, "/image");
                    }
                    if c.response_map.is_none() {
                        let mut rule = c.response.clone().unwrap_or_else(|| "text".into());
                        let prev = rule.clone();
                        field(ui, "响应解析", &mut rule, "text、json.data[0].url、[0].url");
                        if rule != prev {
                            c.response = Some(rule);
                        }
                        if ui.button("使用高级响应映射").clicked() {
                            c.response = None;
                            c.response_map = Some(config::Mapping {
                                url_paths: vec!["/data/url".into()],
                                ..Default::default()
                            });
                        }
                    } else if let Some(m) = &mut c.response_map {
                        ui.label("按顺序取第一个可用链接，更多规则可在高级 YAML 编辑。");
                        let mut paths = m.url_paths.join(",");
                        if ui.text_edit_singleline(&mut paths).changed() {
                            m.url_paths = paths.split(',').map(|x| x.trim().into()).collect();
                        }
                        let mut check = m.success.is_some();
                        if ui
                            .checkbox(&mut check, "校验业务状态（按 JSON 类型精确比较）")
                            .changed()
                        {
                            m.success = check.then(|| config::Condition {
                                path: "/code".into(),
                                equals: serde_json::json!(0),
                            });
                        }
                        if let Some(cond) = &mut m.success {
                            field(ui, "状态字段", &mut cond.path, "/code");
                            ui.horizontal(|ui| {
                                ui.label("期望值");
                                let mut v = cond
                                    .equals
                                    .as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| cond.equals.to_string());
                                if ui.text_edit_singleline(&mut v).changed() {
                                    cond.equals = serde_json::from_str(&v)
                                        .unwrap_or(serde_json::Value::String(v));
                                }
                            });
                        }
                        if ui.button("切回简单路径").clicked() {
                            c.response_map = None;
                            c.response = Some("json.url".into());
                        }
                    }
                }
                #[cfg(target_os = "macos")]
                {
                    ui.separator();
                    ui.collapsing("鉴权与自定义请求头", |ui| {
                        field(ui, "凭证 Header", &mut c.auth.header, "Authorization");
                        field(
                            ui,
                            "前缀（Bearer 后保留一个空格）",
                            &mut c.auth.prefix,
                            "可留空",
                        );
                        pairs(ui, "静态请求头", &mut c.headers, true);
                        if c.provider == "custom_http" {
                            pairs(ui, "Query 参数", &mut c.request.query, false);
                            if c.request.body == "multipart" {
                                pairs(ui, "附加表单", &mut c.request.fields, false);
                            }
                        }
                    });
                    ui.label(if c.credential_ref.is_some() {
                        "钥匙串凭证已关联 · 留空保留"
                    } else {
                        "钥匙串凭证 · 非必填"
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.secret)
                            .password(true)
                            .hint_text("只填写 Token，默认自动添加 Bearer 前缀")
                            .desired_width(f32::INFINITY),
                    );
                    if c.credential_ref.is_some() && ui.button("移除凭证关联").clicked() {
                        c.credential_ref = None;
                    }
                    if c.headers
                        .keys()
                        .any(|k| k.eq_ignore_ascii_case("authorization"))
                    {
                        ui.label("当前使用原配置中的 Authorization。填写新 Token 保存后会移除同名明文请求头。");
                    }
                }
                if ui.button("编辑完整 YAML 草稿").clicked() {
                    match c.editable_yaml() {
                        Ok(yaml) => self.advanced = Some(yaml),
                        Err(e) => self.notice = e.to_string(),
                    }
                }
            });
            card(ui, |ui| {
                ui.heading("图片与自动化");
                ui.checkbox(
                    &mut c.auto_watch,
                    "自动上传剪贴板中的所有图片，包括普通复制的图片",
                );
                ui.checkbox(&mut c.copy_to_clipboard, "上传后复制链接");
                if c.copy_to_clipboard {
                    pick(
                        ui,
                        "写回",
                        &mut c.clipboard.copy_policy,
                        &[("smart", "保留新内容"), ("force", "强制覆盖")],
                    );
                    pick(
                        ui,
                        "格式",
                        &mut c.clipboard.output_format,
                        &[
                            ("url", "URL"),
                            ("markdown", "Markdown"),
                            ("html", "HTML"),
                            ("bbcode", "BBCode"),
                        ],
                    );
                }
                ui.checkbox(&mut c.auto_retry, "连接失败或限流后自动重试");
                ui.checkbox(&mut c.notify_on_success, "上传成功发送系统通知");
                pick(
                    ui,
                    "编码",
                    &mut c.image.format,
                    &[("png", "PNG"), ("webp", "WebP 无损")],
                );
                ui.add(egui::Slider::new(&mut c.upload.concurrency, 1..=4).text("上传并发"));
                ui.checkbox(&mut c.history.enabled, "保存本地历史");
                ui.label("预览不写入本地历史库");
                pick(
                    ui,
                    "缓存",
                    &mut c.cache.mode,
                    &[("memory", "仅内存"), ("disk", "磁盘恢复")],
                );
                if c.cache.mode == "disk" {
                    ui.label("未完成的图片保存在本地数据库，重启后在队列中手动恢复。");
                }
                let mut dir = c
                    .watch_directory
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                ui.label("可选截图目录 · 自动监听开启时上传该目录新增和修改的图片");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut dir)
                            .hint_text("留空关闭，例如 /Users/yourname/Screenshots")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    c.watch_directory = (!dir.is_empty()).then(|| dir.into());
                }
            });
            card(ui, |ui| {
                ui.heading("系统与外观");
                ui.checkbox(&mut c.close_to_tray, "关闭窗口后继续后台运行");
                field(ui, "上传快捷键 · 重启后生效", &mut c.hotkey, "cmd+shift+u");
                pick(
                    ui,
                    "主题",
                    &mut c.theme_mode,
                    &[("system", "系统"), ("light", "浅色"), ("dark", "深色")],
                );
                pick(
                    ui,
                    "强调色",
                    &mut c.accent_color,
                    &[
                        ("blue", "蓝"),
                        ("green", "绿"),
                        ("orange", "橙"),
                        ("pink", "粉"),
                        ("purple", "紫"),
                    ],
                );
                #[cfg(target_os = "macos")]
                {
                    let state = crate::macos::login_status();
                    let mut enabled = state == 1;
                    if ui
                        .add_enabled(
                            state >= 0,
                            egui::Checkbox::new(&mut enabled, "登录时自动启动 · 立即生效"),
                        )
                        .changed()
                    {
                        if let Err(e) = crate::macos::set_login(enabled) {
                            self.notice = e.to_string();
                        }
                    }
                    if state < 0 {
                        ui.label("请从“应用程序”目录启动后设置登录项。");
                    }
                    if state == 2 && ui.button("前往系统设置批准登录项").clicked() {
                        crate::macos::open_login_settings();
                    }
                }
                ui.hyperlink_to("配套图床 · imgBed", "https://github.com/doulongfei/imgBed");
                ui.hyperlink_to("配置说明","https://github.com/doulongfei/rust-clipboard-uploader/blob/master/docs/architecture.md");
            });
        }
        card(ui, |ui| {
            ui.heading("响应测试");
            ui.add(
                egui::TextEdit::multiline(&mut self.example)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text("粘贴 JSON 或文本，按草稿离线解析"),
            );
            if ui.button("离线解析").clicked() {
                self.preview = match self
                    .draft_value()
                    .and_then(|c| upload::parse(&c, &self.example))
                {
                    Ok(l) => l.url,
                    Err(e) => e.to_string(),
                };
            }
            ui.label(&self.preview);
            if ui
                .add_enabled(
                    self.valid && !self.stopped,
                    egui::Button::new(format!(
                        "向已保存的 {} 上传 16×16 测试图",
                        self.saved.host()
                    )),
                )
                .clicked()
            {
                self.service.send(Command::Test);
                self.tab = 1;
            }
        });
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        {
            if crate::macos::take_show_request() {
                crate::show_main_window(ctx);
            }
            if self.first && self.tray.is_some() && crate::macos::is_bundle() {
                crate::macos::finish_first_frame();
            }
        }
        #[cfg(target_os = "macos")]
        if self.first {
            self.web.install();
        }
        self.first = false;
        self.run_events(ctx);
        #[cfg(target_os = "macos")]
        if self.web.installed {
            self.dispatch_desktop(ctx);
        }
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.tray.is_some()
            && self.saved.close_to_tray
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::hide_main_window_to_background(ctx);
            return;
        }
        let label = format!("{} · {}", self.state(), self.saved.host());
        if let Some(t) = &mut self.tray {
            t.sync(
                &label,
                self.saved.auto_watch,
                self.valid && !self.stopped,
                self.latest.clone(),
            );
        }
        #[cfg(target_os = "macos")]
        if self.web.installed {
            self.publish_desktop();
            return;
        }
        if self.valid {
            for f in ctx.input(|i| i.raw.dropped_files.clone()) {
                if let Some(p) = f.path {
                    self.service.send(Command::Read(Some(p)));
                    self.tab = 1;
                }
            }
        }
        ctx.set_theme(match self.saved.theme_mode.as_str() {
            "dark" => egui::ThemePreference::Dark,
            "light" => egui::ThemePreference::Light,
            _ => egui::ThemePreference::System,
        });
        let color = accent(&self.saved.accent_color);
        egui::TopBottomPanel::top("nav").show(ctx, |ui| {
            ui.add_space(12.);
            ui.horizontal(|ui| {
                ui.add_space(10.);
                ui.strong(RichText::new("Clipboard").size(20.));
                ui.weak(env!("CARGO_PKG_VERSION"));
                ui.add_space(16.);
                for (i, name) in ["概览", "上传队列", "历史", "设置"].iter().enumerate() {
                    if ui.selectable_label(self.tab == i, *name).clicked() {
                        self.tab = i;
                        if i == 2 {
                            self.refresh()
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.);
                    if ui
                        .add_enabled(self.valid && !self.stopped, button("上传剪贴板", color))
                        .clicked()
                    {
                        self.service.send(Command::Read(None));
                        self.tab = 1;
                    }
                });
            });
            ui.add_space(12.);
        });
        egui::TopBottomPanel::bottom("feedback").show(ctx, |ui| {
            ui.add_space(5.);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(color, &label);
                ui.separator();
                ui.label(&self.notice);
                if self.stopped && ui.button("重启后台服务").clicked() {
                    self.service.shutdown();
                    self.ready = false;
                    self.stopped = false;
                    self.service = Service::start(self.saved.clone(), ctx.clone());
                    self.notice = "正在重启，内存任务不会恢复".into();
                    self.refresh();
                }
            });
            ui.add_space(5.);
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10., 14.);
            egui::ScrollArea::vertical()
                .id_salt(self.tab)
                .show(ui, |ui| {
                    egui::Frame::none().inner_margin(16.).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match self.tab {
                            0 => self.overview(ui),
                            1 => self.tasks(ui),
                            2 => self.history(ui),
                            _ => self.settings(ui),
                        }
                    });
                });
        });
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.service.shutdown();
    }
}
