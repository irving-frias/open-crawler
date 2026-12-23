use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::sync::Semaphore;

use serde::Serialize;
use tiny_http::{Header, Request, Response, Server, StatusCode};
use tracing::{info, warn};
use uuid::Uuid;

use crate::error::AppError;
use crate::AppState;

pub const DEFAULT_PORT: u16 = 45231;
pub const DEFAULT_TTL_MINUTES: u64 = 15;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Upper bound on concurrent in-flight requests; beyond this the server
/// answers 503 instead of spawning unbounded threads.
const MAX_CONCURRENT_REQUESTS: usize = 16;

#[derive(Debug, Clone, Serialize)]
pub struct TransferInfo {
    pub urls: Vec<String>,
    pub port: u16,
    pub token: String,
    pub expires_in_secs: u64,
    pub file_name: String,
    pub file_size_bytes: u64,
}

/// Runtime state of the one active transfer server. Dropping it flips `stop`
/// so the accept loop exits and the port is released.
pub struct TransferServerState {
    pub path: PathBuf,
    pub token: String,
    pub port: u16,
    pub urls: Vec<String>,
    pub expires_at: SystemTime,
    pub stop: Arc<AtomicBool>,
    _server: Arc<Server>,
}

impl Drop for TransferServerState {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Starts the LAN file server serving `file_path` for `minutes` (default 15).
/// Binds `DEFAULT_PORT`, falling back to an ephemeral port if taken.
///
/// Semaphore: any previously active server is stopped first, so only one
/// transfer server runs at a time and its temp file is cleaned up. When
/// `transfers_dir` is set and `file_path` lives inside it, the file is
/// removed once the server stops.
pub fn start_transfer_server(
    state: &AppState,
    file_path: &Path,
    minutes: u64,
    transfers_dir: Option<&Path>,
) -> Result<TransferInfo, AppError> {
    let _ = stop_transfer_server(state);

    let metadata = std::fs::metadata(file_path)?;
    if !metadata.is_file() {
        return Err(AppError::Crawl(format!(
            "{} is not a file",
            file_path.display()
        )));
    }

    let ttl = if minutes == 0 {
        DEFAULT_TTL_MINUTES
    } else {
        minutes
    };
    let expires_at = SystemTime::now() + Duration::from_secs(ttl * 60);

    let server = match Server::http(("0.0.0.0", DEFAULT_PORT)) {
        Ok(s) => s,
        Err(_) => {
            warn!("Port {DEFAULT_PORT} busy, binding an ephemeral port");
            Server::http(("0.0.0.0", 0))
                .map_err(|e| AppError::Crawl(format!("failed to bind server: {e}")))?
        }
    };
    let port = server
        .server_addr()
        .to_ip()
        .map(|addr| addr.port())
        .unwrap_or(DEFAULT_PORT);

    let token = Uuid::new_v4().simple().to_string();
    let file_name = file_name_of(file_path);
    let file_name_enc = percent_encode(&file_name);

    let urls = lan_urls(port, &token, &file_name_enc);

    let server = Arc::new(server);
    let stop = Arc::new(AtomicBool::new(false));
    let managed = transfers_dir
        .map(|dir| file_path.starts_with(dir))
        .unwrap_or(false);

    {
        let server_loop = server.clone();
        let stop_loop = stop.clone();
        let path_loop = file_path.to_path_buf();
        let token_loop = token.clone();
        let file_name_enc_loop = file_name_enc.clone();
        let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_REQUESTS));
        std::thread::spawn(move || {
            while !stop_loop.load(Ordering::SeqCst) {
                match server_loop.recv_timeout(POLL_INTERVAL) {
                    Ok(Some(request)) => {
                        let Ok(permit) = permits.clone().try_acquire_owned() else {
                            respond_text(request, 503, "Too many requests");
                            continue;
                        };
                        let path = path_loop.clone();
                        let token = token_loop.clone();
                        let file_name_enc = file_name_enc_loop.clone();
                        let stop_req = stop_loop.clone();
                        let expires = expires_at;
                        std::thread::spawn(move || {
                            handle_request(request, path, token, file_name_enc, expires, stop_req);
                            drop(permit);
                        });
                    }
                    Ok(None) => {}
                    Err(e) => {
                        warn!("transfer server recv error: {e}");
                        break;
                    }
                }
            }
            info!("transfer server stopped");
            if managed {
                let _ = std::fs::remove_file(&path_loop);
                info!("cleaned up transfer file {}", path_loop.display());
            }
        });
    }

    {
        let mut slot = state
            .transfer_server
            .lock()
            .map_err(|e| AppError::Crawl(format!("failed to lock transfer server state: {e}")))?;
        *slot = Some(TransferServerState {
            path: file_path.to_path_buf(),
            token: token.clone(),
            port,
            urls: urls.clone(),
            expires_at,
            stop: stop.clone(),
            _server: server,
        });
    }

    info!(
        "Transfer server listening on port {port} serving {} ({} bytes, ttl {ttl}m)",
        file_path.display(),
        metadata.len()
    );

    Ok(TransferInfo {
        urls,
        port,
        token,
        expires_in_secs: ttl * 60,
        file_name,
        file_size_bytes: metadata.len(),
    })
}

