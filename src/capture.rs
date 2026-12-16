use crate::config::Config;
use anyhow::{ensure, Context, Result};
use crossbeam_channel::{bounded, select_biased, Receiver, Sender};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat, ImageReader};
use notify::Watcher;
use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Snapshot {
    pub data: Arc<[u8]>,
    pub plan: crate::imgbed::Plan,
    pub hash: String,
    pub width: u32,
    pub height: u32,
    pub revision: Option<u64>,
    pub source: &'static str,
}
impl Snapshot {
    pub fn new(data: Vec<u8>, width: u32, height: u32, source: &'static str) -> Self {
        Self {
            plan: Default::default(),
            hash: blake3::hash(&data).to_hex().to_string(),
            data: data.into(),
            width,
            height,
            revision: None,
            source,
        }
    }
    pub fn automatic(&self) -> bool {
        matches!(self.source, "自动" | "目录")
    }
}
pub enum Input {
    Configure(u64, Option<Arc<Config>>, bool),
    Manual(Option<PathBuf>),
    Test,
    Stop,
}
pub enum Output {
    Image(u64, Snapshot),
    Error(u64, String),
    Stopped,
}
pub fn encode(img: &DynamicImage, fmt: ImageFormat) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, fmt)?;
    Ok(buf.into_inner())
}
fn size_ok(c: &Config, n: usize) -> Result<()> {
    ensure!(
        n > 0 && n <= c.image.max_size_mb * 1048576,
        "图片过大或为空"
    );
    Ok(())
}
pub fn dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let (w, h) = reader.into_dimensions()?;
    ensure!(u64::from(w) * u64::from(h) <= 40_000_000, "图片像素过多");
    ensure!(w > 0 && h > 0, "图片尺寸无效");
    Ok((w, h))
}
pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    dimensions(bytes)?;
    Ok(image::load_from_memory(bytes)?)
}
// Reject incomplete or corrupted chunks without allocating a full RGBA surface.
fn check_png(data: &[u8]) -> Result<()> {
    let mut rest = &data[8..];
    let mut pixels = false;
    while rest.len() >= 12 {
        let n = u32::from_be_bytes(rest[..4].try_into()?) as usize;
        ensure!(n <= rest.len() - 12, "PNG 数据不完整");
        let crc = u32::from_be_bytes(rest[n + 8..n + 12].try_into()?);
        ensure!(crc32fast::hash(&rest[4..n + 8]) == crc, "PNG 校验失败");
        match &rest[4..8] {
            b"IDAT" if n > 0 => pixels = true,
            b"IEND" if n == 0 && pixels && rest.len() == 12 => return Ok(()),
            _ => {}
        }
        rest = &rest[12 + n..];
    }
    anyhow::bail!("PNG 数据不完整")
}
fn prepare(c: &Config, data: Vec<u8>, source: &'static str) -> Result<Snapshot> {
    size_ok(c, data.len())?;
    let fmt = image::guess_format(&data)?;
    let keep_png =
        c.image.format == "png" && fmt == ImageFormat::Png && c.image.preserve_original_png;
    if keep_png {
        let (w, h) = dimensions(&data)?;
        check_png(&data)?;
        return Ok(Snapshot::new(data, w, h, source));
    }
    let img = decode(&data)?;
    let data = if c.image.format == "webp" {
        encode(&img, ImageFormat::WebP)?
    } else {
        encode(&img, ImageFormat::Png)?
    };
    size_ok(c, data.len())?;
    Ok(Snapshot::new(data, img.width(), img.height(), source))
}
fn rgba(c: &Config) -> Result<Vec<u8>> {
    let mut cb = arboard::Clipboard::new().context("无法访问剪贴板")?;
    let img = cb
        .get_image()
        .map_err(|_| anyhow::anyhow!("剪贴板没有可读取的图片"))?;
    ensure!(img.bytes.len() <= 160_000_000, "图片像素过多");
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(
        &img.bytes,
        img.width as u32,
        img.height as u32,
        ExtendedColorType::Rgba8,
    )?;
    size_ok(c, out.len())?;
    Ok(out)
}
#[cfg(target_os = "macos")]
pub fn revision() -> Option<u64> {
    objc2::rc::autoreleasepool(|_| {
        Some(unsafe { objc2_app_kit::NSPasteboard::generalPasteboard().changeCount() } as u64)
    })
}
#[cfg(not(target_os = "macos"))]
pub fn revision() -> Option<u64> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    Some(u64::from_le_bytes(
        blake3::hash(&image.bytes).as_bytes()[..8].try_into().ok()?,
    ))
}
#[cfg(target_os = "macos")]
fn read(c: &Config) -> Result<Option<Vec<u8>>> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG, NSPasteboardTypeTIFF};
    objc2::rc::autoreleasepool(|_| {
        let pb = unsafe { NSPasteboard::generalPasteboard() };
        let types = unsafe { pb.types() }.context("剪贴板暂不可读，请检查系统粘贴权限")?;
        ensure!(!types.is_empty(), "剪贴板暂无数据");
        if types
            .iter()
            .any(|t| unsafe { t.isEqualToString(NSPasteboardTypePNG) })
        {
            if let Some(raw) = unsafe { pb.dataForType(NSPasteboardTypePNG) } {
                size_ok(c, raw.bytes().len())?;
                return Ok(Some(raw.bytes().to_vec()));
            }
        }
        for kind in types.iter() {
            if matches!(
                kind.to_string().as_str(),
                "public.jpeg" | "public.webp" | "org.webmproject.webp" | "public.tiff"
            ) {
                if let Some(raw) = unsafe { pb.dataForType(kind) } {
                    if raw.bytes().len() <= c.image.max_size_mb * 1048576
                        && image::guess_format(raw.bytes()).is_ok()
                    {
                        return Ok(Some(raw.bytes().to_vec()));
                    }
                }
            }
        }
        if types.iter().any(|t| {
            (unsafe {
                t.isEqualToString(NSPasteboardTypeTIFF) || t.isEqualToString(NSPasteboardTypePNG)
            }) || matches!(
                t.to_string().as_str(),
                "public.jpeg" | "public.heic" | "public.webp" | "com.compuserve.gif"
            )
        }) {
            return rgba(c).map(Some);
        }
        Ok(None)
    })
}
#[cfg(not(target_os = "macos"))]
fn read(c: &Config) -> Result<Option<Vec<u8>>> {
    rgba(c).map(Some)
}
struct Raw {
    epoch: u64,
    config: Arc<Config>,
    revision: Option<u64>,
    bytes: Vec<u8>,
    manual: bool,
}
fn clipboard(
    c: &Arc<Config>,
    manual: bool,
    rev: Option<u64>,
    epoch: u64,
    queue: &Sender<Raw>,
) -> Result<()> {
    let Some(bytes) = read(c)? else {
        ensure!(!manual, "剪贴板没有图片");
        return Ok(());
    };
    ensure!(rev == revision(), "剪贴板已更新");
    queue
        .try_send(Raw {
            epoch,
            config: c.clone(),
            revision: rev,
            bytes,
            manual,
        })
        .map_err(|_| anyhow::anyhow!("图片处理队列已满，请稍后重试"))
}
fn file(c: &Config, p: &Path, manual: bool) -> Result<Snapshot> {
    ensure!(p.symlink_metadata()?.is_file(), "仅支持普通图片文件");
    use std::io::Read;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(p)?;
    size_ok(c, file.metadata()?.len() as usize)?;
    let mut data = Vec::new();
    file.take((c.image.max_size_mb * 1048576 + 1) as u64)
        .read_to_end(&mut data)?;
    let mut shot = prepare(c, data, if manual { "拖放" } else { "目录" })?;
    if c.provider == "imgbed" && c.imgbed.policy.as_ref().is_some_and(|p| p.preserve_name) {
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            let safe: String = stem
                .chars()
                .filter(|ch| !ch.is_control() && !matches!(ch, '/' | '\\' | '"'))
                .take(96)
                .collect();
            if !safe.trim_matches([' ', '.']).is_empty() {
                shot.plan.name = safe;
            }
        }
    }
    Ok(shot)
}
pub fn copy(text: &str) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut cb| cb.set_text(text.to_string()))
        .is_ok()
}
pub fn formatted(mode: &str, url: &str) -> String {
    match mode {
        "markdown" => format!("![](<{}>)", url.replace('>', "%3E").replace('<', "%3C")),
        "html" => format!(
            "<img src=\"{}\" alt=\"\">",
            url.replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        ),
        "bbcode" => format!("[img]{}[/img]", url.replace('[', "%5B").replace(']', "%5D")),
        _ => url.to_owned(),
    }
}
pub fn smart(rev: Option<u64>, current: Option<u64>, latest: bool) -> bool {
    cfg!(target_os = "macos") && latest && rev.is_some() && rev == current
}
type Files = HashMap<PathBuf, (u64, std::time::SystemTime)>;
fn scan(p: &Path) -> Result<Files> {
    let mut files = Files::new();
    for e in std::fs::read_dir(p)?.flatten() {
        if !e.file_type().is_ok_and(|f| f.is_file())
            || e.file_name().to_string_lossy().starts_with('.')
        {
            continue;
        }
        if !matches!(
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "tif" | "tiff"
        ) {
            continue;
        }
        if let Ok(m) = e.metadata() {
            if let Ok(stamp) = m.modified() {
                files.insert(e.path(), (m.len(), stamp));
            }
        }
    }
    Ok(files)
}
fn watch(dir: &Path, tx: Sender<()>) -> Result<notify::RecommendedWatcher> {
    let mut w = notify::recommended_watcher(move |_: notify::Result<notify::Event>| {
        let _ = tx.try_send(());
    })?;
    w.watch(dir, notify::RecursiveMode::NonRecursive)?;
    Ok(w)
}
fn supervise(tx: Sender<Output>, f: impl FnOnce(Sender<Output>) + Send + 'static) {
    std::thread::spawn(move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(tx.clone()))).is_err() {
            let _ = tx.send(Output::Stopped);
        }
    });
}
pub fn listen(rx: Receiver<Input>, tx: Sender<Output>) {
    let (files, frx) = crossbeam_channel::unbounded();
    let (raw, images) = bounded::<Raw>(2);
    supervise(tx.clone(), move |out| file_loop(frx, out));
    supervise(tx.clone(), move |out| {
        for r in images {
            let result =
                prepare(&r.config, r.bytes, if r.manual { "手动" } else { "自动" }).map(|mut s| {
                    s.revision = r.revision;
                    s
                });
            emit(&out, r.epoch, result);
        }
    });
    let mut seen = None;
    let mut epoch = 0;
    let mut config: Option<Arc<Config>> = None;
    let mut active = false;
    let mut last = Instant::now();
    let mut retries = 0;
    let mut retry_revision = None;
    loop {
        let delay = if let Some(c) = config.as_ref().filter(|_| active) {
            let ms = match last.elapsed().as_secs() {
                0..=9 => c.clipboard.active_poll_ms,
                10..=59 => c.clipboard.normal_poll_ms,
                _ => c.clipboard.idle_poll_ms,
            };
            Duration::from_millis(if retries > 0 { 60 } else { ms })
        } else {
            Duration::from_secs(86400)
        };
        match rx.recv_timeout(delay) {
            Ok(Input::Configure(n, c, on)) => {
                epoch = n;
                active = on;
                config = c.clone();
                seen = if active { revision() } else { None };
                last = Instant::now();
                retries = 0;
                retry_revision = None;
                if files.send(Input::Configure(n, c, on)).is_err() {
                    return;
                }
                continue;
            }
            Ok(Input::Manual(None)) => {
                if let Some(c) = &config {
                    if let Err(e) = clipboard(c, true, revision(), epoch, &raw) {
                        let _ = tx.send(Output::Error(epoch, e.to_string()));
                    }
                }
            }
            Ok(Input::Stop) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
            Ok(other) => {
                if files.send(other).is_err() {
                    return;
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
        }
        let Some(c) = config.as_ref().filter(|_| active) else {
            continue;
        };
        let rev = revision();
        if rev == seen {
            continue;
        }
        if retry_revision != rev {
            retries = 0;
            retry_revision = rev;
        }
        last = Instant::now();
        if rev.is_some() {
            if let Err(e) = clipboard(c, false, rev, epoch, &raw) {
                if retries < 2 {
                    retries += 1;
                    continue;
                }
                emit(&tx, epoch, Err(e));
            }
        }
        seen = rev;
        retries = 0;
    }
}
fn file_loop(rx: Receiver<Input>, tx: Sender<Output>) {
    let (signal, changed) = bounded(1);
    let mut _watcher = None;
    let mut baseline = Files::new();
    let mut pending: Option<Instant> = None;

    let mut epoch = 0;
    let mut config: Option<Arc<Config>> = None;
    let mut active = false;

    let mut settling: HashMap<PathBuf, u8> = HashMap::new();
    loop {
        let delay = Duration::from_secs(86400);
        let delay = pending.map_or(delay, |d| {
            delay.min(d.saturating_duration_since(Instant::now()))
        });
        enum Wake {
            Input(Result<Input, crossbeam_channel::RecvError>),
            File,
            Tick,
        }
        let wake = select_biased! {
            recv(rx) -> cmd=> Wake::Input(cmd),
            recv(changed) -> _=> Wake::File,
            default(delay)=> Wake::Tick
        };
        match wake {
            Wake::Input(cmd) => match cmd {
                Ok(Input::Configure(n, c, on)) => {
                    settling.clear();
                    epoch = n;
                    config = c;
                    active = on;

                    _watcher = None;
                    pending = None;

                    if let Some(dir) = config
                        .as_ref()
                        .filter(|_| active)
                        .and_then(|c| c.watch_directory.as_deref())
                    {
                        match watch(dir, signal.clone()).and_then(|w| Ok((w, scan(dir)?))) {
                            Ok((w, b)) => {
                                _watcher = Some(w);
                                baseline = b;
                            }
                            Err(_) => {
                                let _ = tx.send(Output::Error(
                                    epoch,
                                    "截图目录不可用，请检查访问权限".into(),
                                ));
                            }
                        }
                    }
                    continue;
                }
                Ok(Input::Manual(Some(p))) => {
                    if let Some(c) = &config {
                        emit(&tx, epoch, file(c, &p, true));
                    }
                }
                Ok(Input::Test) => {
                    if let Some(c) = &config {
                        emit(
                            &tx,
                            epoch,
                            encode(&DynamicImage::new_rgba8(16, 16), ImageFormat::Png)
                                .and_then(|d| prepare(c, d, "测试")),
                        );
                    }
                }
                _ => return,
            },
            Wake::File => {
                if active {
                    pending.get_or_insert(Instant::now() + Duration::from_millis(300));
                }
            }
            Wake::Tick => {}
        }
        let Some(c) = config.as_ref().filter(|_| active) else {
            continue;
        };
        if pending.is_some_and(|t| Instant::now() >= t) {
            pending = None;
            if let Some(dir) = &c.watch_directory {
                if let Ok(fresh) = scan(dir) {
                    let mut paths: Vec<_> = fresh
                        .iter()
                        .filter(|(p, m)| baseline.get(*p) != Some(*m))
                        .collect();
                    paths.sort_by_key(|(_, m)| m.1);
                    let mut retry_paths = Vec::new();
                    for (p, m) in paths {
                        if !rx.is_empty() {
                            retry_paths.push(p.clone());
                            continue;
                        }
                        let stable = file(c, p, false).ok().filter(|_| {
                            p.metadata()
                                .is_ok_and(|a| a.len() == m.0 && a.modified().ok() == Some(m.1))
                        });
                        if let Some(s) = stable {
                            emit(&tx, epoch, Ok(s));
                            settling.remove(p);
                        } else {
                            let attempt = settling.entry(p.clone()).or_default();
                            *attempt += 1;
                            if *attempt < 4 {
                                retry_paths.push(p.clone());
                            } else {
                                settling.remove(p);
                                let _ = tx.send(Output::Error(
                                    epoch,
                                    "目录文件无法读取，请检查图片格式或大小".into(),
                                ));
                            }
                        }
                    }
                    if !retry_paths.is_empty() {
                        pending = Some(Instant::now() + Duration::from_millis(500));
                    }
                    let mut fresh = fresh;
                    for path in retry_paths {
                        fresh.remove(&path);
                    }
                    settling.retain(|p, _| p.exists());
                    baseline = fresh;
                }
            }
        }
    }
}
fn emit(tx: &Sender<Output>, n: u64, result: Result<Snapshot>) {
    let _ = tx.send(match result {
        Ok(s) => Output::Image(n, s),
        Err(e) => Output::Error(n, e.to_string()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrupt_png_rejected_before_fast_path() {
        let bytes = encode(&DynamicImage::new_rgba8(4, 4), ImageFormat::Png).unwrap();
        let mut broken = bytes.clone();
        broken[35] ^= 1;
        assert!(prepare(&Config::default(), broken, "测试").is_err());
        assert!(prepare(
            &Config::default(),
            bytes[..bytes.len() - 8].to_vec(),
            "测试"
        )
        .is_err());
    }
    #[test]
    fn processing_panic_is_visible() {
        let (tx, rx) = bounded(1);
        supervise(tx, |_| panic!("simulated processor exit"));
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(3)),
            Ok(Output::Stopped)
        ));
    }
    #[test]
    #[ignore = "run separately to measure native peak memory"]
    fn png_4k_8k() {
        for (w, h) in [(3840, 2160), (7680, 4320)] {
            let bytes = encode(&DynamicImage::new_rgba8(w, h), ImageFormat::Png).unwrap();
            let started = Instant::now();
            for _ in 0..4 {
                let s = prepare(&Config::default(), bytes.clone(), "测试").unwrap();
                assert_eq!((s.width, s.height), (w, h));
                assert_eq!(&*s.data, bytes);
            }
            eprintln!("PNG x4 {w}x{h} {:?}", started.elapsed());
        }
    }
}
