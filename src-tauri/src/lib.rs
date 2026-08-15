mod config;
mod detect;
mod probe;

use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;

use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// `CREATE_NO_WINDOW`：控制台子进程（cmd）不创建可见窗口，后台运行。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static SPAWNED_PID: Mutex<Option<u32>> = Mutex::new(None);
static NAV_TARGET: Mutex<String> = Mutex::new(String::new());
static STATUS_TEXT: Mutex<String> = Mutex::new(String::new());

/// 服务器状态（托盘只读状态条的文案来源）。
#[derive(Debug, Clone, PartialEq)]
enum ServerStatus {
    Stopped,
    Starting,
    Running { host: String, port: u16 },
}

fn status_text(state: &ServerStatus) -> String {
    match state {
        ServerStatus::Stopped => "DSH 服务器未运行".to_string(),
        ServerStatus::Starting => "正在启动 DSH 服务器…".to_string(),
        ServerStatus::Running { host, port } => {
            format!("DSH 服务器 {host}:{port} · 正在运行")
        }
    }
}

const STATUS_EVENT: &str = "dsh-status";
const SPLASH_LABEL: &str = "splash";
const MAIN_LABEL: &str = "main";
const SETTINGS_LABEL: &str = "settings";
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// 导航白名单：放行 `tauri://` 本地页（macOS/Linux）与 `http(s)://tauri.localhost`
/// （Windows 上 Tauri 提供内嵌资源的 wry 变体 URL），以及目标 scheme+host:port
/// （阻止导航到其他源）。仅测试使用（生产窗口走 [`allow_navigation_current`] 读静态目标）。
#[cfg(test)]
fn allow_navigation(target: &str) -> impl Fn(&tauri::Url) -> bool + Clone + 'static {
    let target_url = tauri::Url::parse(target).ok();
    move |url: &tauri::Url| {
        if url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost") {
            return true;
        }
        match (&target_url, url.host_str(), url.port_or_known_default()) {
            (Some(t), Some(h), Some(p)) => {
                url.scheme() == t.scheme()
                    && h.eq_ignore_ascii_case(t.host_str().unwrap_or(""))
                    && p == t.port_or_known_default().unwrap_or(80)
            }
            _ => false,
        }
    }
}

/// 更新导航白名单目标（设置窗口保存新 url 后调用）。
fn update_nav_target(target: &str) {
    *NAV_TARGET.lock().unwrap() = target.to_string();
}

