# DSH Desktop

Tauri v2 桌面壳：用原生窗口承载 DSH Web GUI，自动托管 `dsh web` 服务器生命周期，带开屏动画与系统托盘。

## 项目结构

- `src-tauri/src/lib.rs` — 窗口/托盘/服务器生命周期（自启、就绪轮询、退出清理）
- `src-tauri/src/config.rs` — 配置读写（`config.json` 的加载/落盘/回退）
- `src-tauri/src/detect.rs` — DSH Harness 仓库检测链（标记识别、浅层扫描、PATH 解析、环境校验）
- `src-tauri/src/probe.rs` — 就绪探测（HTTP GET 状态码 + 服务器日志就绪行）
- `ui/` — 前端页面（`splash.html` 开屏动画、`main.html` 主窗口、`settings.html` 设置窗口）
- `src-tauri/tauri.conf.json` — 基础打包配置（Windows NSIS）
- `src-tauri/tauri.macos.conf.json` — macOS 平台配置（`.app`/`.dmg`，仅 macOS 构建时合并）

## 编译

### 环境要求

| 依赖 | 要求 | 说明 |
|---|---|---|
| Rust | stable（≥ 1.77，Tauri 2 要求） | 通过 [rustup](https://rustup.rs) 安装 |
| Node.js | ≥ 22 | 运行/构建 DSH Web GUI 所需 |
| pnpm | 任意较新版本 | `corepack enable pnpm` 启用 |
| WebView2（Windows） | 系统自带 | Windows 10/11 已内置 |
| macOS | 10.15+ | 打包需在 macOS 上执行 |

首次克隆后安装前端依赖：

```sh
pnpm install
```

### 开发运行

```sh
pnpm tauri dev
```

启动 Tauri 开发模式：开屏窗口 → 首次运行走 Harness 检测链 → 自启 `dsh web` 服务器（默认 `http://127.0.0.1:3080`）→ 就绪后打开主窗口。设置窗口（托盘打开）可随时调整配置。

### 单元测试

```sh
cd src-tauri && cargo test
```

覆盖导航白名单、harness 检测链、配置读写回退、就绪探测、跨平台 PATH 分隔等逻辑（当前 49 个用例）。

### 打包

```sh
pnpm tauri build
```

产物按平台输出（Tauri 不支持跨平台交叉打包，需在目标平台上构建）：

| 平台 | 产物路径 | 格式 |
|---|---|---|
| Windows | `src-tauri\target\release\bundle\nsis\dsh-desktop_0.1.0_x64-setup.exe` | NSIS 安装包（含 harness 选择页，可直接分享） |
| macOS | `src-tauri/target/release/bundle/macos/dsh-desktop.app`、`.../bundle/dmg/dsh-desktop_0.1.0_aarch64.dmg` | 由 `tauri.macos.conf.json` 指定，不影响 Windows 构建 |
| Linux | 未配置默认产物 | 可用 `pnpm tauri build --bundles deb,appimage,rpm` 自行指定（需系统级构建依赖） |

图标更换后执行 `pnpm tauri icon <源图>` 重新生成各平台图标（`src-tauri/icons/`）。

## 使用

- 安装包完成安装后，从开始菜单/桌面快捷方式启动；若 3080 端口没有服务，应用会按配置自动拉起（首次运行先走 Harness 检测链）。
- 首次运行会弹出"选择 DSH Harness 位置"：自动扫描候选目录（用户目录与各盘根下一级，仅浅层扫描），可浏览选择或跳过（启动时再选）。

## 系统托盘与设置

- 托盘菜单顶部为只读服务器状态条：`DSH 服务器 <ip>:<port> · 正在运行`（未运行时显示"未运行"，启动中显示"正在启动…"）。
- 托盘左键单击或菜单"打开设置"打开设置窗口（菜单另有"退出"）。
- 设置窗口可重新选择 Harness 位置、修改 DSH Web 地址（url）、修改启动命令。
- 保存后：服务器为应用自己启动的 → 立即重启并按新配置生效；为外部已运行的服务器 → 仅保存，下次启动生效。

## 配置

配置文件 `config.json` 首次运行自动生成（exe 同目录可写则放 exe 目录，否则按平台用户配置目录）：

| 平台 | 目录 |
|---|---|
| Windows | `%APPDATA%\dsh-desktop\`（安装版即安装目录，默认 `%LOCALAPPDATA%\dsh-desktop`） |
| macOS | `~/Library/Application Support/dsh-desktop/` |
| Linux | `~/.config/dsh-desktop/` |

### 配置项

| 键 | 默认 | 说明 |
|---|---|---|
| `url` | `http://127.0.0.1:3080` | DSH Web GUI 地址（即就绪探测目标） |
| `startCommand` | `["pnpm","dsh","web"]` | 启动服务器的命令（argv 数组；Windows 经 `cmd /C` 执行，macOS/Linux 直接执行） |
| `cwd` | 空串（首次启动自动检测） | 启动命令的工作目录；空串表示未设置 |
| `readyTimeoutMs` | `60000` | 等待服务器就绪的超时（毫秒） |

### 典型配置示例

1. **外部服务器**：url 指向已在运行的 DSH 服务（`http://127.0.0.1:3080`）→ 应用直接打开，不派生进程，退出时也不清理。
2. **macOS 上 node/pnpm 不在 PATH**（Finder 启动的 GUI 应用 PATH 精简）：用绝对路径：
   ```json
   {
     "url": "http://127.0.0.1:3080",
     "startCommand": ["/Users/me/.local/share/pnpm/pnpm", "dsh", "web"],
     "cwd": "/Users/me/dev/dsh",
     "readyTimeoutMs": 60000
   }
   ```
3. **自定义端口**：url 与启动命令同时改为目标端口（如 `3088`），启动命令需对应 `dsh web --port 3088` 之类。

### 服务器生命周期行为

- 目标地址已有服务在运行 → 直接使用，退出时不清理；没有 → 派生启动命令（Windows：`cmd` 后台运行不弹控制台窗口；macOS/Linux：直接执行并放入独立进程组）。
- 就绪判定 = HTTP 返回 2xx/3xx **且** 日志末尾出现 `dsh web: http` 就绪行（后者只在 Loader 树完全结算后打印，避免冷启动期插件图未完整时过早打开）。
- 退出时清理自己派生的进程树（Windows `taskkill /T`，macOS/Linux `kill -TERM -<pid>`，重启路径追加 `SIGKILL`）。
- 启动日志写入 `server.log`（位于 `config.json` 同目录）。

### 首启 Harness 检测链

`cwd` 为空/失效或首次运行时，按以下顺序确定 harness 目录：config 已存路径 → 浅层扫描（用户目录 + 常见开发目录 + 各盘根，单候选直接采用）→ PATH 中的 `dsh` 命令 → 目录选择框；随后校验 node / pnpm / `node_modules` 齐全后写入配置并启动。

启动失败/超时 → 开屏红字 + 原生错误对话框（含 `server.log` 末尾片段）；启动过程中关闭开屏 = 取消并退出。

## 已知限制

- DSH 内 `window.open` 的外链在 Tauri 中默认不响应；后续可挂 `tauri-plugin-opener` 映射到系统浏览器。
- 安装包未做代码签名，Windows SmartScreen 可能提示；macOS 分发需 Apple Developer 签名/公证（本地自用可跳过，首次打开在"系统设置 → 隐私与安全性"中放行）。
- 卸载保留 `config.json` 与 `server.log`，安装目录会残留这两个文件。
- 安装器的 harness 扫描是轻量子集（仅用户目录与各盘根下一级，浅层扫描），命中不了可浏览选择或跳过。
- macOS 从 Finder 启动的 GUI 应用 PATH 较精简，nvm 等安装的 node/pnpm 可能不在 PATH 中；可在设置窗口用绝对路径配置启动命令与工作目录。
- macOS 上托盘菜单栏图标交互与 Windows 托盘存在平台差异。
