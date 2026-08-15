# DSH Desktop 实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 `D:\dsh-desktop` 构建一个 Tauri v2 桌面壳，用原生窗口 + 开屏动画承载 DSH Web GUI，并自动托管 `dsh web` 服务器生命周期。

**Architecture:** Tauri v2（Rust）双窗口：无边框开屏窗口（420×280，常驻顶部）显示 CSS 动画；隐藏的主窗口（1280×800）就绪后 `navigate()` 到 DSH 地址再显示。Rust 后台线程读取 `config.json` → 探测目标地址 → 未就绪则在配置目录派生 `cmd /C pnpm dsh web` → 500ms 轮询 → 就绪后开主窗关开屏；退出时 `taskkill /T /F` 清理自己派生的进程树（外部服务绝不动）。

**Tech Stack:** Tauri v2（Rust 2021 edition，`tauri`、`tauri-plugin-dialog`、`serde`）、纯静态 HTML/CSS/JS 前端（无打包器，`withGlobalTauri: true`）、pnpm + `@tauri-apps/cli` 驱动 `tauri dev/build`。

## Global Constraints

- 项目根目录 `D:\dsh-desktop`；前端静态目录 `ui/`；Rust crate 在 `src-tauri/`；crate lib 名 `dsh_desktop_lib`。
- 目标平台仅 Windows；WebView2 由系统提供。
- `config.json` JSON 键为 camelCase（serde `rename_all = "camelCase"`）：`url` / `startCommand` / `cwd` / `readyTimeoutMs`。
- 默认值：`url=http://127.0.0.1:3080`、`startCommand=["pnpm","dsh","web"]`、`cwd="D:\\deepseek-harness"`、`readyTimeoutMs=60000`。
- 配置目录：exe 所在目录（可写时），否则 `%APPDATA%\dsh-desktop`。
- 事件名 `dsh-status`，payload `{ kind: "status"|"error", text: string, detail?: string }`。
- 只允许结束**自己派生**的进程树（`SPAWNED_PID` 记录）；外部服务保持原样。
- 窗口：splash 420×280 无边框 alwaysOnTop center 不可缩放；main 1280×800 初始 `visible:false`。双窗口在 Rust `setup` 中用 `WebviewWindowBuilder` 创建（`on_navigation` 只能挂 Builder，故 `tauri.conf.json` 无 windows）。
- 导航限制：每个窗口挂 `on_navigation`，只放行 `tauri://` 本地页与配置目标地址的 host:port；其余导航一律阻止。
- 构建：`pnpm tauri build --no-bundle` → `src-tauri\target\release\dsh-desktop.exe`。
- 首次 cargo 编译需下载约 450 个 crate（数分钟），属正常现象。

---

### Task 1: 项目引导与图标

**Files:**
- Create: `D:\dsh-desktop\package.json`
- Create: `D:\dsh-desktop\.gitignore`
- Create: `D:\dsh-desktop\app-icon.png`（PowerShell 生成）
- Generated: `D:\dsh-desktop\src-tauri\icons\*`（`pnpm tauri icon` 产物）

**Interfaces:**
- Produces: `pnpm tauri ...` 可用（`@tauri-apps/cli` 作为 devDependency）；`src-tauri/icons/` 含 `32x32.png`、`128x128.png`、`128x128@2x.png`、`icon.icns`、`icon.ico`（Task 2 编译必需，tauri-build 在 Windows 上内嵌 `icon.ico`）。

- [ ] **Step 1: 创建 `package.json` 与 `.gitignore`**

`D:\dsh-desktop\package.json`：

```json
{
  "name": "dsh-desktop",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "scripts": {
    "tauri": "tauri"
  },
  "devDependencies": {
    "@tauri-apps/cli": "^2"
  }
}
```

`D:\dsh-desktop\.gitignore`：

```
node_modules/
src-tauri/target/
src-tauri/gen/
```

- [ ] **Step 2: 安装 CLI**

Run: `pnpm install`（工作目录 `D:\dsh-desktop`）
Expected: 成功，`node_modules/.bin/tauri` 存在。

- [ ] **Step 3: 生成图标源图（PowerShell，System.Drawing）**

Run（工作目录 `D:\dsh-desktop`）：

