mod capture;
mod config;
mod imgbed;
#[cfg(target_os = "macos")]
mod macos;
mod pause;
mod service;
mod storage;
mod ui;
mod upload;
#[cfg(target_os = "macos")]
use config::data_dir;
use crossbeam_channel::{unbounded, Receiver};
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, sync::Arc, thread};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
    Icon as TrayIconImg, TrayIcon, TrayIconBuilder,
};
#[cfg(target_os = "macos")]
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
fn show_main_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    if cfg!(target_os = "macos") {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    #[cfg(target_os = "macos")]
    macos::activate();
}

fn hide_main_window_to_background(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
}
// ── 系统通知 ─────────────────────────────────────────────
#[cfg(target_os = "macos")]
static NOTIFICATION_AUTH_REQUESTED: AtomicBool = AtomicBool::new(false);

fn send_notification(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let title = title.to_owned();
        let body = body.to_owned();
        let spawn_result = std::thread::Builder::new()
            .name("success-notification".to_owned())
            .spawn(move || {
                if !NOTIFICATION_AUTH_REQUESTED.swap(true, Ordering::AcqRel) {
                    if let Err(error) = futures_lite::future::block_on(notify_rust::request_auth())
                    {
                        eprintln!("请求 macOS 系统通知权限失败：{error}");
                    }
                }

                let mut notification = notify_rust::Notification::new();
                notification
                    .summary(&title)
                    .body(&body)
                    .timeout(notify_rust::Timeout::Milliseconds(4000));

                if let Err(error) = futures_lite::future::block_on(notification.show_async()) {
                    eprintln!("发送 macOS 系统通知失败：{error}");
                }
            });
        if let Err(error) = spawn_result {
            eprintln!("启动 macOS 通知线程失败：{error}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = notify_rust::Notification::new()
            .summary(title)
            .body(body)
            .timeout(notify_rust::Timeout::Milliseconds(4000))
            .show();
    }
}

// ── 字体加载 ─────────────────────────────────────────────
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // 内嵌 Noto Emoji 字体（编译时打包）
    fonts.font_data.insert(
        "noto_emoji".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/NotoEmoji-Regular.ttf")),
    );

    // CJK 字体候选（系统字体）
    let candidates: &[&str] = &[
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/Library/Fonts/Arial Unicode MS.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(data) = fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(data));
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .get_mut(&egui::FontFamily::Monospace)
                .unwrap()
                .push("cjk".to_owned());
            break;
        }
    }

    // Noto Emoji 作为 fallback（放在最后，找不到字形时用它）
    fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .unwrap()
        .push("noto_emoji".to_owned());
    fonts
        .families
        .get_mut(&egui::FontFamily::Monospace)
        .unwrap()
        .push("noto_emoji".to_owned());

    ctx.set_fonts(fonts);
}
fn parse_hotkey(s: &str) -> Option<HotKey> {
    let parts: Vec<&str> = s.split('+').collect();
    if parts.len() < 2 {
        return None;
    }
    let key_str = parts.last()?;
    let code = match key_str.to_lowercase().as_str() {
        "a" => Code::KeyA,
        "b" => Code::KeyB,
        "c" => Code::KeyC,
        "d" => Code::KeyD,
        "e" => Code::KeyE,
        "f" => Code::KeyF,
        "g" => Code::KeyG,
        "h" => Code::KeyH,
        "i" => Code::KeyI,
        "j" => Code::KeyJ,
        "k" => Code::KeyK,
        "l" => Code::KeyL,
        "m" => Code::KeyM,
        "n" => Code::KeyN,
        "o" => Code::KeyO,
        "p" => Code::KeyP,
        "q" => Code::KeyQ,
        "r" => Code::KeyR,
        "s" => Code::KeyS,
        "t" => Code::KeyT,
        "u" => Code::KeyU,
        "v" => Code::KeyV,
        "w" => Code::KeyW,
        "x" => Code::KeyX,
        "y" => Code::KeyY,
        "z" => Code::KeyZ,
        "f1" => Code::F1,
        "f2" => Code::F2,
        "f3" => Code::F3,
        "f4" => Code::F4,
        "f5" => Code::F5,
        "f6" => Code::F6,
        _ => return None,
    };
    let mut mods = Modifiers::empty();
    for part in &parts[..parts.len() - 1] {
        match part.to_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" | "option" => mods |= Modifiers::ALT,
            "super" | "meta" | "cmd" | "command" => mods |= Modifiers::SUPER,
            _ => return None,
        }
    }
    Some(HotKey::new(Some(mods), code))
}

// macOS 菜单栏图标推荐 22x22，这里统一使用该尺寸构建 RGBA 托盘图标。
const TRAY_ICON_SIZE: u32 = 22;