/// Stops the active transfer server (no-op if none is running).
pub fn stop_transfer_server(state: &AppState) -> Result<(), AppError> {
    let mut slot = state
        .transfer_server
        .lock()
        .map_err(|e| AppError::Crawl(format!("failed to lock transfer server state: {e}")))?;
    if let Some(active) = slot.take() {
        active.stop.store(true, Ordering::SeqCst);
        info!("Transfer server stopped");
    }
    Ok(())
}

/// Returns the currently active transfer, if any.
pub fn active_transfer(state: &AppState) -> Option<TransferInfo> {
    let slot = state.transfer_server.lock().ok()?;
    let active = slot.as_ref()?;
    let now = SystemTime::now();
    let expired = now > active.expires_at;
    let expires_in_secs = active
        .expires_at
        .duration_since(now)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file_name = active
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file_size_bytes = std::fs::metadata(&active.path)
        .map(|m| m.len())
        .unwrap_or(0);
    (!expired).then_some(TransferInfo {
        urls: active.urls.clone(),
        port: active.port,
        token: active.token.clone(),
        expires_in_secs,
        file_name,
        file_size_bytes,
    })
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "open-crawler.ocproj".to_string())
}

/// Builds the download URLs shown to the sender. The default-route address
/// (what `local_ip()` returns) goes first because it is the most likely one
/// to be reachable; every other non-loopback, non-link-local IPv4 interface
/// is listed too so the sender can pick the address that actually works (e.g.
/// WiFi vs. VPN vs. cellular). `127.0.0.1` is appended last as a self-test.
fn lan_urls(port: u16, token: &str, file_name_enc: &str) -> Vec<String> {
    let dl = |ip: &std::net::Ipv4Addr| format!("http://{ip}:{port}/dl/{token}/{file_name_enc}");

    let mut urls: Vec<String> = Vec::new();
    let push = |ip: &std::net::Ipv4Addr, urls: &mut Vec<String>| {
        let url = dl(ip);
        if !urls.contains(&url) {
            urls.push(url);
        }
    };

    if let Ok(std::net::IpAddr::V4(ip)) = local_ip_address::local_ip() {
        push(&ip, &mut urls);
    }

    if let Ok(ifas) = local_ip_address::list_afinet_netifas() {
        for (_, ip) in ifas {
            if let std::net::IpAddr::V4(v4) = ip {
                if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() {
                    continue;
                }
                push(&v4, &mut urls);
            }
        }
    }

    urls.push(dl(&std::net::Ipv4Addr::LOCALHOST));
    urls
}

fn handle_request(
    request: Request,
    path: PathBuf,
    token: String,
    file_name_enc: String,
    expires_at: SystemTime,
    stop: Arc<AtomicBool>,
) {
    if SystemTime::now() > expires_at {
        stop.store(true, Ordering::SeqCst);
        respond_text(request, 410, "This share has expired");
        return;
    }

    let url = request.url().to_string();
    let path_segment = url.split('?').next().unwrap_or(&url);

    match path_segment {
        "/health" => respond_text(request, 200, "ok"),
        p if p.starts_with("/dl/") => {
            let rest = &p["/dl/".len()..];
            let Some((presented_token, tail)) = rest.split_once('/') else {
                respond_text(request, 404, "Not found");
                return;
            };
            if !constant_time_eq(presented_token.as_bytes(), token.as_bytes()) {
                respond_text(request, 404, "Not found");
                return;
            }
            if tail.is_empty() {
                let ttl_minutes = expires_at
                    .duration_since(SystemTime::now())
                    .map(|d| d.as_secs().div_ceil(60))
                    .unwrap_or(1);
                respond_landing(request, &path, &token, &file_name_enc, ttl_minutes);
            } else if file_tail_matches(tail, &file_name_enc, &path) {
                respond_file(request, &path);
            } else {
                respond_text(request, 404, "Not found");
            }
        }
        // The root path must not reveal the share token; the landing page is
        // only served under the token-scoped `/dl/{token}/` URL.
        _ => respond_text(request, 404, "Not found"),
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= *x ^ *y;
    }
    diff == 0
}

