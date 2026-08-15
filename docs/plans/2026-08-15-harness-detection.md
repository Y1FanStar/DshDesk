# Harness 位置检测与共享分发实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让 DSH Desktop 分享给不同机器、不同 harness 仓库位置的用户：编译产出 NSIS 安装包；安装时选择 harness 位置；运行时通过系统托盘随时重新配置。

**Architecture:** 三层分工——(1) NSIS 安装器内嵌"选择 DSH Harness 位置"页面（浅层扫描 + 浏览 + 跳过），选定后写入 `$INSTDIR\config.json`；(2) 应用首启检测链（config 已存路径 → 浅层扫描 → PATH 上 `dsh` 命令），单候选直接采用、多/零候选弹原生目录选择框，选定后校验 node/pnpm/依赖并持久化；(3) 系统托盘（打开设置/退出）→ 独立设置窗口可随时重新选择并保存重启。检测判据唯一实现在 Rust `detect.rs`，NSIS 扫描与其判据一致但实现独立。

**Tech Stack:** Tauri v2（Rust 2021，`tauri`、`tauri-plugin-dialog`、`serde`、`serde_json`）、NSIS 自定义模板（`bundle.windows.nsis.template`）、纯静态 HTML/CSS/JS 前端（`withGlobalTauri: true`）、pnpm + `@tauri-apps/cli`。

## Global Constraints

- 项目根目录 `D:\dsh-desktop`；前端静态目录 `ui/`；Rust crate 在 `src-tauri/`；crate lib 名 `dsh_desktop_lib`。
- 目标平台仅 Windows；WebView2 由系统提供。
- `config.json` JSON 键为 camelCase（serde `rename_all = "camelCase"`）：`url` / `startCommand` / `cwd` / `readyTimeoutMs`。
- **`cwd` 默认值从 `"D:\\deepseek-harness"` 改为空串 `""`**（本计划 Task 2；现有测试 `default_has_expected_values` 断言需同步更新）。
- 配置目录：exe 所在目录（可写时），否则 `%APPDATA%\dsh-desktop`。NSIS `installMode: currentUser` 安装到 `%LOCALAPPDATA%\dsh-desktop`，可写 → 安装器写 `$INSTDIR\config.json` 与应用读取位置一致。
- 事件名 `dsh-status`，payload `{ kind: "status"|"error", text: string, detail?: string }`（本计划沿用，不改）。
- 只允许结束**自己派生**的进程树（`SPAWNED_PID` 记录）；外部服务保持原样。**绝不动 3080 端口上用户真实运行的 DSH 服务**。
- 窗口：splash 420×280 无边框 alwaysOnTop center 不可缩放；main 1280×800 初始 `visible:false`；设置窗口 settings 560×420 可调整大小。窗口均在 Rust `setup` 用 `WebviewWindowBuilder` 创建（`on_navigation` 只能挂 Builder，`tauri.conf.json` 无 windows）。
- 导航限制：每个窗口挂 `on_navigation`，只放行 `tauri://` 本地页与配置目标地址的 host:port；其余导航一律阻止。**目标地址可运行时更新**：新增 `static NAV_TARGET: Mutex<String>` + `update_nav_target(&str)`，生产窗口用 `allow_navigation_current()`（读静态）而非捕获固定 target 的 `allow_navigation(target)`（后者保留给测试与纯函数语义）；设置保存新 url 后调用 `update_nav_target` 再导航。
- Harness 检测判据（Rust `is_harness_dir`）：目录的 `package.json` 中 `name == "@deepseek-ai/dsh-root"`，**或**同时存在 `pnpm-workspace.yaml` + `apps/cli/` + `packages/`。
- 环境校验：node 可执行、pnpm 可执行、`<harness>/node_modules` 目录存在；只校验提示，不自动安装。
- 构建：`pnpm tauri build` 产出 NSIS 安装包（`src-tauri\target\release\bundle\nsis\dsh-desktop_0.1.0_x64-setup.exe` 附近路径）。
- NSIS 自定义模板文件 `src-tauri\nsis\installer.nsi` 为**无 BOM 的 UTF-8**（tauri-bundler `read_to_string` 读取 + `write_utf8_with_bom` 写出；文件带 BOM 会导致渲染结果双 BOM，makensis 报错）。中文直接写入文件即可。
- NSIS 页面文字固定中文（面向中文用户），不依赖语言选择器。
- 卸载**不删除** `$INSTDIR\config.json` 与 `server.log`（用户数据保留；`RMDir "$INSTDIR"` 因目录非空静默失败，属预期行为，README 说明）。
- 重装：若 `$INSTDIR\config.json` 已存在，安装器**不覆盖**（沿用旧选择）。
- 测试：`cargo test`（`src-tauri` 目录）必须全绿，现有 22 个测试保持通过（Task 2 更新 1 个断言），新增测试覆盖 detect 与选择分派。

---

### Task 1: `detect.rs` 检测模块

**Files:**
- Create: `D:\dsh-desktop\src-tauri\src\detect.rs`
- Modify: `D:\dsh-desktop\src-tauri\src\lib.rs:1-2`（`mod detect;` 声明）

**Interfaces:**
- Consumes: `serde_json`（已在 Cargo.toml）。
- Produces:
  - `pub fn is_harness_dir(path: &Path) -> bool`
  - `pub fn scan_candidates() -> Vec<PathBuf>`（浅层扫描，上限 50，按目录修改时间降序）
  - `pub fn scan_roots(roots: &[PathBuf]) -> Vec<PathBuf>`（`scan_candidates` 的可测底层，同样上限 50 降序）
  - `pub fn resolve_from_path(path_env: &str) -> Option<PathBuf>`（PATH 上 `dsh` 命令向上找仓库根）
  - `pub fn validate_environment(dir: &Path) -> Result<(), String>`
  - `pub enum HarnessChoice { Use(PathBuf), AskFolder(PathBuf) }`
  - `pub fn choose_harness_dir(candidates: &[PathBuf], default: PathBuf) -> HarnessChoice`

