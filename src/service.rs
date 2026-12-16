use crate::{
    capture::{self, Input, Output, Snapshot},
    config::Config,
    imgbed::{self, Catalog, Discovery, Plan},
    pause::Pause,
    storage::{now, Record, Store},
    upload::{self, Failure, Link},
};
use anyhow::{ensure, Context, Result};
use crossbeam_channel::{bounded, select_biased, unbounded, Receiver, RecvError, Sender};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub enum Command {
    Apply(Arc<Config>),
    Discover(bool),
    Pause(Option<Duration>),
    Resume,
    Read(Option<PathBuf>),
    Test,
    Retry(String),
    Reparse(String),
    Remove(String),
    Clear,
    List(u64, usize, usize, String),
    Delete(Option<i64>),
    Stop,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Queued,
    Uploading,
    Processing,
    Waiting(Instant),
    Failed,
    Unknown,
    Unparsed,
    Frozen,
    Success,
    Expired,
}
impl Status {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Queued => "等待上传",
            Self::Uploading => "上传中",
            Self::Processing => "解析响应",
            Self::Waiting(_) => "等待重试",
            Self::Failed => "失败",
            Self::Unparsed => "解析失败",
            Self::Unknown => "结果未知",
            Self::Frozen => "已暂停",
            Self::Success => "已完成",
            Self::Expired => "已过期",
        }
    }
    pub fn active(&self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Uploading | Self::Processing | Self::Waiting(_)
        )
    }
    pub fn running(&self) -> bool {
        matches!(self, Self::Uploading | Self::Processing)
    }
    pub fn retry(&self) -> bool {
        matches!(self, Self::Failed | Self::Unknown | Self::Frozen)
    }
}
#[derive(Clone)]
pub struct Row {
    #[cfg(target_os = "macos")]
    pub original: std::sync::Weak<Snapshot>,
    pub id: String,
    pub status: Status,
    pub label: String,
    pub message: String,
    pub url: String,
    pub link: Link,
}
pub enum Event {
    Rows(Vec<Row>, bool),
    Notice(String),
    Catalog(String, Arc<Catalog>),
    Refresh,
    History(u64, Vec<Record>, Vec<Record>),
    Stopped(String),
}
struct Job {
    row: Row,
    plan: Plan,
    shot: Option<Arc<Snapshot>>,
    target: String,
    endpoint: blake3::Hash,
    sample: Option<String>,
    auto: bool,
    disk: bool,
    attempt: usize,
    expiry: Option<Instant>,
    started: Instant,
    epoch: u64,
}
impl Job {
    fn new(id: String, s: Snapshot, c: &Config, epoch: u64) -> Self {
        let s = Arc::new(s);
        let label = format!(
            "{}   {}  ·  {} × {}  ·  {} KB",
            chrono::Local::now().format("%T"),
            s.source,
            s.width,
            s.height,
            s.data.len().div_ceil(1024)
        );
        Self {
            plan: s.plan.clone(),
            row: Row {
                #[cfg(target_os = "macos")]
                original: Arc::downgrade(&s),
                id,
                status: Status::Queued,
                label,
                message: String::new(),
                url: String::new(),
                link: Default::default(),
            },
            target: c.target(),
            endpoint: blake3::hash(c.upload_url.as_bytes()),
            sample: None,
            auto: s.automatic(),
            disk: c.cache.mode == "disk",
            shot: Some(s),
            attempt: 0,
            expiry: None,
            started: Instant::now(),
            epoch,
        }
    }
}
struct Work {
    plan: Plan,
    epoch: u64,
    id: String,
    cfg: Arc<Config>,
    client: reqwest::blocking::Client,
    bytes: Arc<[u8]>,
}
enum Done {
    Processing(String),
    Result(String, std::result::Result<Link, Failure>),
}
pub struct Service {
    tx: Sender<Command>,
    pub rx: Receiver<Event>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Service {
    pub fn start(c: Arc<Config>, ctx: egui::Context) -> Self {
        let (tx, cmd) = unbounded();
        let (events, rx) = unbounded();
        let thread = thread::spawn(move || {
            let tell = move |e: Event| {
                let _ = events.send(e);
                ctx.request_repaint();
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let pause_path = crate::config::path()?.with_file_name("watch.pause");
                run(c, cmd, &tell, Store::open(), &pause_path)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tell(Event::Stopped(format!("后台服务已停止 · {e}"))),
                Err(_) => tell(Event::Stopped("后台服务异常退出，请重启服务".into())),
            }
        });
        Self {
            tx,
            rx,
            thread: Some(thread),
        }
    }
    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
    pub fn shutdown(&mut self) {
        self.send(Command::Stop);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}
fn workers(epoch: Arc<AtomicU64>) -> (Sender<Work>, Receiver<Done>) {
    let (work, rx) = bounded::<Work>(4);
    let (tx, done) = unbounded();
    for _ in 0..4 {
        let rx = rx.clone();
        let tx = tx.clone();
        let generation = epoch.clone();
        thread::spawn(move || {
            while let Ok(job) = rx.recv() {
                let id = job.id;
                let result = if generation.load(Ordering::Acquire) != job.epoch {
                    Err(Failure::Reject("配置或监听状态已变更，任务已停止".into()))
                } else {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        upload::send(&job.client, &job.cfg, &job.bytes, &job.plan, || {
                            let _ = tx.send(Done::Processing(id.clone()));
                        })
                    }))
                    .unwrap_or_else(|_| Err(Failure::Unknown("上传线程异常".into())))
                };
                let _ = tx.send(Done::Result(id, result));
            }
        });
    }
    (work, done)
}
fn retain_snapshot(j: &mut Job, c: &Config, db: Option<&Store>, state: &str) {
    let ttl = c.cache.failed_retention_minutes.clamp(1, 43200) * 60;
    j.expiry = Some(Instant::now() + Duration::from_secs(ttl));
    if let Some(d) = db {
        if j.disk && d.stage(&j.row.id, state, now() + ttl as i64).is_err() {
            j.row.message.push_str(" · 未能更新磁盘缓存");
        }
    }
}
fn expire(j: &mut Job, t: Instant, db: Option<&Store>) -> bool {
    if j.row.status.running() || j.expiry.is_none_or(|x| t < x) {
        return false;
    }
    j.shot = None;
    j.sample = None;
    j.expiry = None;
    j.row.status = Status::Expired;
    j.row.message = "原图已清理，无法重试".into();
    if let Some(d) = db {
        let _ = d.forget(&j.row.id);
    }
    true
}
fn freeze(j: &mut Job, c: &Config, db: Option<&Store>) {
    j.row.status = Status::Frozen;
    j.row.message = if j.target != c.target() {
        "上传配置已更改，请恢复原配置或移除任务"
    } else {
        "恢复后可手动继续"
    }
    .into();
    retain_snapshot(j, c, db, "frozen");
}
fn invalidate(jobs: &mut [Job], c: &Config, pause: bool, db: Option<&Store>) {
    let target = c.target();
    for j in jobs {
        if matches!(j.row.status, Status::Queued | Status::Waiting(_))
            && j.shot.is_some()
            && (j.target != target || (pause && j.auto))
        {
            freeze(j, c, db);
        }
    }
}
fn duplicate(old: &Snapshot, new: &Snapshot, elapsed: Duration, c: &Config) -> bool {
    if !c.deduplication.enabled || (!new.automatic() && c.deduplication.manual_bypass) {
        return false;
    }
    let same_event = old.revision.is_some() && old.revision == new.revision;
    let also_file = matches!(
        (old.source, new.source),
        ("目录", "自动") | ("自动", "目录")
    );
    (same_event || also_file)
        && old.hash == new.hash
        && elapsed <= Duration::from_secs(c.deduplication.window_seconds)
}
#[derive(Default)]
struct Recent(VecDeque<(Snapshot, Instant)>);
impl Recent {
    fn contains(&mut self, s: &Snapshot, c: &Config) -> bool {
        self.0.retain(|(_, at)| {
            at.elapsed() <= Duration::from_secs(c.deduplication.window_seconds.min(60))
        });
        for (old, t) in &mut self.0 {
            if duplicate(old, s, t.elapsed(), c) {
                // Pair a file-first notification with just one clipboard revision.
                if old.source == "目录" && s.source == "自动" {
                    old.revision = s.revision;
                    old.source = s.source;
                }
                return true;
            }
        }
        false
    }
    fn remember(&mut self, s: &Snapshot) {
        if self.0.len() >= 128 {
            self.0.pop_front();
        }
        self.0.push_back((
            Snapshot {
                plan: Default::default(),
                data: Arc::from([]),
                hash: s.hash.clone(),
                width: s.width,
                height: s.height,
                source: s.source,
                revision: s.revision,
            },
            Instant::now(),
        ));
    }
}
fn run(
    mut c: Arc<Config>,
    commands: Receiver<Command>,
    tell: &impl Fn(Event),
    db: Result<Store>,
    pause_path: &Path,
) -> Result<()> {
    if db.is_err() {
        tell(Event::Notice("历史数据库不可用，磁盘缓存将暂停".into()));
    }
    let mut db = db.ok();
    let epoch = Arc::new(AtomicU64::new(1));
    let (work, done) = workers(epoch.clone());
    let (input, actions) = unbounded();
    let (output, shots) = bounded(1);
    thread::spawn(move || capture::listen(actions, output));
    let mut generation = 1;
    let mut pause = Pause::load(pause_path, now()).unwrap_or_else(|_| {
        tell(Event::Notice("暂停记录异常，已暂停监听，请手动恢复".into()));
        Pause::Manual
    });
    let mut paused = pause != Pause::Off;
    let mut valid = c.validate().is_ok();
    let mut http = upload::client(&if valid {
        (*c).clone()
    } else {
        Config::default()
    })?;
    let mut discovery = Discovery::default();
    let (updates, metadata) = unbounded();
    let mut jobs: Vec<Job> = Vec::new();
    let mut recent = Recent::default();
    let mut latest = String::new();
    let mut stopping = None;
    let mut tick = Instant::now();
    if let Some(store) = &db {
        if valid {
            match store.restore(&c) {
                Ok(saved) => {
                    for row in saved {
                        let mut j = Job::new(row.id, row.shot, &c, generation);
                        j.auto = row.automatic;
                        j.row.status = if row.state == "sending" {
                            Status::Unknown
                        } else {
                            Status::Frozen
                        };
                        j.row.message = if j.row.status == Status::Unknown {
                            "退出前已开始发送，请核对远端再重试"
                        } else {
                            "离线缓存已恢复，点击继续上传"
                        }
                        .into();
                        j.expiry = Some(
                            Instant::now()
                                + Duration::from_secs(
                                    row.expires.saturating_sub(now()).clamp(0, 2592000) as u64,
                                ),
                        );
                        jobs.push(j);
                    }
                }
                Err(e) => tell(Event::Notice(format!("缓存恢复失败 · {e}"))),
            }
        }
    }
    let configure = |n, valid: bool, paused: bool, c: &Arc<Config>| {
        let _ = input.send(Input::Configure(
            n,
            valid.then(|| c.clone()),
            valid && !paused && c.auto_watch,
        ));
    };
    configure(generation, valid, paused, &c);
    let mut dirty = true;
    loop {
        let t = Instant::now();
        if matches!(pause,Pause::Until(end) if now()>=end) {
            pause = Pause::Off;
            let _ = pause.save(pause_path);
            paused = false;
            generation += 1;
            epoch.store(generation, Ordering::Release);
            configure(generation, valid, false, &c);
            dirty = true;
        }
        if t >= tick {
            tick = t + Duration::from_secs(60);
            if let Some(d) = &db {
                if valid && d.prune(&c).is_err() {
                    tell(Event::Notice("历史清理失败".into()));
                }
            }
        }
        let mut running = jobs.iter().filter(|j| j.row.status.running()).count();
        if stopping.is_some_and(|end| t >= end || running == 0) {
            break;
        }
        for j in &mut jobs {
            dirty |= expire(j, t, db.as_ref());
            if matches!(j.row.status,Status::Waiting(at) if t>=at) {
                j.row.status = Status::Queued;
                dirty = true;
            }
            if stopping.is_some()
                || !valid
                || !commands.is_empty()
                || running >= c.upload.concurrency
                || j.row.status != Status::Queued
            {
                continue;
            }
            if j.target != c.target() || (j.auto && (paused || !c.auto_watch)) {
                freeze(j, &c, db.as_ref());
                dirty = true;
                continue;
            }
            let Some(s) = &j.shot else { continue };
            if c.provider == "imgbed" && c.imgbed.policy.is_some() {
                discovery.refresh(&c, &http, &updates, false);
                let Some((_, catalog)) = &discovery.ready else {
                    if j.row.message.is_empty() {
                        j.row.message = "正在核对图床配置".into();
                        dirty = true;
                    }
                    continue;
                };
                let resolved = if let Some(params) = &j.plan.params {
                    imgbed::verify_pinned(params, catalog).map(|_| params.clone())
                } else {
                    imgbed::resolve(&c, catalog, &j.plan.month, s.data.len()).map(|mut params| {
                        if params.contains_key("serverCompress") && imgbed::animated_png(&s.data) {
                            params.insert("serverCompress".into(), "false".into());
                        }
                        params
                    })
                };
                match resolved {
                    Ok(params) => j.plan.params = Some(params),
                    Err(e) => {
                        j.row.status = Status::Frozen;
                        j.row.message = format!("{e} · 未发送");
                        retain_snapshot(j, &c, db.as_ref(), "frozen");
                        tell(Event::Notice(j.row.message.clone()));
                        dirty = true;
                        continue;
                    }
                }
            }
            if c.cache.mode == "disk"
                && db.as_ref().is_none_or(|d| {
                    d.save_plan(&j.row.id, &j.plan)
                        .and_then(|_| d.stage(&j.row.id, "sending", now() + 86400))
                        .is_err()
                })
            {
                j.row.status = Status::Failed;
                j.row.message = "无法提交持久化状态".into();
                retain_snapshot(j, &c, db.as_ref(), "failed");
                dirty = true;
                continue;
            }
            j.started = t;
            j.epoch = generation;
            j.expiry = None;
            j.row.status = Status::Uploading;
            j.row.message.clear();
            work.send(Work {
                plan: j.plan.clone(),
                epoch: generation,
                cfg: c.clone(),
                client: http.clone(),
                id: j.row.id.clone(),
                bytes: s.data.clone(),
            })
            .map_err(|_| anyhow::anyhow!("上传线程退出"))?;
            running += 1;
            dirty = true;
        }
        if dirty {
            while jobs.len() > 100 {
                if let Some(i) = jobs.iter().position(|j| j.shot.is_none()) {
                    jobs.remove(i);
                } else {
                    break;
                }
            }
            tell(Event::Rows(
                jobs.iter().rev().map(|j| j.row.clone()).collect(),
                paused,
            ));
            dirty = false;
        }
        let deadline = jobs
            .iter()
            .filter_map(|j| {
                if let Status::Waiting(at) = j.row.status {
                    Some(at)
                } else {
                    j.expiry
                }
            })
            .chain(pause.remaining(now()).map(|wait| Instant::now() + wait))
            .chain(stopping)
            .chain([tick])
            .min()
            .unwrap_or(tick);
        // Keep control messages ahead of pending snapshots, even under a burst of captures.
        enum Wake {
            Control(Result<Command, RecvError>),
            Metadata(Result<(String, Arc<Catalog>), RecvError>),
            Upload(Result<Done, RecvError>),
            Capture(Result<Output, RecvError>),
            Deadline,
        }
        let wake = select_biased! {
            recv(commands) -> m => Wake::Control(m),
            recv(done) -> m => Wake::Upload(m),
            recv(metadata) -> m => Wake::Metadata(m),
            recv(shots) -> m => Wake::Capture(m),
            default(deadline.saturating_duration_since(Instant::now())) => Wake::Deadline,
        };
        match wake {
            Wake::Metadata(Ok((key, info))) if key == c.target() => {
                discovery.loading = false;
                discovery.ready = Some((Instant::now(), info.clone()));
                tell(Event::Catalog(key, info));
            }
            Wake::Metadata(_) => {}
            Wake::Control(cmd) => match cmd {
                Ok(Command::Discover(force)) if valid && c.provider == "imgbed" => {
                    discovery.refresh(&c, &http, &updates, force);
                    if let Some((_, info)) = &discovery.ready {
                        tell(Event::Catalog(c.target(), info.clone()));
                    }
                }
                Err(_) | Ok(Command::Stop) => {
                    epoch.fetch_add(1, Ordering::AcqRel);
                    let _ = input.send(Input::Stop);
                    stopping = Some(Instant::now() + Duration::from_secs(2));
                }
                Ok(Command::List(seq, offset, size, query)) => {
                    if let Some(d) = &db {
                        match d
                            .list(offset, size, &query)
                            .and_then(|list| Ok((list, d.list(0, 5, "")?)))
                        {
                            Ok((mut list, mut top)) => {
                                for row in list.iter_mut().chain(top.iter_mut()) {
                                    row.link.select(&c, &mut row.url);
                                }
                                tell(Event::History(
                                    seq,
                                    list,
                                    top.into_iter()
                                        .filter(|r| upload::safe_link(&r.url))
                                        .collect(),
                                ))
                            }
                            Err(_) => tell(Event::Notice("历史读取失败".into())),
                        }
                    }
                }
                Ok(Command::Delete(id)) => {
                    if db.as_ref().is_some_and(|d| d.delete(id).is_ok()) {
                        tell(Event::Refresh)
                    } else {
                        tell(Event::Notice("历史删除失败".into()));
                    }
                }
                Ok(Command::Read(p)) if valid => {
                    let _ = input.send(Input::Manual(p));
                }
                Ok(Command::Test) if valid => {
                    let _ = input.send(Input::Test);
                }
                Ok(Command::Apply(new)) => {
                    valid = new.validate().is_ok();
                    if valid {
                        http = upload::client(&new)?;
                    }
                    if new.target() != c.target() {
                        discovery = Discovery::default();
                    }
                    c = new;
                    generation += 1;
                    epoch.store(generation, Ordering::Release);
                    invalidate(&mut jobs, &c, paused || !c.auto_watch, db.as_ref());
                    configure(generation, valid, paused, &c);
                    recent.0.clear();
                    dirty = true;
                }
                Ok(action @ (Command::Pause(_) | Command::Resume)) => {
                    let requested = match action {
                        Command::Pause(Some(d)) => {
                            Pause::Until(now() + d.as_secs().min(86400) as i64)
                        }
                        Command::Pause(None) => Pause::Manual,
                        _ => Pause::Off,
                    };
                    pause = if requested.save(pause_path).is_err() {
                        tell(Event::Notice(
                            "暂停状态写入失败，本次保持暂停。重启前请关闭自动监听".into(),
                        ));
                        Pause::Manual
                    } else {
                        requested
                    };
                    paused = pause != Pause::Off;
                    generation += 1;
                    epoch.store(generation, Ordering::Release);
                    invalidate(&mut jobs, &c, paused, db.as_ref());
                    configure(generation, valid, paused, &c);
                    recent.0.clear();
                    dirty = true;
                }
                Ok(Command::Reparse(id)) => {
                    let Some(j) = jobs
                        .iter_mut()
                        .find(|j| j.row.id == id && j.row.status == Status::Unparsed)
                    else {
                        continue;
                    };
                    dirty = true;
                    if expire(j, Instant::now(), db.as_ref()) {
                        continue;
                    }
                    if !valid || j.endpoint != blake3::hash(c.upload_url.as_bytes()) {
                        tell(Event::Notice("请先恢复原上传地址并保存解析规则".into()));
                        continue;
                    }
                    let (Some(sample), Some(shot)) = (&j.sample, &j.shot) else {
                        continue;
                    };
                    match upload::parse(&c, sample) {
                        Ok(link) => {
                            let saved = db.as_mut().is_some_and(|d| {
                                d.finish(
                                    &id,
                                    shot,
                                    &link,
                                    j.started.elapsed().as_millis() as i64,
                                    c.history.enabled,
                                )
                                .is_ok()
                            });
                            if !saved {
                                if let Some(d) = &db {
                                    let _ = d.forget(&id);
                                }
                            }
                            j.row.status = Status::Success;
                            j.row.url = link.url.clone();
                            j.row.link = link;
                            j.row.message = if !saved && c.history.enabled {
                                "解析成功 · 历史未保存".into()
                            } else {
                                "解析成功 · 未重复上传".into()
                            };
                            j.shot = None;
                            j.expiry = None;
                            j.sample = None;
                            tell(Event::Refresh);
                        }
                        Err(e) => j.row.message = format!("未重新上传 · {e}"),
                    }
                    tell(Event::Notice(j.row.message.clone()));
                }
                Ok(Command::Retry(id)) => {
                    if let Some(j) = jobs
                        .iter_mut()
                        .find(|j| j.row.id == id && j.row.status.retry() && j.shot.is_some())
                    {
                        if expire(j, Instant::now(), db.as_ref()) {
                            dirty = true;
                            continue;
                        }
                        if valid && j.target == c.target() && !(j.auto && (paused || !c.auto_watch))
                        {
                            j.row.status = Status::Queued;
                            j.attempt = 0;
                            j.expiry = None;
                            dirty = true;
                        } else {
                            tell(Event::Notice("请恢复原上传配置和监听状态后重试".into()));
                        }
                    }
                }
                Ok(action @ (Command::Clear | Command::Remove(_))) => {
                    jobs.retain(|j| {
                        let drop_it = match &action {
                            Command::Remove(id) => j.row.id == *id && !j.row.status.running(),
                            _ => j.shot.is_none(),
                        };
                        if drop_it {
                            if let Some(d) = &db {
                                let _ = d.forget(&j.row.id);
                            }
                        }
                        !drop_it
                    });
                    dirty = true;
                }
                _ => tell(Event::Notice("请先保存有效的图床配置".into())),
            },
            Wake::Capture(shot) => match shot {
                Ok(Output::Stopped) => anyhow::bail!("图片处理线程异常退出"),
                Ok(Output::Error(n, e)) if n == generation => tell(Event::Notice(e)),
                Ok(Output::Image(n, s)) if n == generation && valid && stopping.is_none() => {
                    if recent.contains(&s, &c) {
                        continue;
                    }
                    let id = Uuid::new_v4().to_string();
                    let accept = || -> Result<()> {
                        let used: usize = jobs
                            .iter()
                            .filter_map(|j| j.shot.as_ref())
                            .map(|s| s.data.len())
                            .sum();
                        ensure!(
                            used + s.data.len() <= c.cache.memory_limit_mb * 1048576
                                && jobs.iter().filter(|j| j.shot.is_some()).count()
                                    < c.upload.queue_capacity,
                            "任务或缓存已满，请移除失败任务后重试"
                        );
                        if c.cache.mode == "disk" {
                            db.as_ref().context("磁盘缓存不可用")?.cache(&c, &id, &s)?;
                        }
                        Ok(())
                    };
                    if let Err(e) = accept() {
                        tell(Event::Notice(e.to_string()));
                        continue;
                    }
                    if s.revision.is_some() {
                        latest = id.clone();
                    }
                    // Deduplication needs only metadata. Do not pin a successfully uploaded image.
                    recent.remember(&s);
                    jobs.push(Job::new(id, s, &c, generation));
                    dirty = true;
                }
                Err(_) if stopping.is_some() => {
                    if running > 0 {
                        thread::sleep(Duration::from_millis(10));
                    }
                }
                Err(_) => anyhow::bail!("采集线程退出"),
                _ => {}
            },
            Wake::Upload(result) => {
                let msg = result.context("上传线程退出")?;
                let (id, r) = match msg {
                    Done::Processing(id) => (id, None),
                    Done::Result(id, r) => (id, Some(r)),
                };
                let Some(j) = jobs
                    .iter_mut()
                    .find(|j| j.row.id == id && j.row.status.running())
                else {
                    continue;
                };
                dirty = true;
                let Some(r) = r else {
                    j.row.status = Status::Processing;
                    continue;
                };
                let Some(s) = j.shot.as_ref() else { continue };
                match r {
                    Ok(link) => {
                        let saved = db.as_mut().is_some_and(|d| {
                            d.finish(
                                &id,
                                s,
                                &link,
                                j.started.elapsed().as_millis() as i64,
                                c.history.enabled,
                            )
                            .is_ok()
                        });
                        if !saved {
                            if let Some(d) = &db {
                                let _ = d.forget(&id);
                            }
                        }
                        j.row.status = Status::Success;
                        j.row.url = link.url.clone();
                        j.row.link = link.clone();
                        let mut msg = "上传成功".to_string();
                        if !saved && c.history.enabled {
                            msg.push_str(" · 历史未保存");
                        }
                        if j.epoch == generation
                            && !paused
                            && stopping.is_none()
                            && s.revision.is_some()
                            && c.copy_to_clipboard
                        {
                            let policy = &c.clipboard.copy_policy;
                            let text = capture::formatted(&c.clipboard.output_format, &link.url);
                            if policy == "force"
                                || (policy == "smart"
                                    && capture::smart(
                                        s.revision,
                                        capture::revision(),
                                        latest == id,
                                    ))
                            {
                                msg.push_str(if capture::copy(&text) {
                                    " · 已复制"
                                } else {
                                    " · 复制失败"
                                });
                            } else if policy == "smart" {
                                msg.push_str(" · 保留当前剪贴板");
                            }
                        }
                        if c.notify_on_success && stopping.is_none() && j.epoch == generation {
                            crate::send_notification(&msg, &c.host());
                        }
                        j.row.message = msg.clone();
                        j.shot = None;
                        tell(Event::Refresh);
                        tell(Event::Notice(msg));
                    }
                    Err(e) => {
                        j.row.message = e.to_string();
                        if let Failure::Retry(_, delay) = &e {
                            if c.auto_retry
                                && j.epoch == generation
                                && j.attempt < c.upload.max_retries
                                && stopping.is_none()
                            {
                                let secs =
                                    delay.unwrap_or(c.upload.retry_delays_seconds[j.attempt]);
                                if secs <= 3600 {
                                    j.attempt += 1;
                                    j.row.status = Status::Waiting(
                                        Instant::now() + Duration::from_secs(secs.max(1)),
                                    );
                                    if let Some(d) = &db {
                                        let _ = d.stage(&id, "waiting", now() + 86400);
                                    }
                                    continue;
                                }
                            }
                        }
                        j.row.status = match e {
                            Failure::Unknown(_) => Status::Unknown,
                            Failure::Unparsed(_, sample) => {
                                j.sample = Some(sample);
                                Status::Unparsed
                            }
                            _ => Status::Failed,
                        };
                        let state = if matches!(j.row.status, Status::Unknown | Status::Unparsed) {
                            "sending"
                        } else {
                            "failed"
                        };
                        retain_snapshot(j, &c, db.as_ref(), state);
                        tell(Event::Notice(j.row.message.clone()));
                    }
                }
                tracing::info!(task=%id, status=j.row.status.label(),elapsed_ms=j.started.elapsed().as_millis() as u64,"upload");
            }
            Wake::Deadline => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