/// Accepts the exact encoded file name or its percent-decoded form (browsers
/// leave some characters unescaped). Rejects any nested path.
fn file_tail_matches(tail: &str, file_name_enc: &str, path: &Path) -> bool {
    if tail.contains('/') {
        return false;
    }
    if tail == file_name_enc {
        return true;
    }
    let file_name = file_name_of(path);
    percent_encoding::percent_decode_str(tail)
        .decode_utf8()
        .map(|decoded| decoded.as_ref() == file_name.as_str())
        .unwrap_or(false)
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn respond_landing(
    request: Request,
    path: &Path,
    token: &str,
    file_name_enc: &str,
    ttl_minutes: u64,
) {
    let file_name = file_name_of(path);
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let size_mb = size as f64 / (1024.0 * 1024.0);
    let size_label = if size_mb >= 1.0 {
        format!("{size_mb:.1} MB")
    } else {
        format!("{} KB", size / 1024)
    };
    let url = format!("/dl/{token}/{file_name_enc}");
    let expiry_label = if ttl_minutes == 1 {
        "expires in 1 minute".to_string()
    } else {
        format!("expires in {ttl_minutes} minutes")
    };
    let file_name_html = escape_html(&file_name);
    let url_html = escape_html(&url);
    let size_html = escape_html(&size_label);

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Open Crawler transfer</title>
<style>
  body {{ font-family: system-ui, sans-serif; background:#1e1e2e; color:#e0e0e0;
         display:flex; align-items:center; justify-content:center; min-height:100vh; margin:0; }}
  .card {{ background:#2e3440; padding:2.5rem; border-radius:16px; max-width:420px;
          text-align:center; box-shadow:0 8px 30px rgba(0,0,0,.4); }}
  h1 {{ margin:0 0 .5rem; font-size:1.4rem; }}
  p {{ color:#a8b3c5; margin:.25rem 0; }}
  .btn {{ display:inline-block; margin-top:1.5rem; background:#5e81ac; color:#fff;
         text-decoration:none; padding:.8rem 1.6rem; border-radius:10px; font-weight:600; }}
  .meta {{ margin-top:1rem; font-size:.85rem; color:#7f8ea3; }}
</style>
</head>
<body>
  <div class="card">
    <h1>{file_name_html}</h1>
    <p>{size_html}</p>
    <a class="btn" href="{url_html}">Download package</a>
    <p class="meta">Sent from Open Crawler · {expiry_label}</p>
  </div>
</body>
</html>"#
    );
    respond_html(request, 200, &html);
}

fn respond_file(request: Request, path: &Path) {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return respond_text(request, 500, "Cannot read file"),
    };
    let file_name: String = file_name_of(path)
        .chars()
        .map(|c| match c {
            '"' | '\r' | '\n' => '_',
            _ => c,
        })
        .collect();

    let mut response = Response::from_file(file);
    let disposition = format!("attachment; filename=\"{file_name}\"");
    if let Ok(h) = Header::from_bytes("Content-Disposition", disposition.as_str()) {
        response = response.with_header(h);
    }
    if let Ok(h) = Header::from_bytes("Content-Type", "application/octet-stream") {
        response = response.with_header(h);
    }
    for (name, value) in [
        ("X-Content-Type-Options", "nosniff"),
        ("Cache-Control", "no-store"),
    ] {
        if let Ok(h) = Header::from_bytes(name, value) {
            response = response.with_header(h);
        }
    }
    let _ = request.respond(response);
}

fn text_headers() -> Vec<Header> {
    [
        ("Content-Type", "text/plain; charset=utf-8"),
        ("X-Content-Type-Options", "nosniff"),
        ("Cache-Control", "no-store"),
    ]
    .into_iter()
    .filter_map(|(name, value)| Header::from_bytes(name, value).ok())
    .collect()
}

fn respond_text(request: Request, status: u16, body: &str) {
    let mut response = Response::from_string(body.to_string()).with_status_code(StatusCode(status));
    for header in text_headers() {
        response = response.with_header(header);
    }
    let _ = request.respond(response);
}

fn respond_html(request: Request, status: u16, body: &str) {
    let mut response = Response::from_string(body.to_string()).with_status_code(StatusCode(status));
    for (name, value) in [
        ("Content-Type", "text/html; charset=utf-8"),
        ("X-Content-Type-Options", "nosniff"),
        ("Cache-Control", "no-store"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        if let Ok(header) = Header::from_bytes(name, value) {
            response = response.with_header(header);
        }
    }
    let _ = request.respond(response);
}

fn percent_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::num::NonZeroUsize;
    use std::sync::Mutex as StdMutex;
    use tokio::sync::RwLock;

    fn test_state() -> AppState {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let cache: lru::LruCache<crate::ResultsCacheKey, (Vec<crate::models::CrawlResult>, u32)> =
            lru::LruCache::new(NonZeroUsize::new(64).unwrap());

        AppState {
            db: StdMutex::new(conn),
            crawls: Arc::new(RwLock::new(HashMap::new())),
            seo_audits: Arc::new(RwLock::new(HashMap::new())),
            extractions: Arc::new(RwLock::new(HashMap::new())),
            recrawls: Arc::new(RwLock::new(HashMap::new())),
            results_cache: Arc::new(StdMutex::new(cache)),
            transfer_server: StdMutex::new(None),
        }
    }

    fn http_get(addr: &str, path: &str) -> (u16, String) {
        let (status, _, body) = http_get_full(addr, path);
        (status, body)
    }

    fn http_get_full(addr: &str, path: &str) -> (u16, String, String) {
        let mut stream = std::net::TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();

        let mut header_done = false;
        let mut header = Vec::new();
        let mut byte = [0u8; 1];
        while !header_done {
            match stream.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => header.push(byte[0]),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    break;
                }
                Err(e) => panic!("read header failed: {e}"),
            }
            if header.len() >= 4 && &header[header.len() - 4..] == b"\r\n\r\n" {
                header_done = true;
            }
        }

        let head = String::from_utf8_lossy(&header).to_string();
        let status = head
            .lines()
            .next()
            .unwrap_or("")
            .split(' ')
            .nth(1)
            .unwrap_or("0")
            .parse()
            .unwrap_or(0);

        let content_length = head
            .lines()
            .find_map(|l| {
                let l = l.trim_end_matches('\r');
                let (k, v) = l.split_once(':')?;
                (k.eq_ignore_ascii_case("content-length"))
                    .then(|| v.trim().parse::<usize>().ok())?
            })
            .unwrap_or(0);

        let mut body = vec![0u8; content_length];
        let mut read_total = 0;
        while read_total < content_length {
            match stream.read(&mut body[read_total..]) {
                Ok(0) => break,
                Ok(n) => read_total += n,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    break;
                }
                Err(e) => panic!("read body failed: {e}"),
            }
        }
        body.truncate(read_total);
        (status, head, String::from_utf8_lossy(&body).to_string())
    }

    #[test]
    fn test_transfer_server_serves_file_and_health() {
        let dir = std::env::temp_dir().join(format!("oc-transfer-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pkg.ocproj");
        std::fs::write(&path, b"package-data").unwrap();

        let state = test_state();
        let info = start_transfer_server(&state, &path, 1, None).unwrap();
        assert_eq!(info.file_size_bytes, 12);
        assert!(!info.urls.is_empty());
        assert!(info
            .urls
            .iter()
            .any(|u| u.contains("127.0.0.1") && u.contains(&info.token)));
        assert_eq!(
            info.urls.len(),
            info.urls
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
        );

        let addr = format!("127.0.0.1:{}", info.port);

        let (status, body) = http_get(&addr, "/health");
        assert_eq!(status, 200);
        assert_eq!(body.trim(), "ok");

        let (status, body) = http_get(&addr, &format!("/dl/{}/pkg.ocproj", info.token));
        assert_eq!(status, 200);
        assert_eq!(body.trim(), "package-data");

        let (status, _) = http_get(&addr, "/dl/wrong-token/x");
        assert_eq!(status, 404);

        // Root must not expose the share token; landing lives under /dl/{token}/.
        let (status, body) = http_get(&addr, "/");
        assert_eq!(status, 404);
        assert!(!body.contains(&info.token));

        let (status, headers, body) = http_get_full(&addr, &format!("/dl/{}/", info.token));
        assert_eq!(status, 200);
        assert!(headers.to_lowercase().contains("content-type: text/html"));
        assert!(headers
            .to_lowercase()
            .contains("x-content-type-options: nosniff"));
        assert!(headers.to_lowercase().contains("cache-control: no-store"));
        assert!(headers
            .to_lowercase()
            .contains("referrer-policy: no-referrer"));
        assert!(body.contains("pkg.ocproj"));
        assert!(body.contains(&format!("/dl/{}/pkg.ocproj", info.token)));

        // Only exact package paths are served; nested/extra paths are 404.
        let (status, _) = http_get(&addr, &format!("/dl/{}/extra/path", info.token));
        assert_eq!(status, 404);
        let (status, _) = http_get(&addr, &format!("/dl/{}/pkg.ocproj/more", info.token));
        assert_eq!(status, 404);
        let (status, _) = http_get(&addr, &format!("/dl/{}", info.token));
        assert_eq!(status, 404);
        // Query strings are ignored when routing.
        let (status, body) = http_get(&addr, &format!("/dl/{}/pkg.ocproj?dl=1", info.token));
        assert_eq!(status, 200);
        assert_eq!(body.trim(), "package-data");

        let active = active_transfer(&state).unwrap();
        assert_eq!(active.token, info.token);
        assert_eq!(active.port, info.port);
        assert!(active.expires_in_secs > 0);

        stop_transfer_server(&state).unwrap();
        assert!(active_transfer(&state).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_transfer_server_restart_cleans_previous_file() {
        let dir = std::env::temp_dir().join(format!("oc-transfer-restart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("first.ocproj");
        std::fs::write(&first, b"one").unwrap();
        let second = dir.join("second.ocproj");
        std::fs::write(&second, b"two").unwrap();

        let state = test_state();

        let info1 = start_transfer_server(&state, &first, 1, Some(&dir)).unwrap();
        let addr = format!("127.0.0.1:{}", info1.port);
        let (status, body) = http_get(&addr, &format!("/dl/{}/first.ocproj", info1.token));
        assert_eq!(status, 200);
        assert_eq!(body.trim(), "one");

        // Starting a second server must stop the first one and drop its file.
        let info2 = start_transfer_server(&state, &second, 1, Some(&dir)).unwrap();
        assert_ne!(info2.token, info1.token);

        // The old server must be gone and its temp file cleaned up.
        let mut deadline = 0;
        while std::fs::metadata(&first).is_ok() && deadline < 50 {
            std::thread::sleep(Duration::from_millis(50));
            deadline += 1;
        }
        assert!(
            std::fs::metadata(&first).is_err(),
            "previous transfer file must be removed on restart"
        );
        assert!(std::fs::metadata(&second).is_ok());

        let addr2 = format!("127.0.0.1:{}", info2.port);
        let (status, body) = http_get(&addr2, &format!("/dl/{}/second.ocproj", info2.token));
        assert_eq!(status, 200);
        assert_eq!(body.trim(), "two");

        stop_transfer_server(&state).unwrap();
        let mut deadline = 0;
        while std::fs::metadata(&second).is_ok() && deadline < 50 {
            std::thread::sleep(Duration::from_millis(50));
            deadline += 1;
        }
        assert!(
            std::fs::metadata(&second).is_err(),
            "served file must be removed on stop"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn escape_html_escapes_special_characters() {
        assert_eq!(
            escape_html(r#"<script>alert("x") & 'y'</script>"#),
            "&lt;script&gt;alert(&quot;x&quot;) &amp; &#39;y&#39;&lt;/script&gt;"
        );
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }

    #[cfg(unix)]
    #[test]
    fn landing_page_escapes_file_name() {
        let dir = std::env::temp_dir().join(format!("oc-transfer-xss-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("evil<script>.ocproj");
        std::fs::write(&path, b"data").unwrap();

        let state = test_state();
        let info = start_transfer_server(&state, &path, 1, None).unwrap();
        let addr = format!("127.0.0.1:{}", info.port);

        let (status, headers, body) = http_get_full(&addr, &format!("/dl/{}/", info.token));
        assert_eq!(status, 200);
        assert!(headers.to_lowercase().contains("content-type: text/html"));
        assert!(body.contains("evil&lt;script&gt;.ocproj"));
        assert!(!body.contains("<script>"));
        // The href must stay percent-encoded.
        assert!(body.contains("evil%3Cscript%3E.ocproj"));

        stop_transfer_server(&state).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