```powershell
Add-Type -AssemblyName System.Drawing
$size = 1024
$bmp = New-Object System.Drawing.Bitmap($size, $size)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$rect = New-Object System.Drawing.Rectangle(0, 0, $size, $size)
$bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, [System.Drawing.Color]::FromArgb(255, 45, 66, 112), [System.Drawing.Color]::FromArgb(255, 16, 185, 179), 45.0)
$g.FillRectangle($bg, $rect)
$font = New-Object System.Drawing.Font("Segoe UI", 520, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$sf = New-Object System.Drawing.StringFormat
$sf.Alignment = [System.Drawing.StringAlignment]::Center
$sf.LineAlignment = [System.Drawing.StringAlignment]::Center
$g.DrawString("D", $font, [System.Drawing.Brushes]::White, (New-Object System.Drawing.RectangleF(0, 0, $size, $size)), $sf)
$g.Dispose()
$bmp.Save("D:\dsh-desktop\app-icon.png", [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
```

Expected: `D:\dsh-desktop\app-icon.png` 生成（1024×1024，蓝青渐变底 + 白色 D）。

- [ ] **Step 4: 生成 Tauri 图标集**

Run: `pnpm tauri icon D:\dsh-desktop\app-icon.png`（工作目录 `D:\dsh-desktop`）
Expected: `src-tauri\icons\` 生成 `32x32.png`、`128x128.png`、`128x128@2x.png`、`icon.icns`、`icon.ico`、`icon.png` 等。

- [ ] **Step 5: 提交**

```bash
git add package.json .gitignore app-icon.png src-tauri/icons
git commit -m "chore: scaffold project and app icons"
```

---

### Task 2: Tauri 骨架（双窗口 + 前端占位页）

**Files:**
- Create: `D:\dsh-desktop\src-tauri\Cargo.toml`
- Create: `D:\dsh-desktop\src-tauri\build.rs`
- Create: `D:\dsh-desktop\src-tauri\tauri.conf.json`
- Create: `D:\dsh-desktop\src-tauri\capabilities\default.json`
- Create: `D:\dsh-desktop\src-tauri\src\main.rs`
- Create: `D:\dsh-desktop\src-tauri\src\lib.rs`
- Create: `D:\dsh-desktop\ui\splash.html`
- Create: `D:\dsh-desktop\ui\main.html`

**Interfaces:**
- Consumes: Task 1 的 `src-tauri/icons/`。
- Produces: 可编译运行的骨架；`lib::run()` 入口；窗口 label `splash` / `main` **在 Rust `setup` 中经 `WebviewWindowBuilder` 创建**（`tauri.conf.json` 不含 windows，因为 `on_navigation` 只能挂 Builder）；`frontendDist` 指向 `../ui`；`allow_navigation(target) -> impl Fn(&Url) -> bool`（Task 5 改为传入 `config::load()` 的 url）。Task 3–6 在其上增量修改 `lib.rs` 与 `ui/splash.html`。

- [ ] **Step 1: 写 Cargo 与 Tauri 配置**

`D:\dsh-desktop\src-tauri\Cargo.toml`：

```toml
[package]
name = "dsh-desktop"
version = "0.1.0"
description = "DSH Desktop — Tauri shell for the DSH Web GUI"
edition = "2021"

[lib]
name = "dsh_desktop_lib"

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
tauri = { version = "2", features = [] }
tauri-plugin-dialog = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

`D:\dsh-desktop\src-tauri\build.rs`：

```rust
fn main() {
    tauri_build::build()
}
```

`D:\dsh-desktop\src-tauri\tauri.conf.json`：

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "dsh-desktop",
  "version": "0.1.0",
  "identifier": "com.dsh.desktop",
  "build": {
    "frontendDist": "../ui"
  },
  "app": {
    "withGlobalTauri": true,
    "security": {
      "csp": null
    }
  },
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": [
      "icons/32x32.png",
      "icons/128x128.png",
      "icons/128x128@2x.png",
      "icons/icon.icns",
      "icons/icon.ico"
    ]
  }
}
```

`D:\dsh-desktop\src-tauri\capabilities\default.json`：

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "Default capability for both windows",
  "windows": ["splash", "main"],
  "permissions": ["core:default"]
}
```

- [ ] **Step 2: 写 Rust 入口**

窗口不在 `tauri.conf.json` 声明（`on_navigation` 只能挂在 `WebviewWindowBuilder` 上），改为在 `setup` 中用 Rust 创建双窗口，并挂导航限制：只放行 `tauri://` 本地页与配置的目标地址。

`D:\dsh-desktop\src-tauri\src\main.rs`：

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    dsh_desktop_lib::run()
}
```

`D:\dsh-desktop\src-tauri\src\lib.rs`（骨架：2 秒后演示窗口切换，Task 5 替换为真实逻辑）：

```rust
use tauri::Manager;

const SPLASH_LABEL: &str = "splash";
const MAIN_LABEL: &str = "main";