- [ ] **Step 1: 写失败测试**

在 `D:\dsh-desktop\src-tauri\src\detect.rs` 中先写测试（`#[cfg(test)] mod tests`），再写实现。测试代码：

```rust
use super::*;
use std::fs;
use std::path::PathBuf;

fn tmp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dsh-detect-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_harness(dir: &PathBuf) {
    fs::create_dir_all(dir.join("apps/cli")).unwrap();
    fs::create_dir_all(dir.join("packages")).unwrap();
    fs::write(dir.join("pnpm-workspace.yaml"), "packages:\n  - packages/*\n").unwrap();
}

#[test]
fn is_harness_dir_true_for_dsh_root_package() {
    let root = tmp_root("pkg");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("package.json"),
        r#"{"name":"@deepseek-ai/dsh-root","private":true}"#,
    )
    .unwrap();
    assert!(is_harness_dir(&root));
}

#[test]
fn is_harness_dir_true_for_workspace_markers() {
    let root = tmp_root("ws");
    make_harness(&root);
    assert!(is_harness_dir(&root));
}

#[test]
fn is_harness_dir_false_when_only_some_markers() {
    let root = tmp_root("partial");
    fs::create_dir_all(root.join("apps")).unwrap();
    fs::write(root.join("pnpm-workspace.yaml"), "x").unwrap();
    assert!(!is_harness_dir(&root));
}

#[test]
fn is_harness_dir_false_for_empty_dir() {
    let root = tmp_root("empty");
    fs::create_dir_all(&root).unwrap();
    assert!(!is_harness_dir(&root));
}

#[test]
fn scan_roots_finds_harness_one_level_deep() {
    let root = tmp_root("scan");
    let hit = root.join("deepseek-harness");
    make_harness(&hit);
    let miss = root.join("other");
    fs::create_dir_all(&miss).unwrap();
    let found = scan_roots(&[root.clone()]);
    assert_eq!(found, vec![hit]);
}

#[test]
fn scan_roots_skips_non_harness_and_caps_at_50() {
    let root = tmp_root("cap");
    for i in 0..60 {
        let d = root.join(format!("h{i:02}"));
        if i % 2 == 0 {
            make_harness(&d);
        } else {
            fs::create_dir_all(&d).unwrap();
        }
    }
    let found = scan_roots(&[root.clone()]);
    assert!(found.len() <= 50);
    assert!(found.iter().all(|p| is_harness_dir(p)));
}

#[test]
fn scan_roots_caps_at_50_when_more_than_50_harnesses() {
    let root = tmp_root("cap2");
    for i in 0..60 {
        make_harness(&root.join(format!("h{i:02}")));
    }
    let found = scan_roots(&[root.clone()]);
    assert_eq!(found.len(), 50);
}

#[test]
fn scan_roots_orders_newer_first_by_creation() {
    let root = tmp_root("order2");
    let a = root.join("a");
    let b = root.join("b");
    make_harness(&a);
    std::thread::sleep(std::time::Duration::from_millis(20));
    make_harness(&b);
    let found = scan_roots(&[root.clone()]);
    assert_eq!(found.first(), Some(&b));
    assert_eq!(found.last(), Some(&a));
}

#[test]
fn resolve_from_path_finds_harness_via_dsh_command() {
    let root = tmp_root("path");
    make_harness(&root);
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("dsh.cmd"), "@echo off\n").unwrap();
    let path_env = format!("C:\\windows;{}", bin.to_string_lossy());
    assert_eq!(resolve_from_path(&path_env), Some(root.clone()));
}

#[test]
fn resolve_from_path_returns_none_when_no_dsh() {
    let path_env = "C:\\windows;D:\\nothing".to_string();
    assert_eq!(resolve_from_path(&path_env), None);
}

#[test]
fn validate_environment_reports_missing_node_modules() {
    let root = tmp_root("env");
    make_harness(&root);
    // 无 node_modules → Err 且消息包含 node_modules
    let err = validate_environment(&root).unwrap_err();
    assert!(err.contains("node_modules"), "err was: {err}");
}

#[test]
fn validate_environment_ok_when_deps_present() {
    let root = tmp_root("envok");
    make_harness(&root);
    fs::create_dir_all(root.join("node_modules")).unwrap();
    if std::process::Command::new("node").arg("--version").output().is_ok()
        && std::process::Command::new("pnpm").arg("--version").output().is_ok()
    {
        assert!(validate_environment(&root).is_ok());
    }
    // 若本机无 node/pnpm，跳过 Ok 断言（测试环境有）
}

#[test]
fn choose_uses_single_candidate() {
    let p = PathBuf::from("C:\\h");
    assert!(matches!(
        choose_harness_dir(&[p.clone()], PathBuf::from("C:\\d")),
        HarnessChoice::Use(x) if x == p
    ));
}

#[test]
fn choose_asks_folder_for_multiple_candidates_with_first() {
    let a = PathBuf::from("C:\\a");
    let b = PathBuf::from("C:\\b");
    assert!(matches!(
        choose_harness_dir(&[a.clone(), b], PathBuf::from("C:\\d")),
        HarnessChoice::AskFolder(x) if x == a
    ));
}

#[test]
fn choose_asks_folder_with_default_when_zero() {
    let d = PathBuf::from("C:\\d");
    assert!(matches!(
        choose_harness_dir(&[], d.clone()),
        HarnessChoice::AskFolder(x) if x == d
    ));
}
```

- [ ] **Step 2: 运行测试确认失败**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test --lib detect`
Expected: 编译失败（找不到 `detect` 模块）或全部 FAIL（函数未定义）。

- [ ] **Step 3: 实现 `detect.rs`**

`D:\dsh-desktop\src-tauri\src\detect.rs` 完整实现：

```rust
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const HARNESS_ROOT_NAME: &str = "@deepseek-ai/dsh-root";
const MAX_CANDIDATES: usize = 50;

