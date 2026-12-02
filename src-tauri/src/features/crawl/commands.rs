use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use crate::crawler::engine::{CrawlEngine, CrawlSink};
use crate::error::AppError;
use crate::features::{with_repo, with_repo_arc};
use crate::models::{CrawlConfig, CrawlProgress};
use crate::seo::site::{parse_sitemap, SitemapDoc};
use crate::{AppState, CrawlState};

#[tauri::command]
pub async fn check_resumable_crawl(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Option<serde_json::Value>, AppError> {
    with_repo(&state, move |repo| {
        match repo.get_interrupted_session(&project_id)? {
            Some(session) => {
                let queue_count = repo.load_queue(&session.id)?.len() as u32;
                Ok(Some(serde_json::json!({
                    "session_id": session.id,
                    "pages_crawled": session.pages_crawled,
                    "errors": session.errors,
                    "elapsed_secs": session.elapsed_secs,
                    "queue_remaining": queue_count,
                })))
            }
            None => Ok(None),
        }
    })
    .await
}

#[tauri::command]
pub async fn get_last_crawl_config(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Option<CrawlConfig>, AppError> {
    with_repo(&state, move |repo| {
        repo.get_latest_session_config(&project_id)
    })
    .await
}

#[tauri::command]
pub async fn start_crawl(
    app: AppHandle,
    state: State<'_, Arc<RwLock<AppState>>>,
    config: CrawlConfig,
    project_id: String,
    resume: bool,
) -> Result<(), AppError> {
    start_crawl_internal(app, state.inner().clone(), config, &project_id, resume).await
}

/// Shared crawl-launch path used by the `start_crawl` command and the cron
/// scheduler. Registers the crawl in `AppState.crawls`, emits `crawl-started`
/// and spawns the engine on the background runtime. `resume` decides whether
/// an interrupted session is restored (`true`) or discarded for a fresh
/// start (`false`); the engine used to auto-resume unconditionally, so a
/// "fresh" start silently resumed the old queue.
pub(crate) async fn start_crawl_internal(
    app: AppHandle,
    state: Arc<RwLock<AppState>>,
    mut config: CrawlConfig,
    project_id: &str,
    resume: bool,
) -> Result<(), AppError> {
    info!(
        "start_crawl called for project: {} with config: {:?}",
        project_id, config
    );

    // Check if already running for this project
    {
        let state_read = state.read().await;
        let crawls = state_read.crawls.read().await;
        if crawls.contains_key(project_id) {
            return Err(AppError::Crawl(format!(
                "Crawl already running for project: {}",
                project_id
            )));
        }
    }

    // Create cancellation token
    let token = tokio_util::sync::CancellationToken::new();

    // Initial progress
    let progress = CrawlProgress {
        project_id: project_id.to_string(),
        urls_crawled: 0,
        urls_queued: config.seed_urls.len() as u32,
        current_url: String::new(),
        errors: 0,
        elapsed_secs: 0,
        errors_4xx: 0,
        errors_5xx: 0,
        errors_timeout: 0,
        current_depth: 0,
        last_error: None,
        retrying: None,
        retries_total: 0,
    };

    // Store crawl state
    {
        let state_write = state.write().await;
        let mut crawls = state_write.crawls.write().await;
        crawls.insert(
            project_id.to_string(),
            CrawlState {
                cancellation: token.clone(),
                progress: progress.clone(),
            },
        );
    }

    // Set project_id on config
    config.project_id = Some(project_id.to_string());

    // Emit started event
    let _ = app.emit(
        "crawl-started",
        serde_json::json!({
            "project_id": project_id,
            "seed_urls": &config.seed_urls,
        }),
    );

    // Start crawl in background
    let state_clone = state.clone();
    let sink = Arc::new(CrawlSink::Tauri(Arc::new(app.clone())));
    let app_for_error = app.clone();
    let project_id_clone = project_id.to_string();
    let http_client = app.state::<reqwest::Client>().inner().clone();

    tokio::spawn(async move {
        let mut engine = CrawlEngine::new();
        engine.set_config(config);
        engine.set_http_client(http_client);

        let result = engine
            .start(sink, state_clone.clone(), token, &project_id_clone, resume)
            .await;

        if let Err(e) = result {
            error!("Crawl failed for project {}: {}", project_id_clone, e);
            let _ = app_for_error.emit(
                "crawl-error",
                serde_json::json!({
                    "project_id": &project_id_clone,
                    "error": e.to_string(),
                }),
            );
        }

        // Remove crawl state
        {
            let state_write = state_clone.write().await;
            let mut crawls = state_write.crawls.write().await;
            crawls.remove(&project_id_clone);
        }
    });

    Ok(())
}

/// Register a crawl in `AppState.crawls` (shared by the headless launchers).
/// Fails when a crawl is already running for the project. Sets
/// `config.project_id` and returns the cancellation token.
async fn register_crawl(
    state: &Arc<RwLock<AppState>>,
    config: &mut CrawlConfig,
    project_id: &str,
) -> Result<CancellationToken, AppError> {
    {
        let state_read = state.read().await;
        let crawls = state_read.crawls.read().await;
        if crawls.contains_key(project_id) {
            return Err(AppError::Crawl(format!(
                "Crawl already running for project: {project_id}"
            )));
        }
    }
    let token = CancellationToken::new();
    let progress = CrawlProgress {
        project_id: project_id.to_string(),
        urls_crawled: 0,
        urls_queued: (config.seed_urls.len() + config.url_list.len()) as u32,
        current_url: String::new(),
        errors: 0,
        elapsed_secs: 0,
        errors_4xx: 0,
        errors_5xx: 0,
        errors_timeout: 0,
        current_depth: 0,
        last_error: None,
        retrying: None,
        retries_total: 0,
    };
    {
        let state_write = state.write().await;
        let mut crawls = state_write.crawls.write().await;
        crawls.insert(
            project_id.to_string(),
            CrawlState {
                cancellation: token.clone(),
                progress,
            },
        );
    }
    config.project_id = Some(project_id.to_string());
    Ok(token)
}

async fn deregister_crawl(state: &Arc<RwLock<AppState>>, project_id: &str) {
    let state_write = state.write().await;
    let mut crawls = state_write.crawls.write().await;
    crawls.remove(project_id);
}

/// Headless crawl launch (MCP server): same engine path as
/// `start_crawl_internal`, but without Tauri events — progress goes to the
/// log via `CrawlSink::Headless`. Returns immediately after spawning; the
/// crawl stays visible in `AppState.crawls` until it finishes.
pub async fn start_crawl_headless(
    state: Arc<RwLock<AppState>>,
    mut config: CrawlConfig,
    project_id: &str,
    resume: bool,
) -> Result<(), AppError> {
    let token = register_crawl(&state, &mut config, project_id).await?;
    let state_clone = state.clone();
    let project_id_clone = project_id.to_string();
    let proxy = config.proxy.clone();
    tokio::spawn(async move {
        let mut engine = CrawlEngine::new();
        engine.set_config(config);
        // Headless crawls had no shared HTTP client, so the engine skipped
        // the site-resource audit (robots.txt / sitemap.xml / llms.txt were
        // silently absent from every MCP/CLI crawl). Build one here so
        // `fetch_and_parse` runs `audit_page_with_site`.
        if let Ok(builder) = crate::crawler::client_with_proxy(proxy.as_ref()) {
            if let Ok(http_client) = builder.build() {
                engine.set_http_client(http_client);
            }
        }
        let result = engine
            .start(
                Arc::new(CrawlSink::Headless),
                state_clone.clone(),
                token,
                &project_id_clone,
                resume,
            )
            .await;
        if let Err(e) = result {
            error!("Crawl failed for project {}: {}", project_id_clone, e);
        }
        deregister_crawl(&state_clone, &project_id_clone).await;
    });
    Ok(())
}

/// Headless crawl run to completion (CLI `--config` mode): drives the engine
/// inline instead of spawning, then returns `(pages_crawled, elapsed_secs)`.
pub async fn run_crawl_blocking(
    state: Arc<RwLock<AppState>>,
    mut config: CrawlConfig,
    project_id: &str,
    resume: bool,
) -> Result<(u32, u64), AppError> {
    let token = register_crawl(&state, &mut config, project_id).await?;
    let started = std::time::Instant::now();
    let proxy = config.proxy.clone();
    let mut engine = CrawlEngine::new();
    engine.set_config(config);
    // Same as start_crawl_headless: without a shared client the engine
    // skips the site-resource audit (see above).
    if let Ok(builder) = crate::crawler::client_with_proxy(proxy.as_ref()) {
        if let Ok(http_client) = builder.build() {
            engine.set_http_client(http_client);
        }
    }
    let result = engine
        .start(
            Arc::new(CrawlSink::Headless),
            state.clone(),
            token,
            project_id,
            resume,
        )
        .await;
    deregister_crawl(&state, project_id).await;
    result?;
    let project_id_owned = project_id.to_string();
    let pages = with_repo_arc(&state, move |repo| repo.count_pages(&project_id_owned)).await?;
    Ok((pages, started.elapsed().as_secs()))
}

#[tauri::command]
pub async fn stop_crawl(
    app: AppHandle,
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<(), AppError> {
    info!("stop_crawl called for project: {}", project_id);

    let state = state.inner().clone();
    let state_write = state.write().await;
    let mut crawls = state_write.crawls.write().await;

    if let Some(crawl_state) = crawls.remove(&project_id) {
        drop(crawls);
        drop(state_write);
        crawl_state.cancellation.cancel();
        info!("Crawl cancellation signal sent for project: {}", project_id);
        let _ = app.emit(
            "crawl-stopped",
            serde_json::json!({ "project_id": &project_id }),
        );
    } else {
        warn!("No crawl running for project: {}", project_id);
    }

    Ok(())
}

#[tauri::command]
pub async fn get_crawl_status(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Option<CrawlProgress>, AppError> {
    let state = state.inner().clone();
    let state_read = state.read().await;
    let crawls = state_read.crawls.read().await;
    let progress = crawls.get(&project_id).map(|s| s.progress.clone());
    Ok(progress)
}

#[tauri::command]
pub async fn get_running_crawls(
    state: State<'_, Arc<RwLock<AppState>>>,
) -> Result<Vec<String>, AppError> {
    let state = state.inner().clone();
    let state_read = state.read().await;
    let crawls = state_read.crawls.read().await;
    Ok(crawls.keys().cloned().collect())
}

/// Probes whether JavaScript rendering can run on this machine, without
/// launching a browser. The UI calls this to enable/disable the JS-rendering
/// toggle (and to show why it is unavailable).
#[tauri::command]
pub async fn check_js_rendering_available(
) -> Result<crate::crawler::fetcher::JsAvailability, AppError> {
    Ok(crate::crawler::fetcher::check_js_availability())
}

// --- T54: modo lista desde sitemap -------------------------------------

/// Maximum URLs returned from one sitemap resolution (same cap as T4's
/// sitemap generation): beyond it the result is truncated.
pub const MAX_SITEMAP_URLS: usize = 50_000;
/// Maximum child sitemaps followed from a `sitemapindex`.
pub const MAX_SITEMAP_FILES: usize = 10;
/// Maximum index depth followed (the root sitemap is depth 0).
const MAX_SITEMAP_DEPTH: usize = 2;

/// Result of resolving a sitemap URL into the list of URLs it covers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SitemapResolveResult {
    pub urls: Vec<String>,
    /// Sitemap documents actually fetched (root + children).
    pub sitemaps: u32,
    /// True when the sitemap held more than `MAX_SITEMAP_URLS` URLs: only
    /// the first `MAX_SITEMAP_URLS` are returned.
    pub truncated: bool,
}

/// Resolves a sitemap URL into its URL list (T54): downloads the sitemap
/// (following a `sitemapindex` up to `MAX_SITEMAP_FILES` children and
/// `MAX_SITEMAP_DEPTH` deep) and returns the `<loc>` URLs, http(s) only,
/// deduplicated, in sitemap order, capped at `MAX_SITEMAP_URLS`.
///
/// Errors are in Spanish: the frontend shows them in a toast verbatim
/// (see `AppError::Sitemap`). A sitemap that yields no usable URL is an
/// error, never a silent empty list.
#[tauri::command]
pub async fn resolve_sitemap_urls(
    app: AppHandle,
    sitemap_url: String,
) -> Result<SitemapResolveResult, AppError> {
    let client = app.state::<reqwest::Client>().inner().clone();
    resolve_sitemap_urls_with_transport(
        move |url| {
            let client = client.clone();
            async move {
                let resp = client
                    .get(&url)
                    .timeout(std::time::Duration::from_secs(30))
                    .send()
                    .await
                    .map_err(|e| {
                        AppError::Sitemap(format!("No se pudo descargar el sitemap: {e}"))
                    })?;
                let status = resp.status().as_u16();
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| AppError::Sitemap(format!("No se pudo leer el sitemap: {e}")))?
                    .to_vec();
                Ok((status, bytes))
            }
        },
        &sitemap_url,
    )
    .await
}

fn is_http_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "http" || u.scheme() == "https")
}