/// 导航白名单：放行 `tauri://` 本地页与目标 host:port（阻止导航到其他源）。
fn allow_navigation(target: &str) -> impl Fn(&tauri::Url) -> bool + 'static {
    let target_url = tauri::Url::parse(target).ok();
    move |url: &tauri::Url| {
        if url.scheme() == "tauri" {
            return true;
        }
        match (&target_url, url.host_str(), url.port_or_known_default()) {
            (Some(t), Some(h), Some(p)) => {
                h.eq_ignore_ascii_case(t.host_str().unwrap_or(""))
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
            let nav = allow_navigation("http://127.0.0.1:3080");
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
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                if let Some(main) = handle.get_webview_window(MAIN_LABEL) {
                    let _ = main.show();
                }
                if let Some(splash) = handle.get_webview_window(SPLASH_LABEL) {
                    let _ = splash.hide();
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app_handle, _event| {});
}
```

- [ ] **Step 3: 写前端占位页**

`D:\dsh-desktop\ui\splash.html`（骨架，Task 6 替换为完整动画）：

```html
<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>DSH Desktop</title>
<style>
  * { margin: 0; padding: 0; box-sizing: border-box; }
  html, body { height: 100%; }
  body {
    font-family: "Segoe UI", "Microsoft YaHei", system-ui, sans-serif;
    background: #0d1117; color: #e6edf3;
    display: flex; align-items: center; justify-content: center; font-size: 14px;
  }
</style>
</head>
<body>
  <div>正在启动 DSH Desktop…</div>
</body>
</html>
```

`D:\dsh-desktop\ui\main.html`：

```html
<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>DSH Desktop</title>
<style>
  * { margin: 0; padding: 0; box-sizing: border-box; }
  html, body { height: 100%; }
  body {
    font-family: "Segoe UI", "Microsoft YaHei", system-ui, sans-serif;
    background: #0d1117; color: #8b949e;
    display: flex; align-items: center; justify-content: center; font-size: 14px;
  }
  .hint { animation: blink 1.2s ease-in-out infinite; }
  @keyframes blink { 0%, 100% { opacity: 1; } 50% { opacity: 0.35; } }
</style>
</head>
<body>
  <div class="hint">正在加载 DSH…</div>
</body>
</html>
```

- [ ] **Step 4: 编译验证**

Run: `cargo check`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: 成功（首次下载依赖耗时数分钟）；无 error。

- [ ] **Step 5: dev 运行验证**

Run（后台）：`pnpm tauri dev`（工作目录 `D:\dsh-desktop`）
Expected:
- 打开无边框 420×280 开屏窗口，显示"正在启动 DSH Desktop…"；
- 约 2 秒后主窗口（1280×800，系统边框）显示"正在加载 DSH…"，开屏窗口消失；
- 关闭主窗口，终端进程退出。
验证后 `Ctrl+C` 或 job_kill 停止 dev。

- [ ] **Step 6: 提交**

```bash
git add src-tauri ui
git commit -m "feat: tauri skeleton with splash and main windows"
```

---

### Task 3: config 模块（TDD）

**Files:**
- Create: `D:\dsh-desktop\src-tauri\src\config.rs`
- Modify: `D:\dsh-desktop\src-tauri\src\lib.rs`（加 `mod config;`）

**Interfaces:**
- Consumes: 无（仅 serde/serde_json）。
- Produces: `config::Config { url: String, start_command: Vec<String>, cwd: String, ready_timeout_ms: u64 }`（JSON camelCase）；`config::config_dir() -> PathBuf`；`config::load() -> Config`。Task 5 的 `bootstrap` 消费。

- [ ] **Step 1: 写失败测试**

在 `D:\dsh-desktop\src-tauri\src\config.rs` 末尾添加（此时文件还不存在——先创建只含测试的版本，运行确认失败）：

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dsh-cfg-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_has_expected_values() {
        let cfg = Config::default();
        assert_eq!(cfg.url, "http://127.0.0.1:3080");
        assert_eq!(cfg.start_command, vec!["pnpm", "dsh", "web"]);
        assert_eq!(cfg.cwd, "D:\\deepseek-harness");
        assert_eq!(cfg.ready_timeout_ms, 60_000);
    }

    #[test]
    fn missing_file_returns_defaults_and_writes() {
        let dir = temp_dir("missing");
        let path = dir.join("config.json");
        let cfg = load_from(&path);
        assert_eq!(cfg.url, "http://127.0.0.1:3080");
        assert!(path.exists(), "config file should be written");
    }

    #[test]
    fn corrupted_file_falls_back_to_defaults() {
        let dir = temp_dir("bad");
        let path = dir.join("config.json");
        std::fs::write(&path, "not json {").unwrap();
        let cfg = load_from(&path);
        assert_eq!(cfg.url, "http://127.0.0.1:3080");
    }

    #[test]
    fn valid_file_is_parsed_with_camel_case_keys() {
        let dir = temp_dir("ok");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"url":"http://127.0.0.1:3999","startCommand":["cmd","/c","echo"],"cwd":"C:\\x","readyTimeoutMs":5000}"#,
        )
        .unwrap();
        let cfg = load_from(&path);
        assert_eq!(cfg.url, "http://127.0.0.1:3999");
        assert_eq!(cfg.start_command, vec!["cmd", "/c", "echo"]);
        assert_eq!(cfg.cwd, "C:\\x");
        assert_eq!(cfg.ready_timeout_ms, 5000);
    }
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: 编译错误（`mod config` 未声明 / 类型未定义）。

- [ ] **Step 3: 实现 config 模块**

在 `D:\dsh-desktop\src-tauri\src\lib.rs` 顶部加 `mod config;`，并创建 `D:\dsh-desktop\src-tauri\src\config.rs`：

```rust
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// DSH Web GUI 地址。
    pub url: String,
    /// 启动服务器的命令（argv 形式，经 `cmd /C` 执行）。
    pub start_command: Vec<String>,
    /// 启动命令的工作目录；空串表示不设置。
    pub cwd: String,
    /// 等待服务器就绪的超时（毫秒）。
    pub ready_timeout_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:3080".to_string(),
            start_command: vec!["pnpm".to_string(), "dsh".to_string(), "web".to_string()],
            cwd: "D:\\deepseek-harness".to_string(),
            ready_timeout_ms: 60_000,
        }
    }
}