/// 目录是否为 DSH Harness 仓库：package.json 的 name 为 `@deepseek-ai/dsh-root`，
/// 或同时存在 `pnpm-workspace.yaml` + `apps/cli/` + `packages/`。
pub fn is_harness_dir(path: &Path) -> bool {
    let pkg = path.join("package.json");
    if let Ok(text) = std::fs::read_to_string(&pkg) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if v.get("name").and_then(|n| n.as_str()) == Some(HARNESS_ROOT_NAME) {
                return true;
            }
        }
    }
    path.join("pnpm-workspace.yaml").is_file()
        && path.join("apps").join("cli").is_dir()
        && path.join("packages").is_dir()
}

/// 采集候选：对给定根目录的**下一级**子目录逐一判断 harness 标记。
/// 上限 50 个，按目录修改时间降序（最新优先）。
pub fn scan_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<(SystemTime, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() || !is_harness_dir(&path) {
                continue;
            }
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((mtime, path));
            if out.len() >= MAX_CANDIDATES {
                return sort_desc(out);
            }
        }
    }
    sort_desc(out)
}

fn sort_desc(mut v: Vec<(SystemTime, PathBuf)>) -> Vec<PathBuf> {
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, p)| p).collect()
}

/// 浅层扫描候选来源：用户目录下一级、常见开发目录（存在时）下一级、各盘根下一级。
pub fn scan_candidates() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        roots.push(PathBuf::from(profile));
        for name in ["dev", "projects", "source", "repos", "workspace"] {
            let p = PathBuf::from(&profile).join(name);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    for letter in b'A'..=b'Z' {
        let p = PathBuf::from(format!("{}:\\", letter as char));
        if p.is_dir() {
            roots.push(p);
        }
    }
    scan_roots(&roots)
}

/// 在 PATH 中查找 `dsh` 可执行文件，从其所在目录向上找 harness 仓库根。
pub fn resolve_from_path(path_env: &str) -> Option<PathBuf> {
    for dir in path_env.split(';') {
        if dir.is_empty() {
            continue;
        }
        for name in ["dsh.exe", "dsh.cmd", "dsh"] {
            let candidate = PathBuf::from(dir).join(name);
            if !candidate.is_file() {
                continue;
            }
            let mut cur = candidate.parent();
            while let Some(dir) = cur {
                if is_harness_dir(dir) {
                    return Some(dir.to_path_buf());
                }
                cur = dir.parent();
            }
        }
    }
    None
}

/// 校验环境：node 可执行、pnpm 可执行、`<dir>/node_modules` 存在。
/// Err 消息为面向用户的中文提示。
pub fn validate_environment(dir: &Path) -> Result<(), String> {
    if !command_available("node") {
        return Err("未找到 node，请先安装 Node.js（≥ 22）".to_string());
    }
    if !command_available("pnpm") {
        return Err("未找到 pnpm，请先安装 pnpm（corepack enable pnpm）".to_string());
    }
    if !dir.join("node_modules").is_dir() {
        return Err(format!(
            "harness 目录缺少 node_modules，请先在 {} 中执行 pnpm install",
            dir.display()
        ));
    }
    Ok(())
}

fn command_available(name: &str) -> bool {
    std::process::Command::new(name)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// 候选分派结果：直接采用 / 需要用户选择（带默认目录）。
#[derive(Debug, Clone, PartialEq)]
pub enum HarnessChoice {
    Use(PathBuf),
    AskFolder(PathBuf),
}

/// 1 个候选 → 直接采用；多个 → 弹选择框（默认最新候选）；0 个 → 弹选择框（默认传入目录）。
pub fn choose_harness_dir(candidates: &[PathBuf], default: PathBuf) -> HarnessChoice {
    match candidates.len() {
        0 => HarnessChoice::AskFolder(default),
        1 => HarnessChoice::Use(candidates[0].clone()),
        _ => HarnessChoice::AskFolder(candidates[0].clone()),
    }
}
```

- [ ] **Step 4: 声明模块并运行测试**

修改 `D:\dsh-desktop\src-tauri\src\lib.rs` 顶部：

```rust
mod config;
mod detect;
mod probe;
```

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test --lib detect`
Expected: 全部 PASS（`choose_asks_folder_for_multiple_candidates_with_first` 等 16 个用例）。

- [ ] **Step 5: 提交**

```bash
git add src-tauri/src/detect.rs src-tauri/src/lib.rs
git commit -m "feat: harness detection module (marker, scan, PATH resolve, env validate)"
```

---

### Task 2: `config.rs` 默认 cwd 空串 + `save()`

**Files:**
- Modify: `D:\dsh-desktop\src-tauri\src\config.rs`（Default impl、新增 `save`、更新测试）

**Interfaces:**
- Consumes: Task 1 无（独立）。
- Produces: `pub fn save(&self) -> std::io::Result<()>`（写回 `config_dir().join("config.json")`）；`Config::default().cwd == ""`。

- [ ] **Step 1: 更新默认值与失败测试**

`D:\dsh-desktop\src-tauri\src\config.rs` 中 `Default` impl 改为：

```rust
impl Default for Config {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:3080".to_string(),
            start_command: vec!["pnpm".to_string(), "dsh".to_string(), "web".to_string()],
            cwd: String::new(),
            ready_timeout_ms: 60_000,
        }
    }
}
```

在 `mod tests` 中更新 `default_has_expected_values`：

```rust
#[test]
fn default_has_expected_values() {
    let cfg = Config::default();
    assert_eq!(cfg.url, "http://127.0.0.1:3080");
    assert_eq!(cfg.start_command, vec!["pnpm", "dsh", "web"]);
    assert_eq!(cfg.cwd, "");
    assert_eq!(cfg.ready_timeout_ms, 60_000);
}
```

新增 `save` 测试：

```rust
#[test]
fn save_writes_file_and_load_reads_it_back() {
    let dir = temp_dir("save");
    let path = dir.join("config.json");
    let cfg = Config {
        url: "http://127.0.0.1:3999".to_string(),
        start_command: vec!["pnpm".to_string(), "dsh".to_string(), "web".to_string()],
        cwd: "C:\\harness".to_string(),
        ready_timeout_ms: 5000,
    };
    cfg.save_to(&path).unwrap();
    let loaded = load_from(&path);
    assert_eq!(loaded.url, cfg.url);
    assert_eq!(loaded.cwd, cfg.cwd);
    assert_eq!(loaded.ready_timeout_ms, cfg.ready_timeout_ms);
}

#[test]
fn missing_file_returns_defaults_and_writes_empty_cwd() {
    let dir = temp_dir("missing2");
    let path = dir.join("config.json");
    let cfg = load_from(&path);
    assert_eq!(cfg.cwd, "");
    assert!(path.exists(), "config file should be written");
}
```

- [ ] **Step 2: 运行测试确认失败**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test --lib config`
Expected: `default_has_expected_values` FAIL（cwd 断言 `"D:\\deepseek-harness"` != `""`）；`save_writes_file_and_load_reads_it_back` 编译失败（`save_to` 未定义）。

- [ ] **Step 3: 实现 `save`**

`D:\dsh-desktop\src-tauri\src\config.rs` 中 `load` 之后新增：

```rust
/// 写回 `config_dir().join("config.json")`。
pub fn save(&self) -> std::io::Result<()> {
    self.save_to(&config_dir().join("config.json"))
}

/// 写回指定路径（测试用）。
pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(self)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, text)
}
```

（`use std::path::{Path, PathBuf};` 已有，无需改 import。）

- [ ] **Step 4: 运行测试确认通过**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test --lib config`
Expected: 全部 PASS。