/// Decodes one fetched sitemap document: gunzips `.xml.gz` payloads
/// (detected by the gzip magic bytes, whatever the URL or content type)
/// and requires UTF-8 text.
fn decode_sitemap_bytes(bytes: &[u8]) -> Result<String, AppError> {
    let raw: Vec<u8> = if bytes.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read;
        let mut decoder = flate2::read::GzDecoder::new(bytes);
        let mut out = Vec::new();
        decoder.read_to_end(&mut out).map_err(|e| {
            AppError::Sitemap(format!("No se pudo descomprimir el sitemap (.gz): {e}"))
        })?;
        out
    } else {
        bytes.to_vec()
    };
    String::from_utf8(raw)
        .map_err(|_| AppError::Sitemap("El sitemap no es texto UTF-8 válido.".to_string()))
}

async fn resolve_sitemap_urls_with_transport<F, Fut>(
    transport: F,
    sitemap_url: &str,
) -> Result<SitemapResolveResult, AppError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<(u16, Vec<u8>), AppError>>,
{
    let parsed = url::Url::parse(sitemap_url)
        .map_err(|_| AppError::Sitemap(format!("URL de sitemap inválida: {sitemap_url}")))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(AppError::Sitemap(format!(
            "URL de sitemap inválida: {sitemap_url} (solo http/https)"
        )));
    }

    let mut urls: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut sitemaps: u32 = 0;
    let mut truncated = false;
    let mut children_followed = 0usize;
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    queue.push_back((sitemap_url.to_string(), 0));

    'outer: while let Some((url, depth)) = queue.pop_front() {
        let (status, bytes) = transport(url.clone()).await?;
        if status != 200 {
            return Err(AppError::Sitemap(format!(
                "No se pudo descargar el sitemap (HTTP {status}): {url}"
            )));
        }
        let text = decode_sitemap_bytes(&bytes)?;
        let doc = parse_sitemap(&text)
            .map_err(|e| AppError::Sitemap(format!("El sitemap no es XML válido: {e}")))?;
        sitemaps += 1;
        match doc {
            SitemapDoc::Urlset(locs) => {
                for loc in locs {
                    if !is_http_url(&loc) || !seen.insert(loc.clone()) {
                        continue;
                    }
                    urls.push(loc);
                    if urls.len() >= MAX_SITEMAP_URLS {
                        truncated = true;
                        break 'outer;
                    }
                }
            }
            SitemapDoc::Index(locs) => {
                for loc in locs {
                    if depth >= MAX_SITEMAP_DEPTH || children_followed >= MAX_SITEMAP_FILES {
                        continue;
                    }
                    children_followed += 1;
                    queue.push_back((loc, depth + 1));
                }
            }
            SitemapDoc::Other => {
                return Err(AppError::Sitemap(format!(
                    "La URL no es un sitemap (no es un urlset ni un índice): {url}"
                )));
            }
        }
    }

    if urls.is_empty() {
        return Err(AppError::Sitemap(
            "El sitemap no contiene ninguna URL.".to_string(),
        ));
    }
    Ok(SitemapResolveResult {
        urls,
        sitemaps,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    fn urlset_xml(urls: &[&str]) -> Vec<u8> {
        let mut s = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#,
        );
        for u in urls {
            s.push_str(&format!("<url><loc>{u}</loc></url>"));
        }
        s.push_str("</urlset>");
        s.into_bytes()
    }

    fn index_xml(children: &[&str]) -> Vec<u8> {
        let mut s = String::from("<sitemapindex>");
        for c in children {
            s.push_str(&format!("<sitemap><loc>{c}</loc></sitemap>"));
        }
        s.push_str("</sitemapindex>");
        s.into_bytes()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    /// Transport that serves canned (status, bytes) per URL.
    type TestTransport = dyn Fn(
            String,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<(u16, Vec<u8>), AppError>> + Send>,
        > + Send;

    fn map_transport(map: HashMap<String, (u16, Vec<u8>)>) -> Box<TestTransport> {
        let map = Arc::new(Mutex::new(map));
        Box::new(move |url: String| {
            let map = map.clone();
            Box::pin(async move {
                map.lock()
                    .unwrap()
                    .get(&url)
                    .cloned()
                    .ok_or_else(|| AppError::Sitemap(format!("URL no servida en el test: {url}")))
            })
        })
    }

    #[tokio::test]
    async fn urlset_returns_locs_in_order() {
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/sitemap.xml".to_string(),
            (
                200,
                urlset_xml(&[
                    "https://example.com/",
                    "https://example.com/a",
                    "https://example.com/b",
                ]),
            ),
        );
        let result = resolve_sitemap_urls_with_transport(
            map_transport(map),
            "https://example.com/sitemap.xml",
        )
        .await
        .unwrap();
        assert_eq!(
            result.urls,
            vec![
                "https://example.com/",
                "https://example.com/a",
                "https://example.com/b",
            ]
        );
        assert_eq!(result.sitemaps, 1);
        assert!(!result.truncated);
    }

    #[tokio::test]
    async fn index_follows_children() {
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/sitemap.xml".to_string(),
            (
                200,
                index_xml(&["https://example.com/s1.xml", "https://example.com/s2.xml"]),
            ),
        );
        map.insert(
            "https://example.com/s1.xml".to_string(),
            (200, urlset_xml(&["https://example.com/a"])),
        );
        map.insert(
            "https://example.com/s2.xml".to_string(),
            (200, urlset_xml(&["https://example.com/b"])),
        );
        let result = resolve_sitemap_urls_with_transport(
            map_transport(map),
            "https://example.com/sitemap.xml",
        )
        .await
        .unwrap();
        assert_eq!(
            result.urls,
            vec!["https://example.com/a", "https://example.com/b"]
        );
        assert_eq!(result.sitemaps, 3);
        assert!(!result.truncated);
    }

    #[tokio::test]
    async fn gzipped_urlset_is_decoded() {
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/sitemap.xml.gz".to_string(),
            (200, gzip(&urlset_xml(&["https://example.com/a"]))),
        );
        let result = resolve_sitemap_urls_with_transport(
            map_transport(map),
            "https://example.com/sitemap.xml.gz",
        )
        .await
        .unwrap();
        assert_eq!(result.urls, vec!["https://example.com/a"]);
        assert_eq!(result.sitemaps, 1);
    }

    #[tokio::test]
    async fn duplicates_and_non_http_are_filtered() {
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/sitemap.xml".to_string(),
            (
                200,
                urlset_xml(&[
                    "https://example.com/a",
                    "https://example.com/a",
                    "ftp://example.com/f",
                    "mailto:alguien@example.com",
                    "https://example.com/b",
                ]),
            ),
        );
        let result = resolve_sitemap_urls_with_transport(
            map_transport(map),
            "https://example.com/sitemap.xml",
        )
        .await
        .unwrap();
        assert_eq!(
            result.urls,
            vec!["https://example.com/a", "https://example.com/b"]
        );
    }

    #[tokio::test]
    async fn broken_xml_http_error_and_empty_are_spanish_errors() {
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/broken.xml".to_string(),
            (200, b"<urlset><url><loc>".to_vec()),
        );
        map.insert(
            "https://example.com/missing.xml".to_string(),
            (404, b"not found".to_vec()),
        );
        map.insert(
            "https://example.com/empty.xml".to_string(),
            (200, urlset_xml(&[])),
        );
        map.insert(
            "https://example.com/page.html".to_string(),
            (200, b"<html><body>hola</body></html>".to_vec()),
        );
        for (url, needle) in [
            ("https://example.com/broken.xml", "XML válido"),
            ("https://example.com/missing.xml", "HTTP 404"),
            ("https://example.com/empty.xml", "ninguna URL"),
            ("https://example.com/page.html", "no es un sitemap"),
        ] {
            let err = resolve_sitemap_urls_with_transport(map_transport(map.clone()), url)
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains(needle),
                "error para {url} fue: {err}"
            );
        }
        let err = resolve_sitemap_urls_with_transport(map_transport(map), "notaurl")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("inválida"), "error fue: {err}");
    }

    #[tokio::test]
    async fn caps_at_50k_urls() {
        let many: Vec<String> = (0..MAX_SITEMAP_URLS + 1)
            .map(|i| format!("https://example.com/p{i}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(|s| s.as_str()).collect();
        let mut map = HashMap::new();
        map.insert(
            "https://example.com/big.xml".to_string(),
            (200, urlset_xml(&refs)),
        );
        let result =
            resolve_sitemap_urls_with_transport(map_transport(map), "https://example.com/big.xml")
                .await
                .unwrap();
        assert_eq!(result.urls.len(), MAX_SITEMAP_URLS);
        assert!(result.truncated);
    }
}