fn build_tray_icon_rgba() -> (Vec<u8>, u32, u32) {
    let (icon_w, icon_h) = (TRAY_ICON_SIZE, TRAY_ICON_SIZE);
    let mut icon_rgba = vec![0u8; (icon_w * icon_h * 4) as usize];

    // 使用更适合菜单栏的极简上传 glyph：
    // 上方是向上的箭头，下方是打开的托盘，缩小后比剪贴板细节更清晰。
    const MASK: [&str; TRAY_ICON_SIZE as usize] = [
        "......................",
        "......................",
        "..........##..........",
        ".........####.........",
        "........##..##........",
        ".......##....##.......",
        "..........##..........",
        "..........##..........",
        "..........##..........",
        ".....##...##...##.....",
        "....###...##...###....",
        "....##..........##....",
        "....##..........##....",
        "....##..........##....",
        "....##..........##....",
        "....##..........##....",
        "....##..........##....",
        "....##############....",
        ".....############.....",
        "......................",
        "......................",
        "......................",
    ];

    for (y, row) in MASK.iter().enumerate() {
        debug_assert_eq!(row.len(), icon_w as usize);
        for (x, ch) in row.bytes().enumerate() {
            let alpha = match ch {
                b'#' => 255,
                _ => 0,
            };
            if alpha == 0 {
                continue;
            }
            let idx = ((y as u32 * icon_w + x as u32) * 4) as usize;
            icon_rgba[idx] = 255;
            icon_rgba[idx + 1] = 255;
            icon_rgba[idx + 2] = 255;
            icon_rgba[idx + 3] = alpha;
        }
    }

    (icon_rgba, icon_w, icon_h)
}