/// 生产用的导航白名单：放行 Tauri 内嵌资源协议（`tauri://` 与 Windows 的
/// `http(s)://tauri.localhost`）及从 NAV_TARGET 读取的当前目标（设置改 url 后无需重建窗口）。
fn allow_navigation_current() -> impl Fn(&tauri::Url) -> bool + Clone + 'static {
    move |url: &tauri::Url| {
        if url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost") {
            return true;
        }
        let target = NAV_TARGET.lock().unwrap().clone();
        let target_url = tauri::Url::parse(&target).ok();
        match (&target_url, url.host_str(), url.port_or_known_default()) {
            (Some(t), Some(h), Some(p)) => {
                url.scheme() == t.scheme()
                    && h.eq_ignore_ascii_case(t.host_str().unwrap_or(""))
                    && p == t.port_or_known_default().unwrap_or(80)
            }
            _ => false,
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let cfg = config::load();
            update_nav_target(&cfg.url);
            let nav = allow_navigation_current();
            let _splash = tauri::WebviewWindowBuilder::new(
                app,
                SPLASH_LABEL,
                tauri::WebviewUrl::App("splash.html".into()),
            )
            .title("DSH Desktop")
            .inner_size(420.0, 280.0)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .center()
            .on_navigation(nav.clone())
            .build()?;
            let _main = tauri::WebviewWindowBuilder::new(
                app,
                MAIN_LABEL,
                tauri::WebviewUrl::App("main.html".into()),
            )
            .title("DSH Desktop")
            .inner_size(1280.0, 800.0)
            .visible(false)
            .on_navigation(nav)
            .build()?;
            let handle = app.handle().clone();
            // —— 系统托盘：状态条（只读）/ 打开设置 / 退出 ——
            *STATUS_TEXT.lock().unwrap() = status_text(&ServerStatus::Stopped);
            let menu = tray_menu(app.handle())?;
            let _tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("app icon missing"))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "settings" => open_settings(app),
                    "quit" => {
                        kill_spawned(false);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        open_settings(tray.app_handle());
                    }
                })
                .build(app)?;

            // —— 设置窗口（初始隐藏，托盘打开；nav 已被 main move，重新生成一个读同一静态目标） ——
            let _settings_win = tauri::WebviewWindowBuilder::new(
                app,
                SETTINGS_LABEL,
                tauri::WebviewUrl::App("settings.html".into()),
            )
            .title("DSH Desktop 设置")
            .inner_size(560.0, 420.0)
            .visible(false)
            .on_navigation(allow_navigation_current())
            .build()?;
            std::thread::spawn(move || bootstrap(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            pick_harness_folder,
            close_settings
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { .. } = event {
                if window.label() == SPLASH_LABEL || window.label() == MAIN_LABEL {
                    // 关闭任一窗口 = 退出应用并清理派生的服务器进程树。
                    kill_spawned(false);
                    window.app_handle().exit(0);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app_handle, event| {
            if matches!(event, RunEvent::Exit) {
                kill_spawned(false);
            }
        });
}

#[derive(serde::Serialize, Clone)]
struct StatusPayload {
    kind: &'static str,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

fn emit(app: &AppHandle, kind: &'static str, text: String, detail: Option<String>) {
    let _ = app.emit_to(
        SPLASH_LABEL,
        STATUS_EVENT,
        StatusPayload {
            kind,
            text,
            detail,
        },
    );
}

fn emit_status(app: &AppHandle, text: &str) {
    emit(app, "status", text.to_string(), None);
}

fn emit_error(app: &AppHandle, text: &str, detail: Option<String>) {
    emit(app, "error", text.to_string(), detail);
}

/// 托盘菜单：只读状态条 + 打开设置 + 退出。状态条文字读静态 [`STATUS_TEXT`]，
/// 由 [`set_server_status`] 更新后经 `tray.set_menu` 整体重建（事件仍由托盘处理器路由）。
fn tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let status = MenuItem::with_id(
        app,
        "status",
        STATUS_TEXT.lock().unwrap().clone(),
        false,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, "settings", "打开设置", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    MenuBuilder::new(app)
        .item(&status)
        .separator()
        .item(&settings)
        .separator()
        .item(&quit)
        .build()
}

/// 更新托盘状态条：写文案并重建菜单。
fn set_server_status(app: &AppHandle, state: &ServerStatus) {
    *STATUS_TEXT.lock().unwrap() = status_text(state);
    if let Some(tray) = app.tray_by_id("main") {
        if let Ok(menu) = tray_menu(app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

fn bootstrap(app: AppHandle) {
    let mut cfg = config::load();
    let Some((host, port)) = probe::parse_http_url(&cfg.url) else {
        fail(&app, &format!("配置中的 url 无法解析: {}", cfg.url), None);
        return;
    };
    if probe::is_ready(&cfg.url) {
        set_server_status(&app, &ServerStatus::Running { host, port });
        emit_status(&app, "检测到运行中的 DSH 服务器，正在打开…");
        open_main(&app, &cfg.url);
        return;
    }
    // —— 检测链：确定 harness 目录（仅首次/配置失效时执行）——
    let harness = match resolve_harness(&app, &cfg) {
        Some(h) => h,
        None => {
            // 用户取消选择：不退出，提示可从托盘设置重试
            emit_error(
                &app,
                "未选择 Harness 位置",
                Some("可从系统托盘“打开设置”重新配置。".to_string()),
            );
            return;
        }
    };
    cfg.cwd = harness.to_string_lossy().into_owned();
    if let Err(msg) = detect::validate_environment(&harness) {
        fail(&app, &msg, None);
        return;
    }
    if let Err(e) = cfg.save() {
        emit_status(&app, &format!("警告：配置写入失败（{e}），本次仍继续"));
    }
    emit_status(&app, &format!("使用 Harness：{}", harness.display()));
    emit_status(&app, "正在启动 DSH 服务器…");
    set_server_status(&app, &ServerStatus::Starting);
    // —— 以下为原有流程（spawn_server 使用更新后的 cfg.cwd）——
    let log_path = config::config_dir().join("server.log");
    let pid = match spawn_server(&cfg, &log_path) {
        Ok(pid) => pid,
        Err(e) => {
            let detail = probe::read_log_tail(&log_path, 20);
            fail(&app, &format!("启动服务器失败: {e}"), Some(detail));
            return;
        }
    };
    let ready = wait_until(
        || probe::is_ready(&cfg.url) && probe::log_has_ready_line(&log_path),
        Duration::from_millis(cfg.ready_timeout_ms),
        POLL_INTERVAL,
    );
    if ready {
        set_server_status(&app, &ServerStatus::Running { host, port });
        emit_status(&app, "服务器就绪，正在打开窗口…");
        open_main(&app, &cfg.url);
    } else {
        let detail = probe::read_log_tail(&log_path, 20);
        // 所有权守卫：若 SPAWNED_PID 已被设置窗口保存操作接管（换成了别的 pid），
        // 不 kill、不退出——那是新服务器的归属，bootstrap 只清理自己派生的进程。
        let owned = SPAWNED_PID.lock().unwrap();
        if *owned == Some(pid) {
            drop(owned);
            kill_spawned(false);
            fail(
                &app,
                &format!("等待服务器就绪超时（{} ms）。", cfg.ready_timeout_ms),
                Some(detail),
            );
        } else {
            drop(owned);
            emit_error(
                &app,
                "服务器启动被新的配置保存中断",
                Some(detail),
            );
        }
    }
}

/// 仅依据 config 的 cwd 判断是否可直接采用；无效返回 None（由调用方走扫描/对话框）。
fn resolved_from_config(cfg: &config::Config) -> Option<std::path::PathBuf> {
    if cfg.cwd.is_empty() {
        return None;
    }
    let p = std::path::PathBuf::from(&cfg.cwd);
    detect::is_harness_dir(&p).then_some(p)
}

/// 检测链：config 已存路径 → 浅层扫描 → PATH 解析；单候选直接采用，
/// 多/零候选弹原生目录选择框（bootstrap 在后台线程，可用阻塞版本）。
fn resolve_harness(app: &AppHandle, cfg: &config::Config) -> Option<std::path::PathBuf> {
    if let Some(p) = resolved_from_config(cfg) {
        return Some(p);
    }
    let mut candidates = detect::scan_candidates();
    if let Ok(path_env) = std::env::var("PATH") {
        if let Some(p) = detect::resolve_from_path(&path_env) {
            if !candidates.contains(&p) {
                candidates.push(p);
            }
        }
    }
    let default = detect::home_dir();
    match detect::choose_harness_dir(&candidates, default) {
        detect::HarnessChoice::Use(p) => Some(p),
        detect::HarnessChoice::AskFolder(d) => pick_folder(app, &d),
    }
}

fn pick_folder(app: &AppHandle, default: &std::path::Path) -> Option<std::path::PathBuf> {
    emit_status(app, "正在检测 DSH Harness 位置，请选择…");
    let picked = app
        .dialog()
        .file()
        .set_directory(default)
        .blocking_pick_folder()?;
    let path = picked.into_path().ok()?;
    if !detect::is_harness_dir(&path) {
        emit_error(
            app,
            "所选目录不是 DSH Harness 仓库",
            Some(path.display().to_string()),
        );
        return None;
    }
    Some(path)
}

fn fail(app: &AppHandle, text: &str, detail: Option<String>) {
    emit_error(app, text, detail.clone());
    let message = match &detail {
        Some(d) => format!("{text}\n{d}"),
        None => text.to_string(),
    };
    let handle = app.clone();
    app.dialog()
        .message(message)
        .title("DSH Desktop 启动失败")
        .kind(MessageDialogKind::Error)
        .show(move |_| handle.exit(1));
}

fn open_main(app: &AppHandle, url: &str) {
    if let Some(main) = app.get_webview_window(MAIN_LABEL) {
        if let Ok(parsed) = url.parse::<tauri::Url>() {
            let _ = main.navigate(parsed);
        }
        let _ = main.show();
        let _ = main.set_focus();
    }
    if let Some(splash) = app.get_webview_window(SPLASH_LABEL) {
        let _ = splash.hide();
    }
}

fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    // 窗口已被关闭销毁 → 按需重建
    let _ = tauri::WebviewWindowBuilder::new(
        app,
        SETTINGS_LABEL,
        tauri::WebviewUrl::App("settings.html".into()),
    )
    .title("DSH Desktop 设置")
    .inner_size(560.0, 420.0)
    .on_navigation(allow_navigation_current())
    .build();
}

#[tauri::command]
fn get_config() -> config::Config {
    config::load()
}

#[tauri::command]
fn pick_harness_folder(
    app: AppHandle,
    default: Option<String>,
) -> Result<String, String> {
    let d = default
        .map(std::path::PathBuf::from)
        .unwrap_or_else(detect::home_dir);
    let picked = app
        .dialog()
        .file()
        .set_directory(&d)
        .blocking_pick_folder()
        .ok_or_else(|| "已取消选择".to_string())?;
    let path = picked.into_path().map_err(|e| e.to_string())?;
    if !detect::is_harness_dir(&path) {
        return Err(format!("所选目录不是 DSH Harness 仓库: {}", path.display()));
    }
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
fn close_settings(app: AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = w.close();
    }
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    url: String,
    start_command: Vec<String>,
    cwd: String,
) -> Result<String, String> {
    let mut cfg = config::load();
    cfg.url = url;
    cfg.start_command = start_command;
    cfg.cwd = cwd;
    let (host, port) = probe::parse_http_url(&cfg.url)
        .ok_or_else(|| format!("url 无法解析: {}", cfg.url))?;
    cfg.save().map_err(|e| format!("保存配置失败: {e}"))?;
    // 新 url 立即生效于导航白名单（主窗口无需重建）
    update_nav_target(&cfg.url);
    // 自启服务器 → 重启；外部服务器 → 仅保存
    if SPAWNED_PID.lock().unwrap().is_some() {
        kill_spawned(true);
        set_server_status(&app, &ServerStatus::Stopped);
        let log_path = config::config_dir().join("server.log");
        spawn_server(&cfg, &log_path).map_err(|e| format!("启动服务器失败: {e}"))?;
        set_server_status(&app, &ServerStatus::Starting);
        let ready = wait_until(
            || probe::is_ready(&cfg.url),
            Duration::from_millis(cfg.ready_timeout_ms),
            POLL_INTERVAL,
        );
        if ready {
            set_server_status(&app, &ServerStatus::Running { host, port });
            open_main(&app, &cfg.url);
            Ok("已保存并重启服务器".to_string())
        } else {
            let detail = probe::read_log_tail(&log_path, 20);
            kill_spawned(true);
            Err(format!("服务器未就绪：{}", detail.trim()))
        }
    } else {
        Ok("已保存；当前为外部服务器，下次启动生效".to_string())
    }
}

fn spawn_server(cfg: &config::Config, log_path: &std::path::Path) -> std::io::Result<u32> {
    let log = std::fs::File::create(log_path)?;
    // Windows：经 `cmd /C` 执行 argv（兼容 pnpm 等 .cmd/.bat shim），控制台子系统
    // 进程默认会新建可见控制台窗口，用 CREATE_NO_WINDOW 隐藏，后台运行。
    #[cfg(windows)]
    let mut cmd = {
        let mut cmd = std::process::Command::new("cmd");
        cmd.arg("/C");
        for arg in &cfg.start_command {
            cmd.arg(arg);
        }
        if !cfg.cwd.is_empty() {
            cmd.current_dir(&cfg.cwd);
        }
        cmd.stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log));
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    };
    // Unix（macOS/Linux）：直接 exec argv[0] + 其余参数。corepack/npm 安装的 pnpm
    // 是 shebang 脚本，内核可原生 exec，无需包一层 `sh -c`。`process_group(0)` 把
    // 子进程放入新进程组（pid == pgid），后续 `kill -<pid>` 可杀整个服务器进程树。
    #[cfg(unix)]
    let mut cmd = {
        let first = cfg.start_command.first().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "start_command 为空，无法启动服务器",
            )
        })?;
        let mut cmd = std::process::Command::new(first);
        for arg in cfg.start_command.iter().skip(1) {
            cmd.arg(arg);
        }
        if !cfg.cwd.is_empty() {
            cmd.current_dir(&cfg.cwd);
        }
        cmd.stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log));
        cmd.process_group(0);
        cmd
    };
    let child = cmd.spawn()?;
    let pid = child.id();
    *SPAWNED_PID.lock().unwrap() = Some(pid);
    Ok(pid)
}

