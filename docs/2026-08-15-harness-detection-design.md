# DSH Desktop — Harness 位置检测与共享分发设计

- 日期：2026-08-15
- 状态：已确认（用户批准，逐节确认）
- 位置：`D:\dsh-desktop`（仓库外独立目录，个人工具）
- 前置设计：[design.md](./design.md)

## 1. 目标

让 DSH Desktop 可以分享给不同机器、不同 harness 仓库位置的用户：

1. 编译产出 **NSIS 安装包**（不再以便携 exe 分发）。
2. **安装时**可选择 harness 位置（自动扫描 + 手动浏览）。
3. **运行时**通过系统托盘随时重新配置 harness 位置。
4. 应用**自动识别**系统上的 harness 位置（多层级检测），首次运行免手动配置。

## 2. 用户已确认的决策

| # | 决策 |
|---|---|
| 1 | 检测策略：config 已存路径 → 浅层扫描常见目录 → PATH 上 `dsh` 命令 |
| 2 | 选择 UX：config 无效/零候选时自动弹原生目录选择框；设置入口为系统托盘 |
| 3 | 分发形态：仅 NSIS 安装包 |
| 4 | 设置入口：系统托盘图标（打开设置/退出），**开屏不保留设置按钮** |
| 5 | 环境前提：接收方自备 node + pnpm + 已 `pnpm install` 的 harness 仓库；应用只校验并提示，不自动安装 |
| 6 | 整体方案 A：三层分工——安装器扫描、应用首启检测、托盘设置，检测判据唯一实现在 Rust |

## 3. 架构

```
┌────────────────────────────────────────────────────────────┐
│ 安装器 (NSIS)                      应用 (Tauri v2)          │
│  [Harness 选择页]                  [托盘图标]               │
│   ├─ 浅层扫描候选列表               ├─ 打开设置窗口           │
│   ├─ 浏览… 手动选择                 ├─ 退出                  │
│   └─ 写入 config.json(cwd)         │                        │
│                                    [设置窗口 settings.html]  │
│                                    ├─ 显示 url/命令/harness  │
│                                    ├─ 重新选择 harness 路径  │
│                                    └─ 保存并重启             │
│                                    │                        │
│                                    [首启检测链 detect.rs]    │
│                                    ├─ config 已存路径 → 采用 │
│                                    ├─ 浅层扫描 → 候选列表    │
│                                    ├─ PATH dsh → 仓库根      │
│                                    └─ 校验 node/pnpm/依赖    │
└────────────────────────────────────────────────────────────┘
```

### 3.1 检测判据（唯一权威，Rust `detect.rs`）

目录是 harness 仓库当且仅当满足以下任一：

- `package.json` 的 name 字段为 `@deepseek-ai/dsh-root`；或
- 同时存在 `pnpm-workspace.yaml` + `apps/cli/` + `packages/`。

### 3.2 安装器（NSIS）

- 自定义安装页"选择 DSH Harness 位置"：
  - 扫描 `%USERPROFILE%` 下一级、各存在卷根目录下一级，收集命中 harness 标记的目录（单选框列表）。安装器扫描是应用扫描的轻量子集（不扫常见开发目录），命中不了时可浏览或跳过。
  - "浏览…"按钮：手动选择目录（选择后立即校验判据）。
  - "跳过（启动时再选）"按钮：不写路径，应用首启检测链兜底。
- 确认后写入 `config.json` 的 `cwd`（`$INSTDIR`，per-user 安装目录可写，与应用 `config_dir()` 的 exe 优先逻辑一致）。
- 重装：若 `$INSTDIR\config.json` 已存在则**不覆盖**。
- 卸载：**不删除** config.json 与 server.log（用户数据保留）。
- 界面中文为主，NSIS 语言文件带英文 fallback。

### 3.3 应用首启检测链（`detect.rs`）

```
bootstrap()
 ├─ cfg = config::load()
 ├─ 探测 cfg.url 是否已有外部服务在跑
 │    ├─ 有 → 直接 open_main（跳过检测链，行为同现状）
 │    └─ 无 → 进入检测链
 ├─ 检测链（优先级从高到低）：
 │    1. config 已存路径：cfg.cwd 非空且 is_harness_dir(cwd) → 采用
 │    2. 浅层扫描：%USERPROFILE% 下一级 + 常见开发目录
 │       (~/dev, ~/projects, ~/source, ~/repos, ~/workspace，仅存在时)
 │       下一级 + 每个存在卷根目录下一级；is_harness_dir 命中收集，
 │       上限 50 个，按目录修改时间排序（最新优先）
 │    3. PATH 解析：PATH 上 dsh 命令所在位置向上找到仓库根，
 │       is_harness_dir 为真则作为候选
 ├─ 候选分派（choose_harness_dir）：
 │    1 个 → 采用，写入 config，继续
 │    多 个 → 原生目录选择框（默认最新候选），确认后写入 config
 │    0 个 → 原生目录选择框（默认 %USERPROFILE%），选择后再次校验
 │           is_harness_dir；不通过 → fail("所选目录不是 DSH Harness 仓库")
 ├─ validate_environment(harness_dir)：
 │    缺 node  → fail("未找到 node，请先安装 Node.js ≥ 22")
 │    缺 pnpm  → fail("未找到 pnpm，请先安装 pnpm（corepack enable pnpm）")
 │    缺依赖   → fail("harness 目录缺少 node_modules，请先执行 pnpm install")
 ├─ 现有流程：url 解析 → 外部服务 → 否则 spawn_server(cwd=harness_dir)
 │   → 等待就绪 → open_main
```