fn create_tray_icon(tray_menu: Menu) -> Option<TrayIcon> {
    let (icon_rgba, icon_w, icon_h) = build_tray_icon_rgba();
    let icon = match TrayIconImg::from_rgba(icon_rgba, icon_w, icon_h) {
        Ok(icon) => icon,
        Err(err) => {
            eprintln!(
                "托盘图标 RGBA 数据创建失败 ({}x{}): {}",
                icon_w, icon_h, err
            );
            return None;
        }
    };

    match TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_icon(icon)
        .with_icon_as_template(cfg!(target_os = "macos"))
        .with_tooltip("剪贴板上传工具")
        .build()
    {
        Ok(icon) => Some(icon),
        Err(err) => {
            eprintln!("TrayIcon 创建失败: {}", err);
            None
        }
    }
}
struct Tray {
    _icon: TrayIcon,
    status: MenuItem,
    watch: CheckMenuItem,
    upload: MenuItem,
    recent: Submenu,
    links: Vec<String>,
}
impl Tray {
    fn new() -> Option<Self> {
        let m = Menu::new();
        let status = MenuItem::new("剪贴板上传助手", false, None);
        let upload = MenuItem::with_id("upload", "上传剪贴板", true, None);
        let watch = CheckMenuItem::with_id("watch", "自动监听所有图片", true, false, None);
        let pause = Submenu::new("暂停监听", true);
        for (id, label) in [
            ("5", "5 分钟"),
            ("15", "15 分钟"),
            ("60", "1 小时"),
            ("pause", "直到手动恢复"),
            ("resume", "立即恢复"),
        ] {
            pause
                .append(&MenuItem::with_id(id, label, true, None))
                .ok()?;
        }
        let recent = Submenu::new("最近上传", true);
        recent
            .append(&MenuItem::new("暂无记录", false, None))
            .ok()?;
        m.append(&status).ok()?;
        m.append(&PredefinedMenuItem::separator()).ok()?;
        m.append(&upload).ok()?;
        m.append(&watch).ok()?;
        m.append(&pause).ok()?;
        m.append(&recent).ok()?;
        for (id, label) in [
            ("url", "复制最近链接"),
            ("md", "复制最近 Markdown"),
            ("history", "查看历史"),
            ("settings", "设置"),
            ("show", "显示窗口"),
            ("quit", "退出"),
        ] {
            m.append(&MenuItem::with_id(id, label, true, None)).ok()?;
        }
        Some(Self {
            _icon: create_tray_icon(m)?,
            watch,
            status,
            upload,
            recent,
            links: vec![],
        })
    }
    fn sync(&mut self, label: &str, on: bool, valid: bool, links: Vec<String>) {
        if self.watch.is_checked() != on {
            self.watch.set_checked(on);
        }
        self.watch.set_enabled(valid);
        self.upload.set_enabled(valid);
        if self.status.text() != label {
            self.status.set_text(label);
        }
        if self.links == links {
            return;
        }
        self.links = links;
        while self.recent.remove_at(0).is_some() {}
        if self.links.is_empty() {
            let _ = self.recent.append(&MenuItem::new("暂无记录", false, None));
        }
        for (i, url) in self.links.iter().enumerate() {
            let _ = self.recent.append(&MenuItem::with_id(
                format!("link{i}"),
                short(url),
                true,
                None,
            ));
        }
    }
}
fn short(url: &str) -> String {
    if url.chars().count() > 50 {
        format!("{}…", url.chars().take(47).collect::<String>())
    } else {
        url.to_owned()
    }
}
fn events(ctx: &egui::Context) -> Receiver<String> {
    let (tx, rx) = unbounded();
    let menu = ctx.clone();
    let clicks = tx.clone();
    thread::spawn(move || {
        while let Ok(e) = MenuEvent::receiver().recv() {
            if clicks.send(e.id.0).is_err() {
                break;
            }
            menu.request_repaint();
        }
    });
    let hot = ctx.clone();
    thread::spawn(move || {
        while let Ok(e) = GlobalHotKeyEvent::receiver().recv() {
            if e.state == HotKeyState::Pressed {
                if tx.send("upload".into()).is_err() {
                    break;
                }
                hot.request_repaint();
            }
        }
    });
    rx
}
fn main() {
    #[cfg(target_os = "macos")]
    let _instance_guard = {
        if std::env::args().any(|arg| arg == "--macos-smoke-test") {
            assert!(macos::is_bundle(), "Expected an installed app bundle");
            assert!(
                macos::login_status() >= 0,
                "Login service must be queryable"
            );
            if std::env::var("MACOS_TEST_LOGIN_ITEM").as_deref() == Ok("1") {
                assert!(
                    matches!(macos::login_status(), 0 | 3),
                    "Test requires an unregistered login item"
                );
                let registration = macos::set_login(true);
                let state = macos::login_status();
                // Always attempt cleanup before asserting, including a partial registration.
                let cleanup = macos::set_login(false);
                registration.expect("Registering the signed app as a login item failed");
                cleanup.expect("Removing the test login item failed");
                assert!(
                    state == 1 || state == 2,
                    "Unexpected registered status: {state}"
                );
                assert!(
                    matches!(macos::login_status(), 0 | 3),
                    "Login item cleanup failed"
                );
            }
            println!("macOS bundle and login service smoke test passed");
            return;
        }
        let result = data_dir()
            .ok_or_else(|| anyhow::anyhow!("无法确定应用数据目录"))
            .and_then(macos::acquire_instance);
        match result {
            Ok(Some(guard)) => guard,
            Ok(None) => return,
            Err(error) => {
                macos::show_error(&error.to_string());
                return;
            }
        }
    };
    #[cfg(target_os = "macos")]
    {
        macos::install_events();
    }
    let mut notice = String::new();
    let cfg = Arc::new(config::load().unwrap_or_else(|e| {
        notice = format!("配置未加载 · {e}，原文件保留");
        config::Config::default()
    }));
    #[cfg(target_os = "macos")]
    if let Err(error) = macos::init_logging(&cfg.logging) {
        eprintln!("无法初始化日志：{error}");
    }
    let level = cfg
        .logging
        .level
        .parse::<tracing::level_filters::LevelFilter>()
        .unwrap_or(tracing::level_filters::LevelFilter::INFO);
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_max_level(level)
        .try_init();
    let _hotkey = if let Some(key) = parse_hotkey(&cfg.hotkey) {
        match GlobalHotKeyManager::new()
            .ok()
            .filter(|m| m.register(key).is_ok())
        {
            Some(manager) => Some(manager),
            None => {
                notice = "快捷键注册失败，请检查快捷键冲突".into();
                None
            }
        }
    } else {
        None
    };
    let tray = Tray::new();
    let has_tray = tray.is_some();
    #[cfg(target_os = "macos")]
    if !has_tray {
        macos::use_regular_policy();
    }
    #[cfg(target_os = "macos")]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_visible(!has_tray || !macos::is_bundle())
            .with_active(false)
            .with_inner_size([1140.0, 800.0])
            .with_min_inner_size([720.0, 620.0])
            .with_title("剪贴板上传工具"),
        ..Default::default()
    };
    #[cfg(not(target_os = "macos"))]
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1140.0, 800.0])
            .with_min_inner_size([720.0, 620.0])
            .with_title("剪贴板上传工具"),
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if has_tray {
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activation_policy(ActivationPolicy::Accessory);
            builder.with_activate_ignoring_other_apps(false);
        }));
    }

    if let Err(e) = eframe::run_native(
        "剪贴板上传工具",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            #[cfg(target_os = "macos")]
            {
                if has_tray && macos::is_bundle() {
                    macos::prepare_window();
                }
                macos::attach_context(ctx);
            }
            setup_fonts(ctx);
            Ok(Box::new(ui::App::new(ctx, cfg, tray, notice)))
        }),
    ) {
        eprintln!("启动失败: {e}");
        #[cfg(target_os = "macos")]
        macos::show_error(&format!("启动失败：{e}"));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests;
