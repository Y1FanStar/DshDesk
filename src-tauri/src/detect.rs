// 本模块的检测 API 供首次运行检测链（bootstrap 的 resolve_harness）与设置窗口调用。
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const HARNESS_ROOT_NAME: &str = "@deepseek-ai/dsh-root";
const MAX_CANDIDATES: usize = 50;

/// 用户主目录：Windows 读 `USERPROFILE`，Unix 读 `HOME`；均未设置时返回空路径。
pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    PathBuf::from(home.unwrap_or_default())
}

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

/// 采集候选：对给定根目录的*下一级*子目录逐一判断 harness 标记。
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

/// 浅层扫描候选来源：用户目录下一级、常见开发目录（存在时）下一级、各盘根下一级
/// （盘符扫描仅 Windows）。
pub fn scan_candidates() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let profile = home_dir();
    if !profile.as_os_str().is_empty() {
        roots.push(profile.clone());
        for name in ["dev", "projects", "source", "repos", "workspace"] {
            let p = profile.join(name);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    #[cfg(windows)]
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
    // PATH 分隔符：Windows 为 `;`，Unix 为 `:`（Windows 盘符含 `:`，不能混切）。
    #[cfg(windows)]
    let sep = ';';
    #[cfg(unix)]
    let sep = ':';
    find_harness_in_dirs(path_env.split(sep))
}

/// 在给定目录列表中查找 `dsh` 可执行文件，从其所在目录向上找 harness 仓库根。
/// 与分隔符无关，便于跨平台单测（Windows 上也能用 `:` 分隔的 PATH 验证遍历核心）。
fn find_harness_in_dirs<'a>(dirs: impl Iterator<Item = &'a str>) -> Option<PathBuf> {
    for dir in dirs {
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
    // Windows 上 node/pnpm 常以 .cmd/.bat shim 安装（nvm/npm/corepack），
    // 裸名无法被 CreateProcess 解析，需按扩展名逐一尝试。
    let candidates = [
        name.to_string(),
        format!("{name}.exe"),
        format!("{name}.cmd"),
        format!("{name}.bat"),
    ];
    candidates.iter().any(|candidate| {
        std::process::Command::new(candidate)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// 候选分发结果：直接采用 / 需要用户选择（带默认目录）。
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

#[cfg(test)]
mod tests {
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
    fn find_harness_in_dirs_handles_colon_separated_path() {
        // Unix PATH 用 ':' 分隔；遍历核心与分隔符无关，Windows 上也能验证。
        // 注意：Windows 盘符含 ':'，不能真的按 ':' 切绝对路径，这里直接传
        // "已按 ':' 切分后"的目录列表（等价于 Unix 上 resolve_from_path 的输入）。
        let root = tmp_root("pathcol");
        make_harness(&root);
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("dsh"), "#!/bin/sh\n").unwrap();
        let bin_str = bin.to_str().unwrap();
        let dirs = ["/usr/bin", "/bin", bin_str];
        assert_eq!(find_harness_in_dirs(dirs.into_iter()), Some(root.clone()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn home_dir_matches_platform_env() {
        #[cfg(windows)]
        let expected = std::env::var_os("USERPROFILE");
        #[cfg(unix)]
        let expected = std::env::var_os("HOME");
        if let Some(e) = expected {
            assert_eq!(home_dir(), PathBuf::from(e));
        }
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
        // 若本机无 node/pnpm，跳过 Ok 断言（测试环境有）。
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
}