要点：

- 检测链只在**首次运行或 config 失效**时执行；config 有效且外部服务器就绪时完全跳过，不打扰老用户。
- 检测出的路径持久化到 config，下次启动直接复用。
- 检测过程发生在 splash 显示期间（splash 状态文字：正在检测 DSH Harness 位置…）。
- **外部服务就绪优先**：先探 url，有外部服务则跳过检测链（此时不需要 harness 目录）。

### 3.4 托盘与设置窗口

**托盘**（`setup` 中创建，`TauriIconBuilder`，复用 `icons/icon.ico`）：

- 菜单：打开设置 / 退出。
- 左键点击托盘图标 → 打开设置窗口。
- 窗口关闭时托盘保留；关闭 splash/main 仍按现有逻辑退出应用。

**设置窗口**（`settings.html`，约 560×420，可调整大小，标题"DSH Desktop 设置"）：

| 字段 | 控件 | 说明 |
|---|---|---|
| Harness 位置 | 文本框 + "重新选择…" | 弹原生目录选择框，选定后即时校验判据，不通过则提示 |
| URL | 文本框 | 默认 `http://127.0.0.1:3080` |
| 启动命令 | 文本框 | argv 空格分隔，默认 `pnpm dsh web` |
| — | 保存并重启 / 取消 | — |

保存行为：

1. 写入 config.json（cwd/url/start_command/ready_timeout_ms）。
2. 自启服务器（`SPAWNED_PID` 非空）→ `kill_spawned()` → 按新配置 `spawn_server` → 等待就绪 → 主窗口导航到新 url（重新生成 `allow_navigation`）。
3. 外部服务器 → 不 kill，只保存，提示"外部服务器未受影响；下次启动将使用新配置"。

关闭设置窗口仅 `hide()`；再次打开 `show()` + `set_focus()`。设置窗口期间若用户同时改 config 文件，以设置窗口保存为准。

## 4. 错误处理

| 场景 | 行为 |
|---|---|
| config.json 缺失/损坏 | 现有 fallback；cwd 默认空串 → 触发检测链 |
| 检测链 0 候选且用户取消目录选择框 | 不退出；splash 显示"未选择 Harness 位置"，托盘仍可用，可从设置窗口重试 |
| 所选目录不是 harness | 即时提示，不写入 config，可重选 |
| node 缺失 | splash 错误 + 原生错误对话框，提示安装 Node.js ≥ 22 |
| pnpm 缺失 | 同上，提示 corepack enable pnpm |
| 依赖未装 | 同上，提示先执行 pnpm install |
| 外部服务器就绪 | 跳过检测链，正常打开 |
| 设置保存后新服务器启动失败 | 现有 fail()：错误对话框 + server.log 尾部 + 退出码 1 |
| 重装安装包 | 保留旧 config.json |
| 卸载 | 保留 config.json 与 server.log |

## 5. 测试策略

**单元测试（Rust）**

- `detect.rs`：`is_harness_dir` 正反例（临时目录构造：真标记/假标记/缺文件）；`scan_candidates` 在临时目录树上扫描（命中/跳过/上限 50）；`resolve_from_path` 用模拟 PATH。
- `config.rs`：cwd 空串默认值；`save()` 写回后 `load()` 一致。
- `lib.rs`：`choose_harness_dir` 候选分派（1/多/0 候选）抽成纯函数便于测试。

**手动验证（用户执行）**

- `pnpm tauri build` 产出 NSIS 安装包。
- 全新场景：删 config.json → 启动 → 检测链 → 弹窗 → 选择 → 正常进入。
- 托盘：打开设置、改路径、保存重启、外部服务器场景。
- 重装保留 config、卸载保留 config。

**回归**：现有 22 个测试保持通过，新增测试后全绿。

## 6. 交付物

1. `src-tauri/src/detect.rs`（新）——检测判据、扫描、PATH 解析、环境校验。
2. `src-tauri/src/config.rs`（改）——cwd 默认空串、`save()`。
3. `src-tauri/src/lib.rs`（改）——首启检测链、托盘、设置窗口 handler、保存重启。
4. `src-tauri/nsis/installer.nsi`（新）——NSIS 自定义模板（harness 选择页）。
5. `ui/settings.html`（新）——设置窗口页面。
6. `ui/splash.html`（改）——移除 ⚙ 按钮（设置入口仅托盘）。
7. `tauri.conf.json`（改）——targets `["nsis"]`、NSIS 配置（模板/语言/installMode）。
8. `README.md`（改）——分享说明、安装/配置流程。
9. 本设计文档（`docs/2026-08-15-harness-detection-design.md`）。

## 7. 明确不做（YAGNI）

- 不自动安装 node/pnpm/依赖（只校验提示）。
- 不打包完整运行时。
- 不做代码签名（SmartScreen 提示保留现状，README 说明）。
- 不注入 DSH Web 页面 UI（设置入口仅托盘）。
- 不做多实例保护、自动更新（列为后续工作）。
