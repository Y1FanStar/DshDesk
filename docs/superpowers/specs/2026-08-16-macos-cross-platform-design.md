# macOS 跨平台支持设计

日期：2026-08-16
状态：已评审，进入实现

## 背景与目标

当前 `dsh-desktop`（Tauri v2 桌面壳）仅面向 Windows：`bundle.targets` 为 `["nsis"]`，
`spawn_server`/`kill_spawned` 硬编码 `cmd /C` 与 `taskkill`，路径检测依赖 `USERPROFILE`、
盘符扫描与 `;` 分隔的 PATH。目标是在**不改变 Windows 构建/运行行为**的前提下，让项目
在 macOS 上可编译、可打包（`.app`/`.dmg`）、服务器可启动/停止。Linux 通过 `cfg(unix)`
分支顺带受益，但不承诺。

无 macOS 设备，改动为"盲改"，验证手段：Windows 上 `cargo test` + `cargo build`，
尽力而为的 `cargo check --target aarch64-apple-darwin`（类型检查 mac 专属代码，无需
Apple 工具链/链接器），无法真机运行与打包。

## 已核实的 Tauri 源码事实（tauri-utils 2.9.3 / tauri-codegen 2.6.3）

- 平台配置文件 `tauri.macos.conf.json` 经 **JSON Merge Patch (RFC 7396)** 合并
  （`config/parse.rs` 中 `json_patch::merge`）：对象递归合并、**数组/标量整体替换**、
  `null` 表示删除键（文件内不得出现 null）。
- 字段名：`bundle.macOS`（`serde(rename = "macOS", alias = "macos")`）、
  `bundle.macOS.minimumSystemVersion`（默认 10.13）、`bundle.macOS.category`；
  `bundle.targets` 支持 `app`/`dmg`。配置结构体带 `deny_unknown_fields`，键名拼错会
  构建报错而非静默忽略。
- `tauri-build` 按 `TARGET` 环境变量选择平台配置：跨 target 的 `cargo check` 也会
  校验 mac 平台配置——这本身就是盲改的免费校验。
- `probe.rs` 使用 std `TcpStream`/`ToSocketAddrs`，纯跨平台，无需改动。

## 改动清单

1. **新建 `src-tauri/tauri.macos.conf.json`**
   ```json
   {
     "bundle": {
       "targets": ["app", "dmg"],
       "macOS": {
         "minimumSystemVersion": "10.15",
         "category": "public.app-category.developer-tools"
       }
     }
   }
   ```
   base `tauri.conf.json` 不动，Windows 打包行为零变化；`icons/icon.icns` 已在 icon 列表。

2. **`src-tauri/src/lib.rs`**
   - `spawn_server`：`#[cfg(unix)]` 分支直接 exec `start_command[0]` + 其余 argv
     （mac 上 corepack/npm 的 shebang 脚本可被内核直接 exec，无需 `sh -c`），
     并用 `CommandExt::process_group(0)` 把子进程放入新进程组；空 start_command 返回
     `InvalidInput` 错误（两平台共享守卫）。Windows 分支保持 `cmd /C` + `CREATE_NO_WINDOW`。
   - `kill_spawned`：`#[cfg(unix)]` 分支 `kill -TERM -<pid>`（负 PID = 进程组，因
     `process_group(0)` 保证 pid == pgid）；`wait=true`（保存配置后重启路径）时同步
     TERM、宽限 500ms 后补 `KILL` 确保端口释放。Windows 分支保持 `taskkill /PID /T /F`。
   - `resolve_harness` / `pick_harness_folder` 默认目录改用 `detect::home_dir()`。

3. **`src-tauri/src/config.rs`** — `config_dir()` 平台化：
   - Windows：`%APPDATA%\dsh-desktop`（不变，修复前 mac 上 APPDATA 未设置会落到相对路径）。
   - macOS：`$HOME/Library/Application Support/dsh-desktop`。
   - 其他 Unix：`$HOME/.config/dsh-desktop`。
   - exe 目录可写的便携模式判断逻辑不变。

4. **`src-tauri/src/detect.rs`**
   - 新增 `pub fn home_dir()`：Windows 读 `USERPROFILE`，Unix 读 `HOME`（供 lib.rs 复用）。
   - `scan_candidates()`：Unix 分支扫 `$HOME` 及 `$HOME/{dev,projects,source,repos,workspace}`
     下一级；盘符 `A:`~`Z:` 扫描仅保留在 `#[cfg(windows)]`。
   - `resolve_from_path()`：PATH 分隔符按平台（Windows `;`，Unix `:`）；抽出可单测的
     目录遍历核心 `find_harness_in_dirs`，用 `;` 与 `:` 两种分隔的 PATH 分别测。

5. **`src-tauri/src/main.rs`** — `windows_subsystem` 属性加 `all(windows, ...)` 门控，
   避免 macOS 上的非 Windows 目标应用该属性。

6. **`README.md`** — 新增 macOS 构建/产物/前提说明与已知限制（Finder 启动的 GUI 应用
   PATH 精简、需 Apple 签名公证、托盘交互差异、SIGTERM/SIGKILL 清理语义）。

## 错误处理

- 空 `start_command` → `InvalidInput` 错误，走既有 `fail()` 路径展示 server.log 尾部。
- Unix kill 失败/进程不存在 → 忽略错误（`kill` 对已退出进程组报错无害）。
- `HOME`/`USERPROFILE` 均未设置 → `home_dir()` 返回空 PathBuf，检测链退化为目录选择框
  且默认目录为空（对话框插件容忍），行为可接受。

## 验证

1. `cargo test`（Windows）：既有测试 + 新增 `:` 分隔 PATH 单测全绿。
2. `cargo build`（Windows）：确认 cfg 门控未改坏 Windows 路径。
3. `cargo check --target aarch64-apple-darwin`（尽力而为）：先 `rustup target add`，
   需联网；失败则记录原因并人工复查。该检查同时校验 `tauri.macos.conf.json` 的
   模式与合并。
4. 明确声明：DMG 产物、UI/托盘行为、Finder 启动 PATH 场景需 macOS 真机验证。

## 已知限制

- macOS 分发需 Apple Developer 签名/公证；本地自用可跳过（右键打开）。
- Finder 启动的 GUI 应用 PATH 精简，nvm 等安装的 node/pnpm 可能不可见，需在设置中
  使用绝对路径。
- 托盘菜单栏图标交互与 Windows 托盘存在平台差异。
- 退出路径为 SIGTERM（fire-and-forget），若服务器忽略 SIGTERM 可能残留孤儿进程；
  重启路径（wait）有 500ms 后的 SIGKILL 兜底。
