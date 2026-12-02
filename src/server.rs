//! The local 127.0.0.1 server behind the "Open in Explorer" buttons.

use super::*;

// ───────────────────────── local server ─────────────────────────

/// Serves the report on 127.0.0.1 so "Open in Explorer" can work. Only folders listed in the
/// report can be opened, and only with the page's random token. Runs until the window is closed.
pub(crate) fn serve(report: &Value, open_map: Vec<(String, bool)>, open_browser: bool, l: &Lang) -> i32 {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Arc;
    let token = random_token();
    let page = Arc::new(render_html(report, &token).into_bytes());
    let open_map = Arc::new(open_map);
    let srv = match TcpListener::bind("127.0.0.1:0") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", l.t("cli", "server_failed", &[("err", &e.to_string())]));
            return 1;
        }
    };
    let port = srv.local_addr().map(|a| a.port()).unwrap_or(0);
    let url = format!("http://127.0.0.1:{}/", port);
    let key = if open_browser { "server_url" } else { "server_url_manual" };
    println!("\n{}", l.t("cli", key, &[("url", &url)]));
    println!("{}", l.s("cli", "server_keep"));
    println!("{}\n", l.s("cli", "server_close"));
    let _ = std::io::stdout().flush();
    if open_browser {
        shell_open(&url);
    }
    // The window need not stay open forever: after IDLE without a request the server stops and
    // says so; the report's "Open in Explorer" buttons then copy the path instead.
    const IDLE: std::time::Duration = std::time::Duration::from_secs(30 * 60);
    let _ = srv.set_nonblocking(true);
    let mut last = Instant::now();
    loop {
        let stream = match srv.accept() {
            Ok((s, _)) => s,
            Err(_) => {
                if last.elapsed() >= IDLE {
                    println!("{}", l.t("cli", "server_idle", &[("min", &(IDLE.as_secs() / 60).to_string())]));
                    return 0;
                }
                // nothing yet (or accept() failed): wait a little instead of spinning
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            }
        };
        last = Instant::now();
        let _ = stream.set_nonblocking(false);
        let (page, open_map, token) = (page.clone(), open_map.clone(), token.clone());
        std::thread::spawn(move || {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(10)));
            // at most 64 KB per request, including the first line
            let mut rd = BufReader::new(std::io::Read::take(match s.try_clone() { Ok(c) => c, Err(_) => return }, 64 * 1024));
            let mut line = String::new();
            if rd.read_line(&mut line).is_err() {
                return;
            }
            let mut headers: HashMap<String, String> = HashMap::new();
            let mut total = line.len();
            loop {
                let mut h = String::new();
                match rd.read_line(&mut h) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => total += n,
                }
                if total > 64 * 1024 {
                    return;
                }
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let (code, ctype, body) = handle_request(&line, &headers, port, &token, &page, &open_map, true);
            let reason = match code { 200 => "OK", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 500 => "Internal Server Error", _ => "Not Implemented" };
            let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", code, reason, ctype, body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body);
            let _ = s.flush();
        });
    }
}

/// One HTTP request → (status, content type, body). `act` = false only reports what would be opened (tests).
pub(crate) fn handle_request(line: &str, headers: &HashMap<String, String>, port: u16, token: &str, page: &[u8], open_map: &[(String, bool)], act: bool) -> (u16, &'static str, Vec<u8>) {
    const TEXT: &str = "text/plain; charset=utf-8";
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if method != "GET" {
        return (501, TEXT, b"unsupported method".to_vec());
    }
    // protects against DNS rebinding
    if headers.get("host").map(|h| h.as_str()) != Some(format!("127.0.0.1:{}", port).as_str()) {
        return (403, TEXT, b"forbidden".to_vec());
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path == "/" || path == "/index.html" {
        return (200, "text/html; charset=utf-8", page.to_vec());
    }
    if path != "/open" {
        return (404, TEXT, b"not found".to_vec());
    }
    if token.is_empty() || headers.get("x-token").map(|t| t.as_str()) != Some(token) {
        return (403, TEXT, b"forbidden".to_vec());
    }
    let oid = query.split('&').find_map(|kv| kv.strip_prefix("oid=")).unwrap_or("0");
    let Ok(oid) = oid.trim().parse::<usize>() else { return (400, TEXT, b"bad id".to_vec()) };
    let Some((p, is_file)) = oid.checked_sub(1).and_then(|i| open_map.get(i)) else { return (404, TEXT, b"unknown id".to_vec()) };
    if !act {
        return (200, TEXT, p.as_bytes().to_vec());
    }
    let ok = if *is_file || !Path::new(p).is_dir() {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p)).spawn().is_ok()
    } else {
        shell_open(p)
    };
    if ok { (200, TEXT, b"ok".to_vec()) } else { (500, TEXT, b"could not open".to_vec()) }
}