- [ ] **Step 5: 提交**

```bash
git add src-tauri/src/config.rs
git commit -m "feat(config): default cwd empty; add save() for runtime config writes"
```

---

### Task 3: `lib.rs` 首启检测链

**Files:**
- Modify: `D:\dsh-desktop\src-tauri\src\lib.rs`（`bootstrap` 前插检测链、新增 `resolve_harness`、`pick_folder`）

**Interfaces:**
- Consumes: Task 1 `detect::*`；Task 2 `config::save`；现有 `fail`、`emit_status`、`emit_error`、`open_main`、`spawn_server`、`probe::is_ready`。
- Produces: `fn resolve_harness(app: &AppHandle, cfg: &config::Config) -> Option<PathBuf>`；bootstrap 在外部服务就绪后、`spawn_server` 前插入检测链；检测出的路径写回 `cfg.cwd` 并 `config::save`。

- [ ] **Step 1: 写失败测试（纯函数部分）**

在 `D:\dsh-desktop\src-tauri\src\lib.rs` 的 `mod tests` 中新增（不依赖窗口/对话框）：

```rust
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
```

- [ ] **Step 2: 运行测试确认失败**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test --lib harness_resolution`
Expected: 编译失败（`resolved_from_config` 未定义）。

- [ ] **Step 3: 实现检测链**

在 `D:\dsh-desktop\src-tauri\src\lib.rs` 中新增纯函数（可测，不弹窗）：

```rust
/// 仅依据 config 的 cwd 判断是否可直接采用；无效返回 None（由调用方走扫描/对话框）。
fn resolved_from_config(cfg: &config::Config) -> Option<std::path::PathBuf> {
    if cfg.cwd.is_empty() {
        return None;
    }
    let p = std::path::PathBuf::from(&cfg.cwd);
    detect::is_harness_dir(&p).then_some(p)
}
```

将 `bootstrap` 改造为（在 `is_ready` 分支之后、`emit_status("正在启动…")` 之前插入）：

```rust
fn bootstrap(app: AppHandle) {
    let mut cfg = config::load();
    if probe::parse_http_url(&cfg.url).is_none() {
        fail(&app, &format!("配置中的 url 无法解析: {}", cfg.url), None);
        return;
    }
    if probe::is_ready(&cfg.url) {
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
    // —— 以下为原有流程（spawn_server 使用更新后的 cfg.cwd）——
    let log_path = config::config_dir().join("server.log");
    let _pid = match spawn_server(&cfg, &log_path) {
        Ok(pid) => pid,
        Err(e) => {
            let detail = probe::read_log_tail(&log_path, 20);
            fail(&app, &format!("启动服务器失败: {e}"), Some(detail));
            return;
        }
    };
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
```

新增 `resolve_harness` 与 `pick_folder`（放在 `bootstrap` 之后）：

```rust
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
    let default = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\"));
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
```

注意：`pick_folder` 用 `tauri_plugin_dialog::FilePath::into_path`，需要确认 import。`lib.rs` 现有 `use tauri_plugin_dialog::{DialogExt, MessageDialogKind};`——`FilePath` 通过 `tauri_plugin_dialog::FilePath` 可用（re-export 自 `tauri_plugin_fs`）。`into_path` 返回 `Result<PathBuf, _>`，用 `.ok()` 处理。

- [ ] **Step 4: 运行测试确认通过**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test --lib`
Expected: 全部 PASS（含原有 22 个 + 新增 harness_resolution 2 个）。

- [ ] **Step 5: 提交**

```bash
git add src-tauri/src/lib.rs
git commit -m "feat: first-run harness detection chain before server start"
```

---

### Task 4: 托盘 + 设置窗口（Rust 侧）

**Files:**
- Modify: `D:\dsh-desktop\src-tauri\src\lib.rs`（setup 建托盘与设置窗口、新增 3 个 command、保存重启逻辑）
- Modify: `D:\dsh-desktop\src-tauri\Cargo.toml`（tauri 依赖启用 `tray-icon` feature）

**Interfaces:**
- Consumes: Task 1 `detect::*`；Task 2 `config::save`；现有 `spawn_server`、`kill_spawned`、`wait_until`、`open_main`、`fail`、`emit_status`、`SPAWNED_PID`。
- Produces:
  - `#[tauri::command] fn get_config() -> config::Config`
  - `#[tauri::command] fn save_config(app: AppHandle, url: String, start_command: Vec<String>, cwd: String) -> Result<String, String>`
  - `#[tauri::command] fn pick_harness_folder(app: AppHandle, default: Option<String>) -> Result<String, String>`
  - `#[tauri::command] fn close_settings(app: AppHandle)`（设置窗口"取消"按钮调用；**不能用前端 `window.close()`**——`core:window:allow-close` 不在默认 ACL 权限集，会被拒绝）
  - 设置窗口 label `"settings"`（常量 `SETTINGS_LABEL`）；托盘 id `"main"`、菜单项 id `"settings"` / `"quit"`。

- [ ] **Step 1: 确认 API（无测试，编译即验证）**

本任务无新纯函数可单测（托盘/窗口/命令均为集成面）。Step 2 直接实现，Step 3 编译 + 已有测试回归。

- [ ] **Step 2: 实现**

**2a. Cargo.toml 启用 tray feature + 常量与 imports**

`D:\dsh-desktop\src-tauri\Cargo.toml` 中 `tauri` 依赖改为：

```toml
tauri = { version = "2", features = ["tray-icon"] }
```

（tauri 默认 features 不含 `tray-icon`；不启用则 `TrayIconBuilder` 编译失败。）

`D:\dsh-desktop\src-tauri\src\lib.rs` 顶部：

```rust
mod config;
mod detect;
mod probe;

use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

static SPAWNED_PID: Mutex<Option<u32>> = Mutex::new(None);
static NAV_TARGET: Mutex<String> = Mutex::new(String::new());

const STATUS_EVENT: &str = "dsh-status";
const SPLASH_LABEL: &str = "splash";
const MAIN_LABEL: &str = "main";
const SETTINGS_LABEL: &str = "settings";
const POLL_INTERVAL: Duration = Duration::from_millis(500);
```

**2b. setup 改造（导航目标动态化）+ 创建托盘与设置窗口**

`setup` 闭包开头原 `let cfg = config::load(); let nav = allow_navigation(&cfg.url);` 改为：

```rust
.setup(|app| {
    let cfg = config::load();
    update_nav_target(&cfg.url);
    let nav = allow_navigation_current();
```

`splash`、`main` 两个 `WebviewWindowBuilder` 的 `.on_navigation(nav.clone())` / `.on_navigation(nav)` 保持不变（nav 类型一致）。在 `std::thread::spawn(move || bootstrap(handle));` 之前插入：

```rust
// —— 系统托盘：打开设置 / 退出 ——
let settings_item = MenuItem::with_id(app, "settings", "打开设置", true, None::<&str>)?;
let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
let menu = MenuBuilder::new(app)
    .item(&settings_item)
    .separator()
    .item(&quit_item)
    .build()?;
let _tray = TrayIconBuilder::with_id("main")
    .icon(app.default_window_icon().cloned().expect("app icon missing"))
    .menu(&menu)
    .show_menu_on_left_click(false)
    .on_menu_event(|app, event| match event.id().as_ref() {
        "settings" => open_settings(app),
        "quit" => {
            kill_spawned();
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
```

**2b-2. 动态导航目标函数（放在 `allow_navigation` 之后）**

```rust
/// 更新导航白名单目标（设置窗口保存新 url 后调用）。
fn update_nav_target(target: &str) {
    *NAV_TARGET.lock().unwrap() = target.to_string();
}

/// 生产用的导航白名单：从 NAV_TARGET 读取当前目标（设置改 url 后无需重建窗口）。
fn allow_navigation_current() -> impl Fn(&tauri::Url) -> bool + Clone + 'static {
    move |url: &tauri::Url| {
        if url.scheme() == "tauri" {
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
```

**2c. 新增函数与 commands（放在 `open_main` 之后）**

```rust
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
        .unwrap_or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("C:\\"))
        });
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
    if probe::parse_http_url(&cfg.url).is_none() {
        return Err(format!("url 无法解析: {}", cfg.url));
    }
    cfg.save().map_err(|e| format!("保存配置失败: {e}"))?;
    // 新 url 立即生效于导航白名单（主窗口无需重建）
    update_nav_target(&cfg.url);
    // 自启服务器 → 重启；外部服务器 → 仅保存
    if SPAWNED_PID.lock().unwrap().is_some() {
        kill_spawned();
        let log_path = config::config_dir().join("server.log");
        spawn_server(&cfg, &log_path).map_err(|e| format!("启动服务器失败: {e}"))?;
        let ready = wait_until(
            || probe::is_ready(&cfg.url),
            Duration::from_millis(cfg.ready_timeout_ms),
            POLL_INTERVAL,
        );
        if ready {
            open_main(&app, &cfg.url);
            Ok("已保存并重启服务器".to_string())
        } else {
            let detail = probe::read_log_tail(&log_path, 20);
            kill_spawned();
            Err(format!("服务器未就绪：{}", detail.trim()))
        }
    } else {
        Ok("已保存；当前为外部服务器，下次启动生效".to_string())
    }
}
```

**2d. 注册 invoke_handler**

在 Builder 链上，`.setup(...)` 之后、`.on_window_event(...)` 之前加入：

```rust
.invoke_handler(tauri::generate_handler![
    get_config,
    save_config,
    pick_harness_folder,
    close_settings
])
```

**2e. 关闭设置窗口不退出**

`on_window_event` 保持现状即可：CloseRequested 仅对 `SPLASH_LABEL || MAIN_LABEL` 退出；设置窗口关闭走默认（销毁窗口），下次托盘打开重建。无需改动。

- [ ] **Step 3: 编译 + 回归**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo build 2>&1 | Select-Object -Last 30`；随后 `cargo test --lib`
Expected: 编译通过，全部测试 PASS。

- [ ] **Step 4: 提交**

```bash
git add src-tauri/src/lib.rs
git commit -m "feat: tray menu and settings window with config save/reload commands"
```

---

### Task 5: 设置窗口前端 `settings.html`

**Files:**
- Create: `D:\dsh-desktop\ui\settings.html`

**Interfaces:**
- Consumes: Task 4 命令：`window.__TAURI__.core.invoke('get_config')` → `Config`；`invoke('pick_harness_folder', { default })` → `String`；`invoke('save_config', { url, startCommand, cwd })` → `String`（注意 `start_command` 参数在 JS 侧用 camelCase `startCommand`）。
- Produces: 设置窗口页面（无后端接口）。

- [ ] **Step 1: 创建页面**

`D:\dsh-desktop\ui\settings.html` 完整内容：

```html
<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>DSH Desktop 设置</title>
<style>
  * { margin: 0; padding: 0; box-sizing: border-box; }
  body {
    font-family: "Segoe UI", "Microsoft YaHei", system-ui, sans-serif;
    background: #0d1117; color: #e6edf3; font-size: 13px;
    padding: 20px 24px;
  }
  h1 { font-size: 15px; margin-bottom: 16px; color: #fff; }
  .field { margin-bottom: 14px; }
  .label { display: block; margin-bottom: 4px; color: #8b949e; }
  .row { display: flex; gap: 8px; }
  input[type=text] {
    flex: 1; background: #161b26; color: #e6edf3; border: 1px solid #30363d;
    border-radius: 6px; padding: 6px 8px; font-size: 13px; width: 100%;
  }
  button {
    background: #21262d; color: #e6edf3; border: 1px solid #30363d;
    border-radius: 6px; padding: 6px 14px; cursor: pointer; font-size: 13px;
  }
  button:hover { background: #30363d; }
  button.primary { background: #4d6bfe; border-color: #4d6bfe; color: #fff; }
  button.primary:hover { background: #5b77ff; }
  .actions { margin-top: 20px; display: flex; gap: 10px; justify-content: flex-end; }
  #msg { margin-top: 12px; font-size: 12px; min-height: 16px; }
  #msg.ok { color: #3fb950; }
  #msg.err { color: #ff6b6b; white-space: pre-wrap; }
</style>
</head>
<body>
  <h1>DSH Desktop 设置</h1>

  <div class="field">
    <label class="label" for="cwd">Harness 位置</label>
    <div class="row">
      <input type="text" id="cwd" readonly placeholder="未设置" />
      <button id="pick">重新选择…</button>
    </div>
  </div>

  <div class="field">
    <label class="label" for="url">DSH Web 地址</label>
    <input type="text" id="url" placeholder="http://127.0.0.1:3080" />
  </div>

  <div class="field">
    <label class="label" for="cmd">启动命令（空格分隔）</label>
    <input type="text" id="cmd" placeholder="pnpm dsh web" />
  </div>

  <div class="actions">
    <button id="cancel">取消</button>
    <button id="save" class="primary">保存并重启</button>
  </div>
  <div id="msg"></div>

  <script>
    (function () {
      var invoke = window.__TAURI__ && window.__TAURI__.core
        ? window.__TAURI__.core.invoke
        : null;
      var cwdEl = document.getElementById('cwd');
      var urlEl = document.getElementById('url');
      var cmdEl = document.getElementById('cmd');
      var msgEl = document.getElementById('msg');

      function show(msg, ok) {
        msgEl.textContent = msg;
        msgEl.className = ok ? 'ok' : 'err';
      }

      function load() {
        if (!invoke) { show('Tauri API 不可用', false); return; }
        invoke('get_config').then(function (cfg) {
          cwdEl.value = cfg.cwd || '';
          urlEl.value = cfg.url || '';
          cmdEl.value = (cfg.startCommand || []).join(' ');
        }).catch(function (e) { show(String(e), false); });
      }

      document.getElementById('pick').addEventListener('click', function () {
        if (!invoke) return;
        invoke('pick_harness_folder', { default: cwdEl.value || null })
          .then(function (p) { cwdEl.value = p; show('已选择：' + p, true); })
          .catch(function (e) { show(String(e), false); });
      });

      document.getElementById('save').addEventListener('click', function () {
        if (!invoke) return;
        var startCommand = cmdEl.value.trim().split(/\s+/).filter(Boolean);
        invoke('save_config', {
          url: urlEl.value.trim(),
          startCommand: startCommand,
          cwd: cwdEl.value.trim()
        }).then(function (msg) { show(msg, true); })
          .catch(function (e) { show(String(e), false); });
      });

      document.getElementById('cancel').addEventListener('click', function () {
        // 前端 window.close() 需要 core:window:allow-close ACL 权限（默认不授予），
        // 改为调用 Rust 命令关闭。
        if (invoke) invoke('close_settings');
      });

      load();
    })();
  </script>
</body>
</html>
```

- [ ] **Step 2: 验证（编译 + 无 JS 语法问题）**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo build`
Expected: 编译通过。JS 无法单测；实现者自检：无未闭合标签、`invoke` 参数名与 Task 4 命令参数一致（`default`、`url`、`startCommand`、`cwd`）。

- [ ] **Step 3: 提交**

```bash
git add ui/settings.html
git commit -m "feat: settings window UI (harness path, url, command, save)"
```

---

### Task 6: NSIS 自定义模板（安装时选择 harness 位置）+ 打包配置

**Files:**
- Modify: `D:\dsh-desktop\src-tauri\nsis\installer.nsi`（官方模板副本，已存在）
- Modify: `D:\dsh-desktop\src-tauri\tauri.conf.json`

**Interfaces:**
- Consumes: 官方 NSIS 模板（`!include MUI2.nsh`、`FileFunc.nsh`、`WordFunc.nsh`、`StrFunc.nsh`；`nsDialogs` 由 MUI2 引入）；`tauri.conf.json` 的 `bundle.windows.nsis.template`。
- Produces: 安装器"选择 DSH Harness 位置"页；写入 `$INSTDIR\config.json`；重装不覆盖；卸载保留。

- [ ] **Step 1: 修改 `tauri.conf.json` 打包配置**

`D:\dsh-desktop\src-tauri\tauri.conf.json` 的 `bundle` 段改为：

```json
"bundle": {
    "active": true,
    "targets": ["nsis"],
    "icon": [
      "icons/32x32.png",
      "icons/128x128.png",
      "icons/128x128@2x.png",
      "icons/icon.icns",
      "icons/icon.ico"
    ],
    "windows": {
      "nsis": {
        "installMode": "currentUser",
        "template": "nsis/installer.nsi",
        "languages": ["SimpChinese", "English"],
        "displayLanguageSelector": false
      }
    }
  }
```

- [ ] **Step 2: 在模板中插入自定义页面**

`D:\dsh-desktop\src-tauri\nsis\installer.nsi`——在 `; 5. Choose install directory page` 段（约第 387-389 行）**之前**插入页面声明与函数。先确认模板内该段原文：

```nsi
; 5. Choose install directory page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY
```

在其上方插入（替换为）：

```nsi
; 5. Custom page: choose DSH Harness location (before install directory)
Var HarnessDir
Var HarnessList
Var HarnessBrowseBtn
Var HarnessSkipBtn
Var HarnessSkipClicked
!ifndef WM_COMMAND
  !define WM_COMMAND 0x0111
!endif

Page custom PageHarnessSelect PageHarnessLeave

Function PageHarnessSelect
  ; 静默/被动模式或重装（已有 config.json）时跳过本页
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Abort
  ${EndIf}
  IfFileExists "$INSTDIR\config.json" 0 harness_show
  Abort
  harness_show:
  StrCpy $HarnessDir ""
  StrCpy $HarnessSkipClicked 0
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 24u "选择 DSH Harness 位置（可稍后在系统托盘设置中修改）:"
  Pop $0
  ${NSD_CreateListBox} 0 30u 100% 140u ""
  Pop $HarnessList
  ${NSD_CreateButton} 0 180u 30% 12u "浏览…"
  Pop $HarnessBrowseBtn
  ${NSD_OnClick} $HarnessBrowseBtn PageHarnessBrowse
  ${NSD_CreateButton} 34% 180u 30% 12u "跳过（启动时再选）"
  Pop $HarnessSkipBtn
  ${NSD_OnClick} $HarnessSkipBtn PageHarnessSkip
  Call PageHarnessScan
  nsDialogs::Show
FunctionEnd

Function PageHarnessScan
  ; 扫描 %USERPROFILE% 下一级
  StrCpy $0 "$PROFILE"
  Call ScanDirLevel
  ; 扫描常见盘符根下一级（A-Z）
  StrCpy $2 "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
  StrCpy $1 0
  drive_loop:
    StrCpy $3 $2 1 $1          ; 取第 $1 个字符
    StrCmp $3 "" drive_done
    StrCpy $4 "$3:\"
    IfFileExists "$4" 0 drive_next
    StrCpy $0 "$4"
    Call ScanDirLevel
  drive_next:
    IntOp $1 $1 + 1
    Goto drive_loop
  drive_done:
FunctionEnd

; 输入 $0 = 父目录（无通配符）；输出：向 $HarnessList 追加命中项
Function ScanDirLevel
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  FindFirst $R0 $R1 "$0\*"
  StrCmp $R1 "" scan_done
  scan_loop:
    StrCmp $R1 "." scan_next
    StrCmp $R1 ".." scan_next
    StrCpy $R2 "$0\$R1"
    IfFileExists "$R2\package.json" 0 scan_check2
    ; 判据1: package.json 含 "@deepseek-ai/dsh-root"（逐行检查，避免超长拼接）
    StrCpy $R3 0
    FileOpen $R4 "$R2\package.json" r
    pkg_loop:
      FileRead $R4 $R6
      StrCmp $R6 "" pkg_done
      ${StrLoc} $R7 $R6 "@deepseek-ai/dsh-root" ">"
      StrCmp $R7 "" pkg_loop 0
      StrCpy $R3 1
      Goto pkg_done
    pkg_done:
    FileClose $R4
    StrCmp $R3 1 scan_add 0
  scan_check2:
    ; 判据2: pnpm-workspace.yaml + apps\cli + packages
    IfFileExists "$R2\pnpm-workspace.yaml" 0 scan_next
    IfFileExists "$R2\apps\cli" 0 scan_next
    IfFileExists "$R2\packages" 0 scan_next
    Goto scan_add
  scan_add:
    ${NSD_LB_AddString} $HarnessList "$R2"
  scan_next:
    FindNext $R0 $R1
    StrCmp $R1 "" scan_done scan_loop
  scan_done:
    FindClose $R0
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

Function PageHarnessBrowse
  nsDialogs::SelectFolderDialog "选择 DSH Harness 目录" "$PROFILE"
  Pop $0
  StrCmp $0 "" browse_done
  IfFileExists "$0\package.json" 0 browse_check2
    StrCpy $1 0
    FileOpen $2 "$0\package.json" r
    b_pkg_loop:
      FileRead $2 $4
      StrCmp $4 "" b_pkg_done
      ${StrLoc} $5 $4 "@deepseek-ai/dsh-root" ">"
      StrCmp $5 "" b_pkg_loop 0
      StrCpy $1 1
      Goto b_pkg_done
    b_pkg_done:
    FileClose $2
    StrCmp $1 1 browse_add 0
  browse_check2:
    IfFileExists "$0\pnpm-workspace.yaml" 0 browse_invalid
    IfFileExists "$0\apps\cli" 0 browse_invalid
    IfFileExists "$0\packages" 0 browse_invalid
    Goto browse_add
  browse_add:
    ${NSD_LB_AddString} $HarnessList "$0"
    Goto browse_done
  browse_invalid:
    MessageBox MB_ICONINFORMATION|MB_OK "所选目录不是 DSH Harness 仓库。"
  browse_done:
FunctionEnd

Function PageHarnessSkip
  StrCpy $HarnessDir ""
  StrCpy $HarnessSkipClicked 1
  ; 模拟点击“下一步”（Next 按钮 ID 为 1）
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_COMMAND} 1 0
FunctionEnd

Function PageHarnessLeave
  ; 已显式点击“跳过” → 放行（$HarnessDir 保持空，不写配置）
  ${If} $HarnessSkipClicked = 1
    Goto leave_done
  ${EndIf}
  ; 从列表读取选中项
  ${NSD_LB_GetSelection} $HarnessList $0
  StrCmp $0 "" leave_none 0
  StrCpy $HarnessDir $0
  Goto leave_done
  leave_none:
  ; 未选也未跳过 → 回页面提示
  MessageBox MB_ICONINFORMATION|MB_OK "请选择一个 Harness 位置，或点击“跳过（启动时再选）”。"
  Abort
  leave_done:
FunctionEnd

; 5. Choose install directory page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY
```

注意：`${StrLoc}` 在模板顶部已由 `!include "StrFunc.nsh"` + `${StrLoc}` 展开（模板 31-32 行）；`${NSD_LB_AddString}`、`${NSD_LB_GetSelection}`、`${NSD_OnClick}`、`${NSD_CreateListBox}` 来自 nsDialogs（MUI2 引入）。`WM_COMMAND` 用 `!ifndef WM_COMMAND` 条件定义（插入代码中已含），避免与 NSIS 内置常量重复定义冲突。

- [ ] **Step 3: 在 Install Section 写入 config.json**

在模板 `Section Install` 中 `!ifmacrodef NSIS_HOOK_POSTINSTALL` 块之前（约第 733 行前，即 `; Create desktop shortcut for silent and passive installers` 段之后）插入：

```nsi
  ; Write harness location to config.json (skip if already exists from previous install)
  StrCmp $HarnessDir "" skip_config_write 0
  IfFileExists "$INSTDIR\config.json" 0 write_config
  Goto skip_config_write
  write_config:
    StrCpy $0 "$HarnessDir"
    ; NSIS 字符串中 "\\" = 一个反斜杠，"\\\\" = 两个反斜杠（JSON 转义）
    ${WordReplace} $0 "\\" "\\\\" "+" $1
    FileOpen $2 "$INSTDIR\config.json" w
    FileWrite $2 '{"url":"http://127.0.0.1:3080","startCommand":["pnpm","dsh","web"],"cwd":"$1","readyTimeoutMs":60000}'
    FileClose $2
  skip_config_write:
```

`${WordReplace}` 来自 `WordFunc.nsh`（模板已 `!include WordFunc.nsh`），第三个参数 `+` 表示替换所有出现。`$HarnessDir` 在页面被跳过时为空串（`harness_skip` 分支已 `StrCpy $HarnessDir ""`）。

- [ ] **Step 4: 构建验证**

Run（工作目录 `D:\dsh-desktop`）：`pnpm tauri build`
Expected: NSIS 安装包生成（`src-tauri\target\release\bundle\nsis\dsh-desktop_0.1.0_x64-setup.exe` 或类似）。若 makensis 报错，按错误修正模板（常见：变量未定义、`${StrLoc}` 需 `!include StrFunc.nsh` 已具备、中文乱码=编码问题需无 BOM UTF-8）。

注意：首次 NSIS 打包会下载 NSIS 工具链（tauri-bundler 自动下载 `nsis-3.11.zip`），需网络，属正常。

- [ ] **Step 5: 提交**

```bash
git add src-tauri/nsis/installer.nsi src-tauri/tauri.conf.json
git commit -m "feat: NSIS installer harness selection page and config write"
```

---

### Task 7: README 更新 + 全量回归 + 手动验证清单

**Files:**
- Modify: `D:\dsh-desktop\README.md`

**Interfaces:**
- Consumes: 全部前述任务的最终行为。
- Produces: 更新后的 README（分享说明、安装流程、托盘设置、配置字段、已知限制）。

- [ ] **Step 1: 更新 README**

`D:\dsh-desktop\README.md` 需要更新的内容（在现有结构上增改，保持原有排版风格）：

1. **构建部分**：`pnpm tauri build` 现在产出 **NSIS 安装包**（不再是 `--no-bundle` 便携 exe）；给出安装包路径说明。
2. **新增"安装与分享"小节**：
   - 接收方前提：Windows 10/11 + WebView2（系统自带）+ **node ≥ 22 + pnpm + 已 `pnpm install` 的 harness 仓库**。
   - 安装时选择 harness 位置（扫描候选 / 浏览 / 跳过）。
   - 重装保留配置；卸载保留 config.json 与 server.log（安装目录残留说明）。
3. **新增"系统托盘与设置"小节**：托盘左键/菜单打开设置；可重新选择 harness、改 url、改启动命令；保存后自启服务器重启、外部服务器仅保存。
4. **配置表**：`cwd` 默认值改为"空串（首次启动自动检测）"。
5. **首启行为**：config 失效/首次运行 → 检测链（config 路径 → 扫描 → PATH → 目录选择框）→ 校验 node/pnpm/node_modules。
6. **已知限制**：未签名（SmartScreen 提示）；卸载保留 config（目录残留）；安装器扫描为轻量子集（命中不了可浏览/跳过）。

- [ ] **Step 2: 全量回归**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test`
Expected: 全部 PASS，零警告（`cargo build` 无 warning）。

- [ ] **Step 3: 提交**

```bash
git add README.md
git commit -m "docs: shareable installer, tray settings, first-run detection"
```

---

### Task 8: 全仓验证与冒烟

**Files:** 无（验证任务）

- [ ] **Step 1: 完整回归**

Run（工作目录 `D:\dsh-desktop\src-tauri`）：`cargo test`
Expected: 全部 PASS。

Run（工作目录 `D:\dsh-desktop`）：`pnpm tauri build`
Expected: 成功产出 NSIS 安装包。

- [ ] **Step 2: 冒烟（实现者能力范围内）**

- 删除 `src-tauri\target\release\dsh-desktop\config.json`（若有）后直接运行 release exe，确认首启检测链路径不 panic（后台线程日志/事件正常）。
- 确认 3080 端口的外部 DSH 服务不受影响（若正在运行，绝不动它）。
- 视觉/交互验证（开屏动画、托盘菜单、设置窗口、安装器页面）由用户最终执行，README 提供清单。

- [ ] **Step 3: 收尾提交（若冒烟发现修正）**

如发现并修复问题，按修正内容单独提交；否则无需提交。
