use crate::{
    capture::{self, Input, Output, Snapshot},
    config::Config,
    storage::{now, Store},
    upload::{self, Failure, Link},
};
use anyhow::{ensure, Context, Result};
use crossbeam_channel::{bounded, select_biased, unbounded, Receiver, RecvError, Sender};
use std::{
    path::PathBuf,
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
    Pause(Option<Duration>),
    Resume,
    Read(Option<PathBuf>),
    Test,
    Retry(String),
    Remove(String),
    Clear,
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
    pub id: String,
    pub status: Status,
    pub label: String,
    pub message: String,
    pub url: String,
}
pub enum Event {
    Rows(Vec<Row>, bool),
    Notice(String),
    Refresh,
}
struct Job {
    row: Row,
    shot: Option<Snapshot>,
    target: String,
    auto: bool,
    attempt: usize,
    expiry: Option<Instant>,
    started: Instant,
    epoch: u64,
}
impl Job {
    fn new(id: String, s: Snapshot, c: &Config, epoch: u64) -> Self {
        let label = format!(
            "{}   {}  ·  {} × {}  ·  {} KB",
            chrono::Local::now().format("%T"),
            s.source,
            s.width,
            s.height,
            s.data.len().div_ceil(1024)
        );
        Self {
            row: Row {
                id,
                status: Status::Queued,
                label,
                message: String::new(),
                url: String::new(),
            },
            target: c.target(),
            auto: s.automatic(),
            shot: Some(s),
            attempt: 0,
            expiry: None,
            started: Instant::now(),
            epoch,
        }
    }
}
struct Work {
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
            if let Err(e) = run(c, cmd, &tell, Store::open()) {
                tell(Event::Notice(format!("后台服务暂停 · {e}")));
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
                    upload::send(&job.client, &job.cfg, &job.bytes, || {
                        let _ = tx.send(Done::Processing(id.clone()));
                    })
                };
                let _ = tx.send(Done::Result(id, result));
            }
        });
    }
    (work, done)
}
fn invalidate(jobs: &mut [Job], c: &Config, pause: bool) {
    let target = c.target();
    for j in jobs {
        if matches!(j.row.status, Status::Queued | Status::Waiting(_))
            && j.shot.is_some()
            && (j.target != target || (pause && j.auto))
        {
            j.row.status = Status::Frozen;
            j.row.message = if j.target != target {
                "上传配置已更改，请恢复原配置或移除任务"
            } else {
                "恢复后可手动继续"
            }
            .into();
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
fn run(
    mut c: Arc<Config>,
    commands: Receiver<Command>,
    tell: &impl Fn(Event),
    db: Result<Store>,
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
    let mut paused = false;
    let mut resume_at = None;
    let mut valid = c.validate().is_ok();
    let mut http = upload::client(&if valid {
        (*c).clone()
    } else {
        Config::default()
    })?;
    let mut jobs: Vec<Job> = Vec::new();
    let mut recent: Option<(Snapshot, Instant)> = None;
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
                                + Duration::from_secs(c.cache.failed_retention_minutes * 60),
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
        if resume_at.is_some_and(|end| t >= end) {
            resume_at = None;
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
        if recent
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed().as_secs() > c.deduplication.window_seconds.min(60))
        {
            recent = None;
        }
        let mut running = jobs.iter().filter(|j| j.row.status.running()).count();
        if stopping.is_some_and(|end| t >= end || running == 0) {
            break;
        }
        for j in &mut jobs {
            if j.expiry.is_some_and(|x| t >= x) && !j.row.status.running() {
                j.shot = None;
                j.expiry = None;
                j.row.status = Status::Expired;
                j.row.message = "原图已清理，无法重试".into();
                if let Some(d) = &db {
                    let _ = d.forget(&j.row.id);
                }
                dirty = true;
            }
            if matches!(j.row.status,Status::Waiting(at) if t>=at) {
                j.row.status = Status::Queued;
                dirty = true;
            }
            if stopping.is_some()
                || !valid
                || running >= c.upload.concurrency
                || j.row.status != Status::Queued
            {
                continue;
            }
            if j.target != c.target() || (j.auto && (paused || !c.auto_watch)) {
                j.row.status = Status::Frozen;
                dirty = true;
                continue;
            }
            let Some(s) = &j.shot else { continue };
            if c.cache.mode == "disk"
                && db
                    .as_ref()
                    .is_none_or(|d| d.stage(&j.row.id, "sending", now() + 86400).is_err())
            {
                j.row.status = Status::Failed;
                j.row.message = "无法提交持久化状态".into();
                dirty = true;
                continue;
            }
            j.started = t;
            j.epoch = generation;
            j.expiry = None;
            j.row.status = Status::Uploading;
            j.row.message.clear();
            work.send(Work {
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
            .chain(resume_at)
            .chain(stopping)
            .chain([tick])
            .min()
            .unwrap_or(tick);
        // Keep control messages ahead of pending snapshots, even under a burst of captures.
        enum Wake {
            Control(Result<Command, RecvError>),
            Upload(Result<Done, RecvError>),
            Capture(Result<Output, RecvError>),
            Deadline,
        }
        let wake = select_biased! {
            recv(commands) -> m => Wake::Control(m),
            recv(done) -> m => Wake::Upload(m),
            recv(shots) -> m => Wake::Capture(m),
            default(deadline.saturating_duration_since(Instant::now())) => Wake::Deadline,
        };
        match wake {
            Wake::Control(cmd) => match cmd {
                Err(_) | Ok(Command::Stop) => {
                    epoch.fetch_add(1, Ordering::AcqRel);
                    let _ = input.send(Input::Stop);
                    stopping = Some(Instant::now() + Duration::from_secs(2));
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
                    c = new;
                    generation += 1;
                    epoch.store(generation, Ordering::Release);
                    invalidate(&mut jobs, &c, paused || !c.auto_watch);
                    configure(generation, valid, paused, &c);
                    recent = None;
                    dirty = true;
                }
                Ok(action @ (Command::Pause(_) | Command::Resume)) => {
                    paused = matches!(action, Command::Pause(_));
                    resume_at = if let Command::Pause(Some(d)) = action {
                        Some(Instant::now() + d)
                    } else {
                        None
                    };
                    generation += 1;
                    epoch.store(generation, Ordering::Release);
                    invalidate(&mut jobs, &c, paused);
                    configure(generation, valid, paused, &c);
                    recent = None;
                    dirty = true;
                }
                Ok(Command::Retry(id)) => {
                    if let Some(j) = jobs
                        .iter_mut()
                        .find(|j| j.row.id == id && j.row.status.retry() && j.shot.is_some())
                    {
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
                Ok(Output::Error(n, e)) if n == generation => tell(Event::Notice(e)),
                Ok(Output::Image(n, s)) if n == generation && valid && stopping.is_none() => {
                    if recent
                        .as_ref()
                        .is_some_and(|(old, t)| duplicate(old, &s, t.elapsed(), &c))
                    {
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
                    let fingerprint = Snapshot {
                        data: Arc::from([]),
                        thumb: None,
                        ..s.clone()
                    };
                    recent = Some((fingerprint, Instant::now()));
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
                        let mut msg = "上传成功".to_string();
                        if !saved && c.history.enabled {
                            msg.push_str(" · 历史未保存");
                        }
                        if j.epoch == generation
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
                        j.row.status = if matches!(e, Failure::Unknown(_)) {
                            Status::Unknown
                        } else {
                            Status::Failed
                        };
                        let ttl = c.cache.failed_retention_minutes.clamp(1, 43200) * 60;
                        j.expiry = Some(Instant::now() + Duration::from_secs(ttl));
                        if let Some(d) = &db {
                            let _ = d.stage(
                                &id,
                                if j.row.status == Status::Unknown {
                                    "sending"
                                } else {
                                    "failed"
                                },
                                now() + ttl as i64,
                            );
                        }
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