/// 结束自己派生的进程树。`wait` 为 true 时同步等待清理完成（保存配置后重启前
/// 必须，否则新服务器会与旧端口冲突）；false 时仅发起（退出路径，不阻塞 UI 线程）。
/// Windows 用 `taskkill /T /F`；macOS/Linux 用 `kill -TERM -<pid>` 杀进程组，
/// `wait` 时宽限 500ms 后补 `SIGKILL` 确保端口释放。
fn kill_spawned(wait: bool) {
    let pid = SPAWNED_PID.lock().unwrap().take();
    if let Some(pid) = pid {
        #[cfg(windows)]
        {
            let mut cmd = std::process::Command::new("taskkill");
            cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
            if wait {
                let _ = cmd.output();
            } else {
                let _ = cmd.spawn();
            }
        }
        #[cfg(unix)]
        {
            // 负 PID 指向整个进程组（spawn 时 process_group(0)，pid == pgid）。
            let term = std::process::Command::new("kill")
                .args(["-TERM", &format!("-{pid}")])
                .spawn();
            if wait {
                // 保存配置后重启前必须等旧服务器退出，否则端口冲突。
                let _ = term.and_then(|mut c| c.wait());
                // 宽限 500ms 仍未退出 → 强杀，确保端口及时释放。
                std::thread::sleep(Duration::from_millis(500));
                let _ = std::process::Command::new("kill")
                    .args(["-KILL", &format!("-{pid}")])
                    .output();
            }
        }
    }
}

