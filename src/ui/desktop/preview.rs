// Only record IDs cross the scheme bridge. Resolve them against current app state.
use super::*;
use crate::capture::Snapshot;
use image::ImageFormat;
use reqwest::{blocking::Client, Url};
use std::{io::Read, sync::Weak};

extern "C" {
    fn rcu_image_pending(ticket: u64) -> bool;
    fn rcu_image_finish(ticket: u64, data: *const u8, len: usize, mime: *const c_char);
}

const LIMIT: u64 = 32 * 1024 * 1024;
enum Source {
    Pending(Weak<Snapshot>),
    Remote(Url),
    Fixture,
}
struct Request {
    ticket: u64,
    full: bool,
    source: Source,
}

pub(super) struct Pool(crossbeam_channel::Sender<Request>);
impl Default for Pool {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::bounded::<Request>(48);
        for _ in 0..3 {
            let rx = rx.clone();
            std::thread::spawn(move || {
                // Never reuse upload headers, credentials, redirects or cookies.
                let client = Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_secs(15))
                    .build()
                    .ok();
                while let Ok(req) = rx.recv() {
                    if !unsafe { rcu_image_pending(req.ticket) } {
                        continue;
                    }
                    let ticket = req.ticket;
                    if serve(req, client.as_ref()).is_err() {
                        finish(ticket, &[], c"image/png");
                    }
                }
            });
        }
        Self(tx)
    }
}

fn finish(ticket: u64, bytes: &[u8], mime: &CStr) {
    // The native bridge copies the buffer before returning.
    unsafe { rcu_image_finish(ticket, bytes.as_ptr(), bytes.len(), mime.as_ptr()) };
}

fn serve(req: Request, client: Option<&Client>) -> Result<()> {
    let bytes: Arc<[u8]> = match req.source {
        Source::Pending(shot) => shot.upgrade().context("任务已释放")?.data.clone(),
        Source::Remote(url) => {
            let response = client.context("预览不可用")?.get(url).send()?;
            ensure!(response.status() == 200, "图片不可用");
            ensure!(response.content_length().unwrap_or(0) <= LIMIT, "图片过大");
            let mut data = Vec::new();
            response.take(LIMIT + 1).read_to_end(&mut data)?;
            ensure!(data.len() as u64 <= LIMIT, "图片过大");
            data.into()
        }
        Source::Fixture => {
            capture::encode(&image::DynamicImage::new_rgba8(1152, 768), ImageFormat::Png)?.into()
        }
    };
    let mime = match image::guess_format(&bytes)? {
        ImageFormat::Png => c"image/png",
        ImageFormat::WebP => c"image/webp",
        ImageFormat::Jpeg => c"image/jpeg",
        _ => bail!("不支持该预览格式"),
    };
    let (w, h) = capture::dimensions(&bytes)?;
    if req.full || w.max(h) <= 768 {
        finish(req.ticket, &bytes, mime);
    } else {
        // Serialize large raster allocations. Only the visible card goes to WebKit.
        static DECODE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = DECODE.lock().unwrap_or_else(|e| e.into_inner());
        if unsafe { rcu_image_pending(req.ticket) } {
            let card = capture::decode(&bytes)?.thumbnail(768, 768);
            finish(
                req.ticket,
                &capture::encode(&card, ImageFormat::Png)?,
                c"image/png",
            );
        }
    }
    Ok(())
}

fn remote(c: &Config, link: &str) -> Option<Url> {
    let bed = c.provider == "imgbed";
    if !c.history.network_preview.unwrap_or(bed) || !upload::safe_link(link) {
        return None;
    }
    let url = Url::parse(link).ok()?;
    let origin = Url::parse(&c.upload_url).ok()?.origin();
    (url.scheme() == "https"
        && url.origin() == origin
        && url.query().is_none()
        && url.fragment().is_none()
        && (!bed || url.path().starts_with("/file/")))
    .then_some(url)
}

impl App {
    fn preview_source(&self, id: &str) -> Option<Source> {
        if self.web.smoke && id == "fixture" {
            return Some(Source::Fixture);
        }
        if let Some(row) = self.rows.iter().find(|r| r.id == id) {
            if row.url.is_empty() {
                return Some(Source::Pending(row.original.clone()));
            }
            return remote(&self.saved, row.link.preview(&row.url)?).map(Source::Remote);
        }
        let key = id.parse::<i64>().ok()?;
        let record = self
            .history
            .iter()
            .chain(&self.web.recent)
            .find(|r| r.id == key)?;
        remote(&self.saved, record.link.preview(&record.url)?).map(Source::Remote)
    }

    pub(super) fn request_image(&self, msg: &Value, id: &str) {
        let ticket = msg["ticket"].as_u64().unwrap_or_default();
        if let Some(source) = self.preview_source(id) {
            let req = Request {
                ticket,
                full: msg["full"] == true,
                source,
            };
            if self.web.images.0.try_send(req).is_ok() {
                return;
            }
        }
        finish(ticket, &[], c"image/png");
    }
}

#[test]
fn restrict_preview_to_saved_image_origin() {
    let mut c = Config {
        provider: "imgbed".into(),
        upload_url: "https://example.org/upload?authCode=fixture".into(),
        ..Default::default()
    };
    let link = "https://example.org/file/a.png";
    assert_eq!(remote(&c, link).unwrap().as_str(), link);
    for bad in [
        "http://example.org/file/a",
        "https://example.org:8443/file/a",
        "https://other.example/file/a",
        "https://example.org/file/a?secret=value",
        "https://example.org/file/../admin",
        "https://user@example.org/file/a",
    ] {
        assert!(remote(&c, bad).is_none());
    }
    c.history.network_preview = Some(false);
    assert!(remote(&c, link).is_none());
    c.provider = "custom_http".into();
    c.history.network_preview = None;
    assert!(remote(&c, link).is_none());
}
