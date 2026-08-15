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
            cwd: String::new(),
            ready_timeout_ms: 60_000,
        }
    }
}

/// 配置目录：exe 所在目录（可写时，便携模式），否则平台用户配置目录下的
/// `dsh-desktop`（Windows `%APPDATA%`；macOS `~/Library/Application Support`；
/// 其他 Unix `~/.config`）。
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        if is_writable(&dir) {
            return dir;
        }
    }
    #[cfg(windows)]
    let base = std::env::var("APPDATA").unwrap_or_default();
    #[cfg(target_os = "macos")]
    let base = std::env::var("HOME")
        .map(|home| format!("{home}/Library/Application Support"))
        .unwrap_or_default();
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var("HOME")
        .map(|home| format!("{home}/.config"))
        .unwrap_or_default();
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

impl Config {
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
        assert_eq!(cfg.cwd, "");
        assert_eq!(cfg.ready_timeout_ms, 60_000);
    }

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