fn wait_until<F: FnMut() -> bool>(mut ready: F, timeout: Duration, interval: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if ready() {
            return true;
        }
        std::thread::sleep(interval);
    }
    ready()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn wait_until_returns_when_ready() {
        let mut count = 0;
        let ok = wait_until(
            || {
                count += 1;
                count >= 3
            },
            Duration::from_secs(5),
            Duration::from_millis(10),
        );
        assert!(ok);
    }

    #[test]
    fn wait_until_times_out() {
        let ok = wait_until(|| false, Duration::from_millis(60), Duration::from_millis(20));
        assert!(!ok);
    }

    fn is_allowed(target: &str, url: &str) -> bool {
        allow_navigation(target)(&tauri::Url::parse(url).unwrap())
    }

    #[test]
    fn allow_navigation_allows_tauri_scheme_local_pages() {
        assert!(is_allowed(
            "http://127.0.0.1:3080",
            "tauri://localhost/splash.html"
        ));
    }

    #[test]
    fn allow_navigation_allows_windows_asset_protocol() {
        // Windows 上 Tauri 用 http(s)://tauri.localhost 提供内嵌资源，
        // 必须放行，否则启动页/设置页初始导航被中止（ERR_ABORTED → about:blank）。
        assert!(is_allowed(
            "http://127.0.0.1:3080",
            "http://tauri.localhost/splash.html"
        ));
        assert!(is_allowed(
            "http://127.0.0.1:3080",
            "https://tauri.localhost/settings.html"
        ));
    }

    #[test]
    fn allow_navigation_allows_exact_scheme_host_port_match() {
        assert!(is_allowed("http://127.0.0.1:3080", "http://127.0.0.1:3080/"));
    }

    #[test]
    fn allow_navigation_blocks_different_port() {
        assert!(!is_allowed("http://127.0.0.1:3080", "http://127.0.0.1:3099/"));
    }

    #[test]
    fn allow_navigation_blocks_different_host() {
        // 主机按字符串（忽略大小写）比较，不做别名解析：localhost ≠ 127.0.0.1。
        assert!(!is_allowed("http://127.0.0.1:3080", "http://localhost:3080/"));
    }

    #[test]
    fn allow_navigation_blocks_different_scheme() {
        assert!(!is_allowed("http://127.0.0.1:3080", "https://127.0.0.1:3080/"));
    }

    #[test]
    fn allow_navigation_blocks_non_http_scheme() {
        assert!(!is_allowed("http://127.0.0.1:3080", "ftp://127.0.0.1:3080/"));
    }

    #[test]
    fn allow_navigation_matches_explicit_default_port() {
        // 目标未写端口时按默认 80 处理，与显式 :80 等价。
        assert!(is_allowed("http://127.0.0.1", "http://127.0.0.1:80/"));
    }

    #[test]
    fn allow_navigation_compares_host_case_insensitively() {
        assert!(is_allowed("http://LOCALHOST:3080", "http://localhost:3080/"));
    }

    #[test]
    fn harness_resolution_uses_config_cwd_when_valid() {
        let root = std::env::temp_dir().join(format!("dsh-lib-valid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("apps/cli")).unwrap();
        std::fs::create_dir_all(root.join("packages")).unwrap();
        std::fs::write(root.join("pnpm-workspace.yaml"), "x").unwrap();
        let cfg = config::Config {
            cwd: root.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let got = resolved_from_config(&cfg);
        assert_eq!(got, Some(root.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn harness_resolution_returns_none_when_config_cwd_invalid() {
        let root = std::env::temp_dir().join(format!("dsh-lib-invalid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap(); // 存在但不是 harness
        let cfg = config::Config {
            cwd: root.to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert_eq!(resolved_from_config(&cfg), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn harness_resolution_returns_none_when_cwd_empty() {
        let cfg = config::Config::default();
        assert_eq!(resolved_from_config(&cfg), None);
    }

    #[test]
    fn status_text_reports_stopped() {
        assert_eq!(status_text(&ServerStatus::Stopped), "DSH 服务器未运行");
    }

    #[test]
    fn status_text_reports_starting() {
        assert_eq!(status_text(&ServerStatus::Starting), "正在启动 DSH 服务器…");
    }

    #[test]
    fn status_text_reports_running_with_host_port() {
        assert_eq!(
            status_text(&ServerStatus::Running {
                host: "127.0.0.1".to_string(),
                port: 3080
            }),
            "DSH 服务器 127.0.0.1:3080 · 正在运行"
        );
    }
}