/// 配置目录：exe 所在目录（可写时，便携模式），否则 `%APPDATA%\dsh-desktop`。
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        if is_writable(&dir) {
            return dir;
        }
    }
    let base = std::env::var("APPDATA").unwrap_or_default();
    PathBuf::from(base).join("dsh-desktop")
}

fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(".dsh-desktop-probe");
    let ok = std::fs::write(&probe, b"").is_ok();
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

/// 读取配置；缺失或损坏时回退默认值并落盘。
pub fn load() -> Config {
    load_from(&config_dir().join("config.json"))
}

fn load_from(path: &Path) -> Config {
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(cfg) = serde_json::from_str::<Config>(&text) {
            return cfg;
        }
    }
    let cfg = Config::default();
    if let Ok(text) = serde_json::to_string_pretty(&cfg) {
        let _ = std::fs::write(path, text);
    }
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dsh-cfg-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_has_expected_values() {
        let cfg = Config::default();
        assert_eq!(cfg.url, "http://127.0.0.1:3080");
        assert_eq!(cfg.start_command, vec!["pnpm", "dsh", "web"]);
        assert_eq!(cfg.cwd, "D:\\deepseek-harness");
        assert_eq!(cfg.ready_timeout_ms, 60_000);
    }

    #[test]
    fn missing_file_returns_defaults_and_writes() {
        let dir = temp_dir("missing");
        let path = dir.join("config.json");
        let cfg = load_from(&path);
        assert_eq!(cfg.url, "http://127.0.0.1:3080");
        assert!(path.exists(), "config file should be written");
    }

    #[test]
    fn corrupted_file_falls_back_to_defaults() {
        let dir = temp_dir("bad");
        let path = dir.join("config.json");
        std::fs::write(&path, "not json {").unwrap();
        let cfg = load_from(&path);
        assert_eq!(cfg.url, "http://127.0.0.1:3080");
    }

    #[test]
    fn valid_file_is_parsed_with_camel_case_keys() {
        let dir = temp_dir("ok");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"url":"http://127.0.0.1:3999","startCommand":["cmd","/c","echo"],"cwd":"C:\\x","readyTimeoutMs":5000}"#,
        )
        .unwrap();
        let cfg = load_from(&path);
        assert_eq!(cfg.url, "http://127.0.0.1:3999");
        assert_eq!(cfg.start_command, vec!["cmd", "/c", "echo"]);
        assert_eq!(cfg.cwd, "C:\\x");
        assert_eq!(cfg.ready_timeout_ms, 5000);
    }
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: `config::tests` 4 个测试全部 PASS。

- [ ] **Step 5: 提交**

```bash
git add src-tauri/src/config.rs src-tauri/src/lib.rs
git commit -m "feat: config module with defaults and file fallback"
```

