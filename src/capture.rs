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
    pub hash: String,
    pub width: u32,
    pub height: u32,
    pub revision: Option<u64>,
    pub source: &'static str,
    pub thumb: Option<Vec<u8>>,
}
impl Snapshot {
    pub fn new(data: Vec<u8>, width: u32, height: u32, source: &'static str) -> Self {
        Self {
            hash: blake3::hash(&data).to_hex().to_string(),
            data: data.into(),
            width,
            height,
            revision: None,
            source,
            thumb: None,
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
pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let (w, h) = reader.into_dimensions()?;
    ensure!(u64::from(w) * u64::from(h) <= 40_000_000, "图片像素过多");
    Ok(image::load_from_memory(bytes)?)
}
fn prepare(c: &Config, data: Vec<u8>, source: &'static str) -> Result<Snapshot> {
    size_ok(c, data.len())?;
    let fmt = image::guess_format(&data)?;
    let img = decode(&data)?;
    let data = if c.image.format == "webp" {
        encode(&img, ImageFormat::WebP)?
    } else if fmt == ImageFormat::Png && c.image.preserve_original_png {
        data
    } else {
        encode(&img, ImageFormat::Png)?
    };
    size_ok(c, data.len())?;
    let mut shot = Snapshot::new(data, img.width(), img.height(), source);
    if c.history.enabled && c.history.thumbnail_enabled {
        shot.thumb = Some(encode(&img.thumbnail(144, 96), ImageFormat::Png)?);
    }
    Ok(shot)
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
fn clipboard(c: &Config, manual: bool, rev: Option<u64>) -> Result<Option<Snapshot>> {
    let Some(data) = read(c)? else {
        return Ok(None);
    };
    ensure!(rev == revision(), "剪贴板已更新");
    let mut s = prepare(c, data, if manual { "手动" } else { "自动" })?;
    s.revision = rev;
    Ok(Some(s))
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
    prepare(c, data, if manual { "拖放" } else { "目录" })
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
pub fn listen(rx: Receiver<Input>, tx: Sender<Output>) {
    let (signal, changed) = bounded(1);
    let mut _watcher = None;
    let mut baseline = Files::new();
    let mut pending: Option<Instant> = None;
    let mut seen = None;
    let mut epoch = 0;
    let mut config: Option<Arc<Config>> = None;
    let mut active = false;
    let mut last = Instant::now();
    let mut retries = 0;
    let mut settling: HashMap<PathBuf, u8> = HashMap::new();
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
                    seen = if active { revision() } else { None };
                    _watcher = None;
                    pending = None;
                    last = Instant::now();
                    retries = 0;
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
                Ok(Input::Manual(p)) => {
                    if let Some(c) = &config {
                        let r = if let Some(p) = p {
                            file(c, &p, true)
                        } else {
                            clipboard(c, true, revision()).and_then(|s| s.context("剪贴板没有图片"))
                        };
                        emit(&tx, epoch, r);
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
        let rev = revision();
        if rev == seen {
            continue;
        }
        last = Instant::now();
        if rev.is_none() {
            seen = None;
            continue;
        }
        match clipboard(c, false, rev) {
            Ok(Some(s)) => emit(&tx, epoch, Ok(s)),
            Ok(None) => {}
            Err(_) if retries < 2 => {
                retries += 1;
                continue;
            }
            Err(e) => emit(&tx, epoch, Err(e)),
        }
        seen = rev;
        retries = 0;
    }
}
fn emit(tx: &Sender<Output>, n: u64, result: Result<Snapshot>) {
    let _ = tx.send(match result {
        Ok(s) => Output::Image(n, s),
        Err(e) => Output::Error(n, e.to_string()),
    });
}
