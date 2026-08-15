# DSH Desktop — 托盘服务器状态条与隐藏后台启动 设计

- 日期：2026-08-15
- 状态：已确认（用户批准）
- 位置：`D:\dsh-desktop`（仓库外独立目录，个人工具）
- 前置设计：[design.md](./design.md)、[2026-08-15-harness-detection-design.md](./2026-08-15-harness-detection-design.md)

## 1. 目标

1. 应用启动 DSH 服务器（`cmd /C pnpm dsh web`）时**不弹出可见的控制台窗口**，完全后台运行。
2. 系统托盘菜单显示服务器运行状态：**IP:端口 + 正在运行**（只读信息条，不可点击）。

## 2. 背景

- `spawn_server`（`src-tauri/src/lib.rs`）用 `std::process::Command::new("cmd")` 派生进程，stdout/stderr 已重定向到 `server.log`，但**未设置 `CREATE_NO_WINDOW`**：从无控制台的 GUI 进程派生控制台子系统进程（cmd.exe）时，Windows 会新建一个可见控制台窗口。
- 托盘菜单目前为静态两项（打开设置 / 退出），无服务器状态。
- `probe::parse_http_url(url)` 已能拆出 `(host, port)`，直接复用。

## 3. 设计

### 3.1 隐藏 cmd 窗口

`spawn_server` 为 `cmd` 进程设置 `.creation_flags(0x0800_0000)`（`CREATE_NO_WINDOW`），用 `#[cfg(windows)]` 门控（`use std::os::windows::process::CommandExt;`）。输出行为不变，仍写入 `server.log`。

### 3.2 服务器状态

新增 `ServerStatus` 枚举与格式化纯函数：

```
enum ServerStatus { Stopped, Starting, Running { host, port } }
status_text() -> String
  Stopped  → "DSH 服务器未运行"
  Starting → "正在启动 DSH 服务器…"
  Running  → "DSH 服务器 <host>:<port> · 正在运行"
```

host:port 取自 `probe::parse_http_url(cfg.url)`（bootstrap 开头已验证 url 可解析）。外部服务器已就绪时同样显示 `Running`（服务器确实在跑）。

状态存于 `static STATUS_TEXT: Mutex<String>`，`AppHandle` 缓存在 `static APP: Mutex<Option<AppHandle>>`（setup 时写入）。

### 3.3 托盘菜单重建

抽出 `fn tray_menu(app) -> Menu`：`[状态条（disabled）] ── [打开设置] ── [退出]`。状态变化点调用 `set_server_status(&ServerStatus)`：写 STATUS_TEXT 后经 `app.tray_by_id("main")` → `tray.set_menu(Some(menu))` 重建。

Tauri v2 的菜单事件处理器挂在托盘上（`TrayIconBuilder::on_menu_event`），`set_menu` 重建后 `settings`/`quit` 项 ID 不变，事件照常路由，无需重挂。

### 3.4 状态更新时机

| 时机 | 状态 |
|---|---|
| setup 初始 | Stopped |
| bootstrap：外部服务器就绪 | Running |
| bootstrap：harness 确定后、spawn 前 | Starting |
| bootstrap：就绪后 | Running |
| 设置保存重启：kill 后 → spawn 后 → 就绪后 | Stopped → Starting → Running |
| 启动失败/超时 | 应用退出（托盘随之消失），无需更新 |

## 4. 安全与副作用

- `CREATE_NO_WINDOW` 仅影响窗口可见性，不改变进程权限或输出重定向。
- 状态条为 `enabled(false)` 的只读菜单项，无命令处理。
- 不改动：托盘事件处理、设置窗口逻辑、导航白名单、NSIS 安装器。

## 5. 测试

- 新增 `status_text` 单元测试：Stopped / Starting / Running（含 host:port）文案。
- 现有 42 个测试保持通过。

## 6. 交付物

1. `src-tauri/src/lib.rs`（改）——`spawn_server` 加 `CREATE_NO_WINDOW`；新增 `ServerStatus`、`status_text`、`tray_menu`、`set_server_status` 与调用点；单元测试。
2. 本设计文档。
3. README（改）——补充托盘状态条说明（可选，一行）。
