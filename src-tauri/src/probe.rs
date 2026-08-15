use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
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

/// 对 url 发起一次 `GET /`（Connection: close），返回状态码；连接/读取失败返回 None。
fn http_get_status(url: &str) -> Option<u16> {
    let (host, port) = parse_http_url(url)?;
    let addr = (host.as_str(), port).to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(CONNECT_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(CONNECT_TIMEOUT)).ok()?;
    let host_header = if port == 80 { host.clone() } else { format!("{host}:{port}") };
    stream
        .write_all(
            format!("GET / HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    line.split_whitespace().nth(1)?.parse::<u16>().ok()
}

/// 服务器就绪：HTTP GET 返回 2xx/3xx。仅用 TCP 会过早判定就绪——harness 的
/// `webServer` 先 `listen()` 再异步注册 fallback 路由，期间 `/` 返回 404。
pub fn is_ready(url: &str) -> bool {
    matches!(http_get_status(url), Some(code) if (200..400).contains(&code))
}

/// 日志中出现 harness 的就绪行（`dsh web: http://...`）。该行只在 Loader 树
/// 完全结算后打印（web-app 与 URL 行共用同一个结算门），因此它是"客户端插件图
/// 已完整"的可靠信号：GET 200 只代表 fallback 路由已挂载，冷启动期间
/// `window.__DSH_BOOT__` 的插件图仍在按服务器端 fiber 到达顺序增量补齐，
/// 缺提供方（connection/typert/api-remotes/locale 等）时 Web 引导的一次性
/// 激活扫描会以 "N entries did not activate: pending" 失败。
/// 只读日志末尾 64 KiB，避免大日志下每次轮询全量读盘。
pub fn log_has_ready_line(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = len.saturating_sub(64 * 1024);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return false;
    }
    String::from_utf8_lossy(&buf).contains("dsh web: http")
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// 启动一个单连接 HTTP 服务，返回给定状态行；返回其监听端口。
    fn http_responder(status_line: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    format!("{status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                );
            }
        });
        port
    }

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
    fn ready_when_http_200() {
        let port = http_responder("HTTP/1.1 200 OK");
        assert!(is_ready(&format!("http://127.0.0.1:{port}")));
    }

    #[test]
    fn not_ready_when_http_404() {
        // TCP 已监听但 fallback 路由尚未注册时 harness 返回 404——绝不能判为就绪。
        let port = http_responder("HTTP/1.1 404 Not Found");
        assert!(!is_ready(&format!("http://127.0.0.1:{port}")));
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