---

### Task 4: probe 模块（TDD）

**Files:**
- Create: `D:\dsh-desktop\src-tauri\src\probe.rs`
- Modify: `D:\dsh-desktop\src-tauri\src\lib.rs`（加 `mod probe;`）

**Interfaces:**
- Consumes: 无（仅 std）。
- Produces: `probe::parse_http_url(&str) -> Option<(String, u16)>`；`probe::is_ready(&str) -> bool`；`probe::read_log_tail(&Path, usize) -> String`。Task 5 的 `bootstrap` 消费。

- [ ] **Step 1: 写失败测试**

创建 `D:\dsh-desktop\src-tauri\src\probe.rs`（先只含测试）：

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn parses_http_url_with_port() {
        assert_eq!(
            parse_http_url("http://127.0.0.1:3080"),
            Some(("127.0.0.1".to_string(), 3080))
        );
    }

    #[test]
    fn parses_url_without_port_to_80() {
        assert_eq!(
            parse_http_url("http://localhost"),
            Some(("localhost".to_string(), 80))
        );
    }

    #[test]
    fn rejects_malformed_urls() {
        assert_eq!(parse_http_url("ftp://x:1"), None);
        assert_eq!(parse_http_url("http://"), None);
        assert_eq!(parse_http_url("http://host:abc"), None);
        assert_eq!(parse_http_url("http://host:1/path"), None);
    }

    #[test]
    fn ready_detects_listening_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(is_ready(&format!("http://127.0.0.1:{port}")));
    }

    #[test]
    fn not_ready_when_port_closed() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        assert!(!is_ready(&format!("http://127.0.0.1:{port}")));
    }

    #[test]
    fn malformed_url_is_not_ready() {
        assert!(!is_ready("not a url"));
    }

    #[test]
    fn log_tail_reads_last_lines() {
        let path = std::env::temp_dir().join(format!("dsh-tail-{}", std::process::id()));
        std::fs::write(&path, "a\nb\nc\nd\ne\n").unwrap();
        let tail = read_log_tail(&path, 2);
        assert!(tail.contains("d\n") && tail.contains("e\n"));
        assert!(!tail.contains("a\n"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn log_tail_missing_file_is_empty() {
        let path = std::env::temp_dir().join(format!("dsh-tail-missing-{}", std::process::id()));
        assert_eq!(read_log_tail(&path, 5), "");
    }
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: 编译错误（`probe` 未声明 / 函数未定义）。

- [ ] **Step 3: 实现 probe 模块**

在 `lib.rs` 顶部加 `mod probe;`，并把实现追加到 `probe.rs` 测试上方：

```rust
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);

/// 将 `http(s)://host[:port]` 拆为 (host, port)；缺省端口为 80。
pub fn parse_http_url(url: &str) -> Option<(String, u16)> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    match rest.split_once(':') {
        Some((host, port)) if !host.is_empty() => Some((host.to_string(), port.parse().ok()?)),
        Some(_) => None,
        None if !rest.is_empty() => Some((rest.to_string(), 80)),
        None => None,
    }
}

/// 目标地址的 host:port 能否建立 TCP 连接（服务在监听即为就绪）。
pub fn is_ready(url: &str) -> bool {
    let Some((host, port)) = parse_http_url(url) else {
        return false;
    };
    let Ok(mut addrs) = (host.as_str(), port).to_socket_addrs() else {
        return false;
    };
    addrs
        .find_map(|addr| TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok())
        .is_some()
}

/// 文本文件末尾 n 行，带标题；文件不可读时返回空串。
pub fn read_log_tail(path: &Path, n: usize) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().rev().take(n).collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n--- server.log 末尾 ---\n");
    for line in lines.into_iter().rev() {
        out.push_str(line);
        out.push('\n');
    }
    out
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: `probe::tests` 8 个测试全部 PASS。

- [ ] **Step 5: 提交**

```bash
git add src-tauri/src/probe.rs src-tauri/src/lib.rs
git commit -m "feat: url parse, readiness probe and log tail"
```

---

### Task 5: 服务器生命周期与错误处理

**Files:**
- Modify: `D:\dsh-desktop\src-tauri\src\lib.rs`（完整实现 bootstrap / spawn / kill / open_main / fail）

**Interfaces:**
- Consumes: `config::{Config, config_dir, load}`、`probe::{is_ready, parse_http_url, read_log_tail}`（Task 3/4 产出）。
- Produces: 事件 `dsh-status`（payload `{kind, text, detail?}`）；`SPAWNED_PID` 静态状态；主窗口 `navigate()` + `show()`；Task 6 的开屏页消费 `dsh-status`。

- [ ] **Step 1: 写失败测试（wait_until）**

在 `lib.rs` 末尾追加（当前 `wait_until` 不存在）：

```rust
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
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: 编译错误（`wait_until` 未定义）。

- [ ] **Step 3: 完整实现 lib.rs**

将 `D:\dsh-desktop\src-tauri\src\lib.rs` 全文替换为：

```rust
mod config;
mod probe;

use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

static SPAWNED_PID: Mutex<Option<u32>> = Mutex::new(None);

const STATUS_EVENT: &str = "dsh-status";
const SPLASH_LABEL: &str = "splash";
const MAIN_LABEL: &str = "main";
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// 导航白名单：放行 `tauri://` 本地页与目标 host:port（阻止导航到其他源）。
fn allow_navigation(target: &str) -> impl Fn(&tauri::Url) -> bool + 'static {
    let target_url = tauri::Url::parse(target).ok();
    move |url: &tauri::Url| {
        if url.scheme() == "tauri" {
            return true;
        }
        match (&target_url, url.host_str(), url.port_or_known_default()) {
            (Some(t), Some(h), Some(p)) => {
                h.eq_ignore_ascii_case(t.host_str().unwrap_or(""))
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
            let nav = allow_navigation(&cfg.url);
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
            std::thread::spawn(move || bootstrap(handle));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { .. } = event {
                if window.label() == SPLASH_LABEL {
                    // 用户中途关闭开屏 = 取消启动并退出。
                    kill_spawned();
                    window.app_handle().exit(0);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if matches!(event, RunEvent::Exit) {
                kill_spawned();
            }
        });
}

#[derive(serde::Serialize)]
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

fn bootstrap(app: AppHandle) {
    let cfg = config::load();
    if probe::parse_http_url(&cfg.url).is_none() {
        fail(&app, &format!("配置中的 url 无法解析: {}", cfg.url), None);
        return;
    }
    if probe::is_ready(&cfg.url) {
        // 外部服务已在运行：直接使用，退出时不清理。
        emit_status(&app, "检测到运行中的 DSH 服务器，正在打开…");
        open_main(&app, &cfg.url);
        return;
    }
    emit_status(&app, "正在启动 DSH 服务器…");
    let log_path = config::config_dir().join("server.log");
    let pid = match spawn_server(&cfg, &log_path) {
        Ok(pid) => pid,
        Err(e) => {
            let detail = probe::read_log_tail(&log_path, 20);
            fail(&app, &format!("启动服务器失败: {e}"), Some(detail));
            return;
        }
    };
    *SPAWNED_PID.lock().unwrap() = Some(pid);
    let ready = wait_until(
        || probe::is_ready(&cfg.url),
        Duration::from_millis(cfg.ready_timeout_ms),
        POLL_INTERVAL,
    );
    if ready {
        emit_status(&app, "服务器就绪，正在打开窗口…");
        open_main(&app, &cfg.url);
    } else {
        let detail = probe::read_log_tail(&log_path, 20);
        kill_spawned();
        fail(
            &app,
            &format!("等待服务器就绪超时（{} ms）。", cfg.ready_timeout_ms),
            Some(detail),
        );
    }
}

fn fail(app: &AppHandle, text: &str, detail: Option<String>) {
    emit_error(app, text, detail);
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

fn spawn_server(cfg: &config::Config, log_path: &std::path::Path) -> std::io::Result<u32> {
    let log = std::fs::File::create(log_path)?;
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
    Ok(cmd.spawn()?.id())
}

fn kill_spawned() {
    let pid = SPAWNED_PID.lock().unwrap().take();
    if let Some(pid) = pid {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
}

fn wait_until<F: Fn() -> bool>(mut ready: F, timeout: Duration, interval: Duration) -> bool {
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
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: 全部测试 PASS（config 4 + probe 8 + lib 2）。

- [ ] **Step 5: 手动验证 A —— 外部服务已运行（当前 3080 在跑）**

Run（后台）：`pnpm tauri dev`（工作目录 `D:\dsh-desktop`）
Expected:
- 开屏一闪即过；主窗口显示真实 DSH GUI（`http://127.0.0.1:3080`）；
- 关闭主窗口后验证：`Invoke-WebRequest -Uri http://127.0.0.1:3080 -UseBasicParsing -TimeoutSec 3` 仍返回 200 —— 外部服务未被清理。
验证后停止 dev。

- [ ] **Step 6: 手动验证 B —— 自动拉起 + 退出清理（独立端口 3599，不碰 3080）**

1. 运行一次 dev 生成默认 config（或在 `src-tauri\target\debug\dsh-desktop.exe` 同目录手动创建 `config.json`）：

```json
{
  "url": "http://127.0.0.1:3599",
  "startCommand": ["pnpm", "dsh", "web", "--port", "3599"],
  "cwd": "D:\\deepseek-harness",
  "readyTimeoutMs": 60000
}
```

2. Run（后台）：`pnpm tauri dev`（工作目录 `D:\dsh-desktop`）
3. Expected：
   - 开屏显示"正在启动 DSH 服务器…"动画，数秒后主窗口显示 3599 端口的 DSH GUI；
   - 关闭主窗口后验证：`Get-NetTCPConnection -LocalPort 3599 -ErrorAction SilentlyContinue` 无监听 —— 派生进程树被 `taskkill /T` 清理。
4. 验证后把 `config.json` 恢复为默认（url 3080 / startCommand `["pnpm","dsh","web"]`）或删除（下次运行自动重建）。

- [ ] **Step 7: 提交**

```bash
git add src-tauri/src/lib.rs
git commit -m "feat: server lifecycle, readiness polling and error dialogs"
```

---

### Task 6: 开屏动画页

**Files:**
- Modify: `D:\dsh-desktop\ui\splash.html`（完整替换）

**Interfaces:**
- Consumes: Rust 侧 `dsh-status` 事件（`{kind: "status"|"error", text, detail?}`）；`window.__TAURI__.event.listen`（`withGlobalTauri: true` 已开）。
- Produces: 用户可见的开屏动画与状态/错误展示。

- [ ] **Step 1: 写完整开屏页**

将 `D:\dsh-desktop\ui\splash.html` 全文替换为：

```html
<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>DSH Desktop</title>
<style>
  :root {
    --bg-1: #0d1117;
    --bg-2: #161b26;
    --accent-1: #4d6bfe;
    --accent-2: #22d3ee;
    --text: #e6edf3;
    --text-dim: #8b949e;
    --error: #ff6b6b;
  }
  * { margin: 0; padding: 0; box-sizing: border-box; }
  html, body { height: 100%; }
  body {
    font-family: "Segoe UI", "Microsoft YaHei", system-ui, sans-serif;
    background: radial-gradient(120% 120% at 50% 0%, var(--bg-2) 0%, var(--bg-1) 70%);
    color: var(--text);
    display: flex; flex-direction: column;
    align-items: center; justify-content: center;
    gap: 18px;
    user-select: none;
    -webkit-app-region: drag;
  }
  .logo-wrap { position: relative; display: flex; align-items: center; justify-content: center; }
  .ring {
    position: absolute; width: 118px; height: 118px; border-radius: 50%;
    background: conic-gradient(from 0deg, transparent 0 300deg, var(--accent-2) 360deg);
    -webkit-mask: radial-gradient(farthest-side, transparent calc(100% - 4px), #000 calc(100% - 3px));
    mask: radial-gradient(farthest-side, transparent calc(100% - 4px), #000 calc(100% - 3px));
    animation: spin 1.1s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .logo {
    width: 84px; height: 84px; border-radius: 22px;
    background: linear-gradient(135deg, var(--accent-1), var(--accent-2));
    display: flex; align-items: center; justify-content: center;
    font-size: 46px; font-weight: 700; color: #fff;
    animation: breathe 2.4s ease-in-out infinite;
    box-shadow: 0 0 40px rgba(77, 107, 254, 0.45);
  }
  @keyframes breathe {
    0%, 100% { transform: scale(1); }
    50% { transform: scale(1.08); }
  }
  .status { font-size: 14px; color: var(--text-dim); min-height: 20px; text-align: center; padding: 0 24px; }
  .status.error { color: var(--error); }
  .detail {
    font-size: 11px; color: var(--text-dim); max-width: 360px; text-align: center;
    white-space: pre-wrap; word-break: break-all; max-height: 80px; overflow: auto;
    display: none;
  }
</style>
</head>
<body>
  <div class="logo-wrap">
    <div class="ring"></div>
    <div class="logo">D</div>
  </div>
  <div id="status" class="status">正在初始化…</div>
  <div id="detail" class="detail"></div>
  <script>
    (function () {
      var status = document.getElementById('status');
      var detail = document.getElementById('detail');
      function set(kind, text, extra) {
        status.textContent = text;
        status.className = 'status' + (kind === 'error' ? ' error' : '');
        if (extra) {
          detail.textContent = extra;
          detail.style.display = 'block';
        }
      }
      if (window.__TAURI__ && window.__TAURI__.event) {
        window.__TAURI__.event.listen('dsh-status', function (evt) {
          var p = evt.payload || {};
          set(p.kind, p.text, p.detail || '');
        }).catch(function () {});
      }
    })();
  </script>
</body>
</html>
```

- [ ] **Step 2: 手动验证**

Run（后台）：`pnpm tauri dev`（工作目录 `D:\dsh-desktop`，确认 config 为默认 3080，服务在跑）
Expected:
- 开屏显示渐变 D logo 呼吸脉动 + 旋转圆环动画；
- 状态文字依次变为"检测到运行中的 DSH 服务器，正在打开…"；
- 主窗口打开后开屏消失。
验证后停止 dev。

- [ ] **Step 3: 提交**

```bash
git add ui/splash.html
git commit -m "feat: splash animation page"
```

---

### Task 7: README、最终验证与便携 exe

**Files:**
- Create: `D:\dsh-desktop\README.md`

**Interfaces:**
- Consumes: 全部已完成代码。
- Produces: 用户文档与可双击运行的便携 exe。

- [ ] **Step 1: 写 README**

`D:\dsh-desktop\README.md`：

```markdown
# DSH Desktop

Tauri v2 桌面壳：用原生窗口承载 DSH Web GUI，自动托管 `dsh web` 服务器生命周期，带开屏动画。

## 使用

- 开发调试：`pnpm install && pnpm tauri dev`
- 构建便携 exe：`pnpm tauri build --no-bundle` → `src-tauri\target\release\dsh-desktop.exe`
- 双击 exe 即可；若 3080 端口没有服务，应用会按配置自动拉起。

## 配置

首次运行在 exe 同目录生成 `config.json`（不可写时回退到 `%APPDATA%\dsh-desktop\`）：

| 键 | 默认 | 说明 |
|---|---|---|
| `url` | `http://127.0.0.1:3080` | DSH Web GUI 地址 |
| `startCommand` | `["pnpm","dsh","web"]` | 启动服务器的命令（argv，经 `cmd /C` 执行） |
| `cwd` | `D:\deepseek-harness` | 启动命令的工作目录；空串表示不设置 |
| `readyTimeoutMs` | `60000` | 等待服务器就绪的超时（毫秒） |

行为：目标地址已有服务在运行 → 直接使用，退出时不清理；没有 → 派生启动命令，就绪后打开窗口，退出时用 `taskkill /T` 清理自己派生的进程树。

启动失败/超时 → 开屏红字 + 原生错误对话框（含 `server.log` 末尾片段）；启动过程中关闭开屏 = 取消并退出。

## 已知限制

- DSH 内 `window.open` 的外链在 Tauri 中默认不响应；后续可挂 `tauri-plugin-opener` 映射到系统浏览器。
- 便携 exe 未做代码签名，Windows SmartScreen 可能提示。
```

- [ ] **Step 2: 单元测试全量回归**

Run: `cargo test --lib`（工作目录 `D:\dsh-desktop\src-tauri`）
Expected: 14 个测试全部 PASS。

- [ ] **Step 3: 最终验证矩阵（逐项执行）**

1. **外部服务路径**：3080 在跑 → `pnpm tauri dev` → 开屏一闪 → 主窗口为真实 GUI；关窗后 3080 仍 200。
2. **自动拉起路径**：按 Task 5 Step 6 的 3599 配置 → 开屏动画 → 3599 GUI；关窗后 3599 无监听、无残留 `node`/`pnpm` 进程。
3. **超时路径**：`config.json` 设 `url=http://127.0.0.1:3999`、`startCommand=["cmd","/C","pause"]`、`readyTimeoutMs=3000` → 开屏显示错误红字 + 原生对话框"等待服务器就绪超时"；点确定后进程退出且无残留。
4. **中途关开屏**：自动拉起路径下，启动动画期间关闭开屏窗口 → 应用退出、3599 端口无监听。
5. **便携 exe 独立运行**：`pnpm tauri build --no-bundle` 后，直接运行 `src-tauri\target\release\dsh-desktop.exe`（不依赖终端），重复上述 1–4 冒烟。

验证结束后恢复默认 `config.json`（删除即可，下次运行重建）。

- [ ] **Step 4: 提交**

```bash
git add README.md
git commit -m "docs: usage and configuration README"
```

- [ ] **Step 5: 最终提交状态确认**

Run: `git status`（工作目录 `D:\dsh-desktop`）与 `git log --oneline`
Expected: 工作树干净；提交历史包含 Task 1–7 的 7 个提交。
