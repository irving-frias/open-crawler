use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lru::LruCache;
use tauri::Emitter;
use tokio::sync::{mpsc, RwLock, Semaphore};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};
use url::Url;
use uuid::Uuid;

use crate::crawler::db_writer::{create_db_writer_channel, CrawlResultMsg, DbWriter};
use crate::crawler::dedup::Deduplicator;
use crate::crawler::extraction::CustomExtraction;
use crate::crawler::fetcher::{ChromiumFetcher, FetchResponse, HtmlFetcher, HttpFetcher};
use crate::crawler::frontier::Frontier;
use crate::crawler::parser::SeoParser;
use crate::crawler::robots::RobotsChecker;
use crate::crawler::sitemap::SitemapParser;
use crate::db::CrawlRepo;
use crate::error::AppError;
use crate::models::{
    CrawlConfig, CrawlProgress, CrawlResult, FetchErrorInfo, FetchErrorKind, PageLink,
    RedirectRecord, RetryInfo,
};
use crate::AppState;

const LRU_CAPACITY: usize = 500_000;
const QUEUE_FLUSH_URLS: u32 = 100;

/// Shared fetch-failure state for the progress bar (T11): the last fetch
/// that failed for good and the retry currently in flight, if any.
/// Concurrent tasks overwrite it; the bar shows the most recent activity.
#[derive(Default)]
struct FetchStatus {
    last_error: Option<FetchErrorInfo>,
    retrying: Option<RetryInfo>,
}

/// What the retry loop needs: the configured retry budget, the shared
/// visible state, and the total retry counter.
#[derive(Clone)]
struct RetryCtx {
    max_retries: u32,
    status: Arc<RwLock<FetchStatus>>,
    retries_total: Arc<AtomicU32>,
}

/// Classify a fetch failure for the retry policy and the progress bar.
/// One source of truth (T11): the retry loop, the timeout counter and the
/// visible "last error" all use this.
fn fetch_error_kind(e: &AppError) -> FetchErrorKind {
    match e {
        AppError::Http(err) if err.is_timeout() => FetchErrorKind::Timeout,
        AppError::Http(err) if err.is_connect() => FetchErrorKind::Connection,
        // Chrome render failures that are transient: the render timed out
        // or the browser process could not start. A non-zero Chrome exit
        // ("Chrome failed to render") or an empty DOM is a page problem,
        // not a network one, so it does not retry.
        AppError::Crawl(msg)
            if msg.contains("Timed out") || msg.contains("Failed to run Chrome") =>
        {
            FetchErrorKind::Timeout
        }
        _ => FetchErrorKind::Other,
    }
}

/// Whether a failed fetch is worth retrying: transient network failures
/// (timeout, connection) and the Chrome render timeouts above. 4xx,
/// blocks and parse errors are not.
fn is_retryable_fetch_error(e: &AppError) -> bool {
    matches!(
        fetch_error_kind(e),
        FetchErrorKind::Timeout | FetchErrorKind::Connection
    )
}

/// Fetch one URL, retrying transient failures (T11). A 5xx response is
/// also retried — the server may recover — but after the retries are
/// spent the 5xx response is returned as the page, as before. The
/// shared status always shows the most recent retry/failure so the
/// progress bar can display the cause and the retry in progress.
async fn fetch_with_retries(
    fetcher: &(dyn HtmlFetcher + 'static),
    url: &Url,
    ctx: &RetryCtx,
) -> Result<FetchResponse, AppError> {
    let url_str = url.to_string();
    let mut attempt: u32 = 0;
    loop {
        match fetcher.fetch(url).await {
            Ok(response) => {
                if (500..600).contains(&response.status) && attempt < ctx.max_retries {
                    attempt += 1;
                    ctx.retries_total.fetch_add(1, Ordering::Relaxed);
                    {
                        let mut status = ctx.status.write().await;
                        status.retrying = Some(RetryInfo {
                            url: url_str.clone(),
                            attempt,
                            max_attempts: ctx.max_retries + 1,
                            kind: FetchErrorKind::Server5xx,
                            cause: format!("HTTP {}", response.status),
                        });
                    }
                    tokio::time::sleep(Duration::from_millis(1000 * attempt as u64)).await;
                    continue;
                }
                {
                    let mut status = ctx.status.write().await;
                    if status.retrying.as_ref().is_some_and(|r| r.url == url_str) {
                        status.retrying = None;
                    }
                }
                return Ok(response);
            }
            Err(e) => {
                if is_retryable_fetch_error(&e) && attempt < ctx.max_retries {
                    attempt += 1;
                    ctx.retries_total.fetch_add(1, Ordering::Relaxed);
                    {
                        let mut status = ctx.status.write().await;
                        status.retrying = Some(RetryInfo {
                            url: url_str.clone(),
                            attempt,
                            max_attempts: ctx.max_retries + 1,
                            kind: fetch_error_kind(&e),
                            cause: e.to_string(),
                        });
                    }
                    tokio::time::sleep(Duration::from_millis(1000 * attempt as u64)).await;
                    continue;
                }
                {
                    let mut status = ctx.status.write().await;
                    status.last_error = Some(FetchErrorInfo {
                        url: url_str.clone(),
                        kind: fetch_error_kind(&e),
                        cause: e.to_string(),
                    });
                    if status.retrying.as_ref().is_some_and(|r| r.url == url_str) {
                        status.retrying = None;
                    }
                }
                return Err(e);
            }
        }
    }
}

/// Where crawl progress events go. The desktop app forwards them to the
/// frontend as Tauri events; headless runs (MCP server, CLI) only log them.
/// The Tauri variant also carries the `AppHandle` the scheduled-crawl alert
/// check needs (desktop notifications), which headless runs skip.
#[derive(Clone)]
pub enum CrawlSink {
    Tauri(Arc<tauri::AppHandle>),
    Headless,
}

impl CrawlSink {
    pub fn emit<T: serde::Serialize>(&self, event: &str, payload: &T) {
        match self {
            CrawlSink::Tauri(app) => {
                if let Err(e) = app.emit(event, payload) {
                    warn!("Failed to emit {event}: {e}");
                }
            }
            CrawlSink::Headless => {
                debug!(
                    "crawl event {event}: {}",
                    serde_json::to_string(payload).unwrap_or_default()
                );
            }
        }
    }

    pub fn app_handle(&self) -> Option<Arc<tauri::AppHandle>> {
        match self {
            CrawlSink::Tauri(app) => Some(app.clone()),
            CrawlSink::Headless => None,
        }
    }
}

pub struct CrawlEngine {
    config: Option<CrawlConfig>,
    visited: LruCache<String, ()>,
    fetcher: Option<Arc<Box<dyn HtmlFetcher>>>,
    parser: SeoParser,
    allowed_origins: Vec<String>,
    frontier: Option<Frontier>,
    /// Shared HTTP client (connection pool reused across crawls). `None` in
    /// tests or when the caller has no shared client.
    client: Option<reqwest::Client>,
}

impl Default for CrawlEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl CrawlEngine {
    pub fn new() -> Self {
        Self {
            config: None,
            visited: LruCache::new(NonZeroUsize::new(LRU_CAPACITY).unwrap()),
            fetcher: None,
            parser: SeoParser::new(),
            allowed_origins: Vec::new(),
            frontier: None,
            client: None,
        }
    }

    pub fn set_config(&mut self, config: CrawlConfig) {
        self.config = Some(config);
    }

    /// Reuses the app's shared HTTP client instead of building a fresh
    /// reqwest::Client (connection pool + DNS + TLS state) per crawl.
    pub fn set_http_client(&mut self, client: reqwest::Client) {
        self.client = Some(client);
    }

    #[allow(dead_code)]
    fn is_same_origin(&self, url: &Url) -> bool {
        if !self
            .config
            .as_ref()
            .map(|c| c.same_origin_only)
            .unwrap_or(true)
        {
            return true;
        }
        let origin = format!("{}://{}", url.scheme(), url.host_str().unwrap_or(""));
        self.allowed_origins.contains(&origin)
    }

    fn patterns_allow(url: &str, include_patterns: &[String], exclude_patterns: &[String]) -> bool {
        if include_patterns.is_empty() && exclude_patterns.is_empty() {
            return true;
        }
        if !include_patterns.is_empty() {
            let matches_include = include_patterns
                .iter()
                .any(|pattern| glob::Pattern::new(pattern).is_ok_and(|p| p.matches(url)));
            if !matches_include {
                return false;
            }
        }
        if !exclude_patterns.is_empty() {
            let matches_exclude = exclude_patterns
                .iter()
                .any(|pattern| glob::Pattern::new(pattern).is_ok_and(|p| p.matches(url)));
            if matches_exclude {
                return false;
            }
        }
        true
    }

    /// Sitemap entries are untrusted remote data: apply the same scope rules
    /// as discovered links (http/https only, same-origin when configured, and
    /// include/exclude patterns) before they enter the crawl frontier.
    fn sitemap_url_allowed(
        url: &str,
        allowed_origins: &[String],
        same_origin_only: bool,
        include_patterns: &[String],
        exclude_patterns: &[String],
    ) -> bool {
        let Ok(parsed) = Url::parse(url) else {
            return false;
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return false;
        }
        if same_origin_only {
            let origin = format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or(""));
            if !allowed_origins.contains(&origin) {
                return false;
            }
        }
        Self::patterns_allow(url, include_patterns, exclude_patterns)
    }

    fn url_visited(&self, url: &str) -> bool {
        let normalized = Deduplicator::normalize(url);
        self.visited.contains(&normalized)
    }

    fn mark_visited(&mut self, url: String) {
        let normalized = Deduplicator::normalize(&url);
        self.visited.put(normalized, ());
    }

    pub async fn start(
        &mut self,
        sink: Arc<CrawlSink>,
        state: Arc<RwLock<AppState>>,
        cancellation: CancellationToken,
        project_id: &str,
        resume: bool,
    ) -> Result<(), AppError> {
        let config = self
            .config
            .clone()
            .ok_or_else(|| AppError::InvalidConfig("No configuration set".to_string()))?;

        // One Chrome process per page when rendering JS, so cap the
        // concurrency: more workers would just spawn more browsers.
        let concurrency = if config.render_js {
            config.concurrency.clamp(1, 2)
        } else {
            config.concurrency.max(1)
        };
        let project_id = project_id.to_string();
        info!("=== CRAWL STARTING for project: {} ===", project_id);
        // List mode: an explicit URL list replaces spidering from seeds.
        let list_mode = !config.url_list.is_empty();
        if list_mode {
            info!(
                "List mode: auditing {} listed URLs, no link following",
                config.url_list.len()
            );
        }
        info!(
            "Seed URLs: {:?}, Concurrency: {}, Delay: {}ms, Time limit: {}s",
            config.seed_urls, concurrency, config.delay_ms, config.max_crawl_time_secs
        );

        self.visited.clear();
        self.allowed_origins.clear();

        // Extract allowed origins from seed URLs and the list-mode URLs.
        for seed in config.seed_urls.iter().chain(config.url_list.iter()) {
            let normalized = if !seed.starts_with("http://") && !seed.starts_with("https://") {
                format!("https://{}", seed)
            } else {
                seed.clone()
            };
            if let Ok(u) = Url::parse(&normalized) {
                let origin = format!("{}://{}", u.scheme(), u.host_str().unwrap_or(""));
                self.allowed_origins.push(origin);
            }
        }
        info!("Allowed origins: {:?}", self.allowed_origins);

        // Create fetcher with implicit user agent. With JS rendering on,
        // pages are rendered in a headless system Chrome instead (see
        // `crawler::fetcher::ChromiumFetcher`); the browser is checked
        // eagerly so a crawl with JS on but no Chrome installed fails fast
        // with a clear message, instead of failing on page one. Sitemap
        // discovery and robots.txt keep using plain HTTP either way.
        let http_fetcher = HttpFetcher::new(
            self.client.clone(),
            config.user_agent(),
            config.request_timeout_ms,
            config.custom_headers.clone(),
            config.cookies.clone(),
            config.site_auth.clone(),
            config.proxy.as_ref(),
        )?;
        if config.render_js {
            info!("JS rendering enabled for this crawl (headless Chrome --dump-dom)");
            let chromium_fetcher = ChromiumFetcher::new(
                http_fetcher,
                config.render_wait_ms,
                config.request_timeout_ms,
            )?;
            self.fetcher = Some(Arc::new(Box::new(chromium_fetcher)));
        } else {
            self.fetcher = Some(Arc::new(Box::new(http_fetcher)));
        }

        // Initialize frontier
        self.frontier = Some(Frontier::new(config.max_depth, 100_000));

        // Check for interrupted session (resume). A fresh start discards
        // it first: without this, starting "fresh" silently resumed the
        // interrupted queue, because the engine always auto-resumed.
        let session_id;
        let is_resume;
        {
            let state_read = state.read().await;
            let db = state_read
                .db
                .lock()
                .map_err(|e| AppError::Crawl(e.to_string()))?;
            let repo = CrawlRepo::new(&db, None);

            match repo.get_interrupted_session(&project_id)? {
                Some(interrupted) if resume => {
                    info!(
                        "Found interrupted session: {} (pages: {}, errors: {}, elapsed: {}s)",
                        interrupted.id,
                        interrupted.pages_crawled,
                        interrupted.errors,
                        interrupted.elapsed_secs
                    );
                    session_id = interrupted.id.clone();

                    // Load visited URLs from DB
                    let visited_urls = repo.get_visited_urls_for_project(&project_id)?;
                    for url in &visited_urls {
                        self.mark_visited(url.clone());
                    }

                    // Load queue from DB
                    let queue_entries = repo.load_queue(&session_id)?;
                    let frontier = self.frontier.as_mut().unwrap();
                    frontier.restore(queue_entries);

                    is_resume = true;
                    info!(
                        "Resuming: {} queued URLs, {} visited URLs loaded",
                        frontier.len(),
                        self.visited.len()
                    );
                }
                Some(interrupted) => {
                    info!(
                        "Discarding interrupted session {} for a fresh start",
                        interrupted.id
                    );
                    repo.discard_session(&interrupted.id)?;
                    session_id = repo.create_session(&project_id, &config)?;
                    is_resume = false;
                }
                None => {
                    // Create new session
                    session_id = repo.create_session(&project_id, &config)?;
                    is_resume = false;
                }
            }
        }

        // Initialize queue with seed URLs (only if not resuming). In list
        // mode the explicit URL list replaces the seeds.
        if !is_resume {
            let initial_urls: &[String] = if list_mode {
                &config.url_list
            } else {
                &config.seed_urls
            };
            for seed in initial_urls {
                let normalized = if !seed.starts_with("http://") && !seed.starts_with("https://") {
                    format!("https://{}", seed)
                } else {
                    seed.clone()
                };
                info!("Adding seed URL: {}", normalized);
                self.mark_visited(normalized.clone());
                if let Some(ref mut frontier) = self.frontier {
                    frontier.push(normalized, 0);
                }
            }
        }

        // Sitemap discovery (skipped in list mode: the list is the crawl).
        if config.check_sitemap && !list_mode {
            let sitemap_parser = SitemapParser::new(
                self.client.clone(),
                config.user_agent(),
                config.cookies.clone(),
                config.site_auth.clone(),
                config.proxy.as_ref(),
            )?;
            let origins_clone = self.allowed_origins.clone();
            for origin in &origins_clone {
                info!("Discovering sitemaps for: {}", origin);
                let result = sitemap_parser.discover(origin).await;
                let sitemap_urls = SitemapParser::urls_as_strings(&result.urls);
                info!(
                    "Sitemap: {} URLs from {} sitemaps checked",
                    sitemap_urls.len(),
                    result.sitemaps_checked.len()
                );
                for url in sitemap_urls {
                    if !Self::sitemap_url_allowed(
                        &url,
                        &self.allowed_origins,
                        config.same_origin_only,
                        &config.include_patterns,
                        &config.exclude_patterns,
                    ) {
                        continue;
                    }
                    if !self.url_visited(&url) {
                        self.mark_visited(url.clone());
                        if let Some(ref mut frontier) = self.frontier {
                            // Sitemap URLs are discovered from a seed, not seeds
                            // themselves: mark them depth 1 so the site tree keeps
                            // seeds as its only roots instead of flattening every
                            // page to depth 0.
                            frontier.push(url, 1);
                        }
                    }
                }
                let fallback = result.urls.is_empty();
                if fallback {
                    info!("No sitemap for {}, falling back to link discovery", origin);
                }
                sink.emit(
                    "sitemap-discovered",
                    &serde_json::json!({
                        "project_id": project_id,
                        "origin": origin,
                        "urls_found": result.urls.len(),
                        "sitemaps_checked": result.sitemaps_checked.len(),
                        "fallback": fallback,
                    }),
                );
            }
        }

        let fetcher = self.fetcher.as_ref().unwrap().clone();
        let semaphore = Arc::new(Semaphore::new(concurrency as usize));
        let mut pages_crawled: u32 = 0;
        let mut errors: u32 = 0;
        // Live error breakdown for the progress bar (T16): 4xx/5xx pages and
        // timed-out fetches, counted in the spawned fetch tasks.
        let errors_4xx = Arc::new(AtomicU32::new(0));
        let errors_5xx = Arc::new(AtomicU32::new(0));
        let errors_timeout = Arc::new(AtomicU32::new(0));
        // Retry state for the progress bar (T11): total retries spent and
        // the shared last-error / retrying-in-flight state.
        let retries_total = Arc::new(AtomicU32::new(0));
        let fetch_status = Arc::new(RwLock::new(FetchStatus::default()));
        let retry_ctx = RetryCtx {
            max_retries: config.max_retries,
            status: fetch_status.clone(),
            retries_total: retries_total.clone(),
        };
        let start_time = Instant::now();

        // Get config ID
        let config_id = {
            let state_read = state.read().await;
            let db = state_read
                .db
                .lock()
                .map_err(|e| AppError::Crawl(e.to_string()))?;
            let repo = CrawlRepo::new(&db, None);
            repo.save_config(&config)?;
            config.id.clone().unwrap_or_else(|| "default".to_string())
        };

        // Custom extraction rules for this project, loaded once: every
        // fetched page is evaluated against the same rules (see
        // fetch_and_parse). A load failure only warns — the crawl continues
        // without custom values instead of failing outright.
        let extractions: Arc<Vec<CustomExtraction>> = {
            let state_read = state.read().await;
            let db = state_read
                .db
                .lock()
                .map_err(|e| AppError::Crawl(e.to_string()))?;
            let repo = CrawlRepo::new(&db, None);
            match repo.get_custom_extractions(&project_id) {
                Ok(rules) => {
                    info!("Custom extraction rules loaded: {}", rules.len());
                    Arc::new(rules)
                }
                Err(e) => {
                    warn!("Failed to load custom extraction rules: {}", e);
                    Arc::new(Vec::new())
                }
            }
        };

        // Create DbWriter channel
        let (db_tx, db_rx) = create_db_writer_channel(1000);
        let mut db_writer = DbWriter::new(db_rx, sink.clone(), state.clone(), project_id.clone());

        // Spawn DbWriter task
        let db_writer_handle = tokio::spawn(async move {
            db_writer.run().await;
        });

        // Create RobotsChecker
        let mut robots_checker = RobotsChecker::new(
            self.client.clone(),
            config.user_agent(),
            config.cookies.clone(),
            config.site_auth.clone(),
            config.proxy.as_ref(),
        )?;

        info!("Frontier has {} URLs to process", {
            self.frontier.as_ref().map(|f| f.len()).unwrap_or(0)
        });

        // In-flight counter
        let in_flight = Arc::new(AtomicU32::new(0));

        // Shared discovery state: the frontier (also read/popped by the main
        // loop) and the visited set. Fetch tasks dedup + enqueue new URLs
        // directly against these (see fetch_and_parse) instead of funneling
        // every discovered URL through a single receiver task.
        let frontier_for_recv = Arc::new(tokio::sync::RwLock::new(Frontier::new(
            config.max_depth,
            100_000,
        )));
        let visited_for_recv = Arc::new(tokio::sync::RwLock::new(LruCache::new(
            NonZeroUsize::new(LRU_CAPACITY).unwrap(),
        )));
        // Seed the discovery visited set with already-queued/visited URLs so that
        // links pointing back to seeds or sitemap URLs are not crawled twice.
        {
            let mut visited = visited_for_recv.write().await;
            for (url, _) in self.visited.iter() {
                visited.put(url.clone(), ());
            }
        }

        // Move frontier into shared state
        if let Some(frontier) = self.frontier.take() {
            {
                let mut f = frontier_for_recv.write().await;
                *f = frontier;
            }
        }

        // Periodic queue flush counter
        let mut urls_since_flush: u32 = 0;

        // Throttle crawl-progress IPC emissions (frontend only needs ~10 Hz;
        // emitting once per page floods the event loop on fast crawls).
        let mut last_progress_emit = Instant::now();
        const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);

        // Main crawl loop
        loop {
            if cancellation.is_cancelled() {
                info!("Crawl cancelled by user for project: {}", project_id);
                break;
            }

            // Time-based limit
            if config.max_crawl_time_secs > 0
                && start_time.elapsed().as_secs() >= config.max_crawl_time_secs
            {
                info!("Reached time limit: {}s", config.max_crawl_time_secs);
                break;
            }

            // Try to get next URL from frontier
            let url_entry = {
                let mut f = frontier_for_recv.write().await;
                f.pop()
            };

            match url_entry {
                Some(entry) => {
                    let url_str = entry.url;
                    let url = match Url::parse(&url_str) {
                        Ok(u) => u,
                        Err(e) => {
                            warn!("Invalid URL {}: {}", url_str, e);
                            errors += 1;
                            continue;
                        }
                    };

                    // Robots.txt check
                    if config.respect_robots && !robots_checker.can_fetch(&url).await {
                        info!("Blocked by robots.txt: {}", url_str);
                        continue;
                    }

                    let q_len = { frontier_for_recv.read().await.len() };
                    let in_flight_count = in_flight.load(Ordering::Relaxed);

                    info!(
                        "[{}/~] Fetching: {} (queued: {}, in-flight: {}, elapsed: {:.0}s)",
                        pages_crawled + 1,
                        url_str,
                        q_len,
                        in_flight_count,
                        start_time.elapsed().as_secs_f64(),
                    );

                    // Update crawl state progress. Only the inner `crawls` map is
                    // mutated (it is its own Arc<RwLock>), so a read lock on AppState
                    // is enough and avoids contending with the DbWriter's writes.
                    {
                        let state_read = state.read().await;
                        let mut crawls = state_read.crawls.write().await;
                        if let Some(crawl_state) = crawls.get_mut(&project_id) {
                            let (last_error, retrying) = {
                                let s = fetch_status.read().await;
                                (s.last_error.clone(), s.retrying.clone())
                            };
                            crawl_state.progress = CrawlProgress {
                                project_id: project_id.clone(),
                                urls_crawled: pages_crawled,
                                urls_queued: q_len as u32 + in_flight_count,
                                current_url: url_str.clone(),
                                errors,
                                elapsed_secs: start_time.elapsed().as_secs(),
                                errors_4xx: errors_4xx.load(Ordering::Relaxed),
                                errors_5xx: errors_5xx.load(Ordering::Relaxed),
                                errors_timeout: errors_timeout.load(Ordering::Relaxed),
                                current_depth: entry.depth,
                                last_error,
                                retrying,
                                retries_total: retries_total.load(Ordering::Relaxed),
                            };
                        }
                    }

                    // Emit progress to the UI at most every ~100ms.
                    if last_progress_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
                        last_progress_emit = Instant::now();
                        let (last_error, retrying) = {
                            let s = fetch_status.read().await;
                            (s.last_error.clone(), s.retrying.clone())
                        };
                        let progress = CrawlProgress {
                            project_id: project_id.clone(),
                            urls_crawled: pages_crawled,
                            urls_queued: q_len as u32 + in_flight_count,
                            current_url: url_str.clone(),
                            errors,
                            elapsed_secs: start_time.elapsed().as_secs(),
                            errors_4xx: errors_4xx.load(Ordering::Relaxed),
                            errors_5xx: errors_5xx.load(Ordering::Relaxed),
                            errors_timeout: errors_timeout.load(Ordering::Relaxed),
                            current_depth: entry.depth,
                            last_error,
                            retrying,
                            retries_total: retries_total.load(Ordering::Relaxed),
                        };
                        sink.emit("crawl-progress", &progress);
                    }

                    // Acquire semaphore permit
                    let permit = semaphore.clone().acquire_owned().await.unwrap();

                    // Increment in-flight
                    in_flight.fetch_add(1, Ordering::SeqCst);

                    // Clone for the task
                    let fetcher_clone = fetcher.clone();
                    let config_id_clone = config_id.clone();
                    let project_id_clone = project_id.clone();
                    let url_clone = url_str.clone();
                    let visited_clone = visited_for_recv.clone();
                    let frontier_clone = frontier_for_recv.clone();
                    let parser = self.parser.clone();
                    let delay_ms = config.delay_ms;
                    let in_flight_clone = in_flight.clone();
                    let allowed_origins_clone = self.allowed_origins.clone();
                    let same_origin_only = config.same_origin_only;
                    let include_patterns = config.include_patterns.clone();
                    let exclude_patterns = config.exclude_patterns.clone();
                    let depth = entry.depth;
                    let db_tx_clone = db_tx.clone();
                    let db_tx_error = db_tx.clone();
                    let site_client = self.client.clone();
                    let extractions_clone = extractions.clone();
                    // Live error counters for the progress bar (T16).
                    let errors_4xx_task = errors_4xx.clone();
                    let errors_5xx_task = errors_5xx.clone();
                    let errors_timeout_task = errors_timeout.clone();
                    let retry_ctx_task = retry_ctx.clone();

                    tokio::spawn(async move {
                        let result = Self::fetch_and_parse(
                            &**fetcher_clone,
                            &url,
                            &parser,
                            &config_id_clone,
                            &project_id_clone,
                            &visited_clone,
                            &frontier_clone,
                            &allowed_origins_clone,
                            same_origin_only,
                            &include_patterns,
                            &exclude_patterns,
                            depth,
                            db_tx_clone,
                            site_client.as_ref(),
                            &extractions_clone,
                            list_mode,
                            &retry_ctx_task,
                        )
                        .await;

                        match result {
                            Ok((_pages, new_urls, status)) => {
                                // Classify the fetched status for the live
                                // progress error breakdown (T16).
                                if (400..500).contains(&status) {
                                    errors_4xx_task.fetch_add(1, Ordering::Relaxed);
                                } else if (500..600).contains(&status) {
                                    errors_5xx_task.fetch_add(1, Ordering::Relaxed);
                                }
                                info!("  -> Completed {}: {} new links", url_clone, new_urls);
                            }
                            Err(e) => {
                                warn!("  -> FAILED to fetch {}: {}", url_clone, e);
                                if fetch_error_kind(&e) == FetchErrorKind::Timeout {
                                    errors_timeout_task.fetch_add(1, Ordering::Relaxed);
                                }

                                // Send error to DbWriter
                                let _ = db_tx_error
                                    .send(CrawlResultMsg::Error {
                                        url: url_clone.clone(),
                                        config_id: config_id_clone.clone(),
                                        project_id: project_id_clone.clone(),
                                        error_type: "fetch_error".to_string(),
                                        message: e.to_string(),
                                    })
                                    .await;
                            }
                        }

                        if delay_ms > 0 {
                            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        }

                        // Decrement in-flight
                        in_flight_clone.fetch_sub(1, Ordering::SeqCst);

                        drop(permit);
                    });

                    pages_crawled += 1;

                    // Periodic session progress update
                    urls_since_flush += 1;
                    if urls_since_flush >= QUEUE_FLUSH_URLS {
                        urls_since_flush = 0;

                        // Read frontier snapshot first (before acquiring DB lock)
                        let queue_entries: Vec<(String, u32)> = {
                            let frontier_snap = frontier_for_recv.read().await;
                            frontier_snap.drain_all()
                        };

                        // Now do DB operations (no await needed)
                        if let Ok(state_read) = state.try_read() {
                            if let Ok(db) = state_read.db.lock() {
                                let repo = CrawlRepo::new(&db, None);
                                let _ = repo.update_session_progress(
                                    &session_id,
                                    pages_crawled,
                                    errors,
                                    start_time.elapsed().as_secs(),
                                );

                                if !queue_entries.is_empty() {
                                    let _ = repo.save_queue_batch(&session_id, &queue_entries);
                                }
                            }
                        }
                    }
                }
                None => {
                    // Queue is empty - check if we should wait for more URLs
                    let in_flight_count = in_flight.load(Ordering::SeqCst);

                    if in_flight_count == 0 {
                        info!("No more URLs to process and no in-flight tasks");
                        break;
                    }

                    // Wait for new URLs to arrive or timeout
                    info!(
                        "Queue empty, waiting for {} in-flight tasks to discover new URLs...",
                        in_flight_count
                    );
                    tokio::select! {
                        _ = cancellation.cancelled() => {
                            info!("Crawl cancelled while waiting for project: {}", project_id);
                            break;
                        }
                        _ = tokio::time::sleep(Duration::from_millis(500)) => {
                            let q_len = { frontier_for_recv.read().await.len() };
                            if q_len > 0 {
                                info!("Received {} new URLs, continuing...", q_len);
                            }
                            continue;
                        }
                    }
                }
            }
        }

        // Wait for in-flight tasks
        info!("Waiting for in-flight tasks to complete...");
        loop {
            if in_flight.load(Ordering::SeqCst) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        // Signal DbWriter to finish
        let _ = db_tx.send(CrawlResultMsg::Done).await;

        // Update session status
        let state_read = state.read().await;
        if let Ok(db) = state_read.db.lock() {
            let repo = CrawlRepo::new(&db, None);
            let _ = repo.complete_session(&session_id);
        }
        drop(state_read);

        // Wait for DbWriter to finish
        let _ = db_writer_handle.await;

        // Emit final progress
        let (last_error, retrying) = {
            let s = fetch_status.read().await;
            (s.last_error.clone(), s.retrying.clone())
        };
        let progress = CrawlProgress {
            project_id: project_id.clone(),
            urls_crawled: pages_crawled,
            urls_queued: 0,
            current_url: String::new(),
            errors,
            elapsed_secs: start_time.elapsed().as_secs(),
            errors_4xx: errors_4xx.load(Ordering::Relaxed),
            errors_5xx: errors_5xx.load(Ordering::Relaxed),
            errors_timeout: errors_timeout.load(Ordering::Relaxed),
            current_depth: 0,
            last_error,
            retrying,
            retries_total: retries_total.load(Ordering::Relaxed),
        };
        sink.emit("crawl-progress", &progress);

        // Emit completion
        info!("Emitting crawl-complete event for project: {}", project_id);
        sink.emit(
            "crawl-complete",
            &serde_json::json!({
                "project_id": &project_id,
                "pages_crawled": pages_crawled,
                "errors": errors,
                "elapsed_secs": start_time.elapsed().as_secs(),
            }),
        );

        // Create a crawl snapshot for later comparison (non-blocking)
        {
            let state = state.clone();
            let sink = sink.clone();
            let project_id = project_id.clone();
            let config_id = config_id.clone();
            // Set only for crawls launched by the cron scheduler.
            let scheduled_job_id = config.scheduled_job_id.clone();
            tokio::spawn(async move {
                // The DB lock is released before the alert check below:
                // the guard is not Send and must not be held across an await.
                let snapshot = {
                    let state_read = state.read().await;
                    let lock_result = state_read.db.lock();
                    match lock_result {
                        Ok(db) => {
                            let repo = CrawlRepo::new(&db, None);
                            match repo.create_crawl_snapshot(&project_id, &config_id) {
                                Ok(snapshot) => {
                                    info!(
                                        "Created crawl snapshot {} for project {} ({} pages)",
                                        snapshot.id, project_id, snapshot.total_pages
                                    );
                                    Some(snapshot)
                                }
                                Err(e) => {
                                    error!("Failed to create crawl snapshot: {}", e);
                                    None
                                }
                            }
                        }
                        Err(e) => {
                            error!("Failed to lock DB for snapshot: {}", e);
                            None
                        }
                    }
                };
                // Scheduled crawl: diff against the previous snapshot and
                // alert only on new errors. Never fails the crawl itself.
                // Headless runs have no AppHandle, so they skip the desktop
                // notification (the snapshot itself is still created).
                let app_handle = sink.app_handle();
                if let (Some(snapshot), Some(_), Some(app_handle)) =
                    (snapshot, scheduled_job_id.as_ref(), app_handle)
                {
                    match crate::features::alerts::service::check_and_notify(
                        &app_handle,
                        &state,
                        &project_id,
                        &snapshot,
                    )
                    .await
                    {
                        Ok(outcome) => {
                            info!("Alert check for project {}: {:?}", project_id, outcome)
                        }
                        Err(e) => error!("Alert check failed for project {}: {}", project_id, e),
                    }
                }
            });
        }

        // Detect duplicate content groups (simhash hamming distance, non-blocking)
        {
            let state = state.clone();
            let project_id = project_id.clone();
            tokio::spawn(async move {
                let state_read = state.read().await;
                let lock_result = state_read.db.lock();
                match lock_result {
                    Ok(db) => {
                        let repo = CrawlRepo::new(&db, None);
                        match repo.compute_duplicate_groups(&project_id) {
                            Ok(groups) => {
                                info!(
                                    "Duplicate detection for project {}: {} groups",
                                    project_id, groups
                                );
                            }
                            Err(e) => {
                                error!("Failed to compute duplicate groups: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        error!("Failed to lock DB for duplicate detection: {}", e);
                    }
                }
            });
        }

        // Compute SEO content clusters from keyword overlap (non-blocking).
        {
            let state = state.clone();
            let project_id = project_id.clone();
            tokio::spawn(async move {
                let state_read = state.read().await;
                let lock_result = state_read.db.lock();
                match lock_result {
                    Ok(db) => {
                        let repo = CrawlRepo::new(&db, None);
                        match repo.compute_seo_clusters(&project_id) {
                            Ok(clusters) => {
                                info!(
                                    "SEO clusters for project {}: {} clusters",
                                    project_id, clusters
                                );
                            }
                            Err(e) => {
                                error!("Failed to compute SEO clusters: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        error!("Failed to lock DB for SEO clusters: {}", e);
                    }
                }
            });
        }

        info!(
            "=== CRAWL COMPLETE for project {}: {} pages, {} errors, {:.1}s ===",
            project_id,
            pages_crawled,
            errors,
            start_time.elapsed().as_secs_f64()
        );

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_and_parse(
        fetcher: &(dyn HtmlFetcher + 'static),
        url: &Url,
        parser: &SeoParser,
        config_id: &str,
        project_id: &str,
        visited: &Arc<tokio::sync::RwLock<LruCache<String, ()>>>,
        frontier: &Arc<tokio::sync::RwLock<Frontier>>,
        allowed_origins: &[String],
        same_origin_only: bool,
        include_patterns: &[String],
        exclude_patterns: &[String],
        depth: u32,
        db_tx: mpsc::Sender<CrawlResultMsg>,
        site_client: Option<&reqwest::Client>,
        extractions: &[CustomExtraction],
        list_mode: bool,
        retry_ctx: &RetryCtx,
    ) -> Result<(u32, u32, u16), AppError> {
        let response = fetch_with_retries(fetcher, url, retry_ctx).await?;

        info!(
            "  -> Status: {}, Size: {} bytes, Time: {}ms",
            response.status, response.size_bytes, response.load_time_ms
        );

        let (seo_data, outgoing_urls) = parser.parse(&response.html, url);
        info!("  -> Title: {:?}", seo_data.title);

        // Run the SEO audit (score + per-check details + priority fixes).
        let seo_audit = if let Some(client) = site_client {
            crate::seo::audit::audit_page_with_site(
                &seo_data,
                &response.html,
                &crate::seo::AuditContext {
                    url: response.url.to_string(),
                    status_code: response.status,
                    size_bytes: response.size_bytes,
                    load_time_ms: response.load_time_ms,
                    pagespeed_score: None,
                    response_headers: response.headers.clone(),
                    site_resources: None,
                },
                client,
            )
            .await
        } else {
            crate::seo::audit::audit_page(
                &seo_data,
                &response.html,
                &crate::seo::AuditContext {
                    url: response.url.to_string(),
                    status_code: response.status,
                    size_bytes: response.size_bytes,
                    load_time_ms: response.load_time_ms,
                    pagespeed_score: None,
                    response_headers: response.headers.clone(),
                    site_resources: None,
                },
            )
        };
        let seo_audit_json = serde_json::to_string(&seo_audit).ok();
        let seo_score = Some(seo_audit.score);

        // Serialize hreflang
        let hreflang_json = if seo_data.hreflang_links.is_empty() {
            None
        } else {
            serde_json::to_string(&seo_data.hreflang_links).ok()
        };

        // Serialize semantic issues
        let semantic_issues_json = if seo_data.semantic_issues.is_empty() {
            None
        } else {
            serde_json::to_string(&seo_data.semantic_issues).ok()
        };

        // Serialize keywords
        let keywords_json = if seo_data.keywords.is_empty() {
            None
        } else {
            serde_json::to_string(&seo_data.keywords).ok()
        };

        // Serialize Open Graph / Twitter meta
        let og_json = if seo_data.og_meta.is_empty() {
            None
        } else {
            serde_json::to_string(&seo_data.og_meta).ok()
        };

        // Extraction must be reproducible from the stored document. Without
        // rules retain the historical 100 KB preview; with rules keep all the
        // fetched HTML (the fetcher still applies its own response-size cap).
        let max_bytes = 100 * 1024;
        let extraction_html_truncated = extractions.is_empty() && response.html.len() > max_bytes;
        let html_body = if extraction_html_truncated {
            Some(super::truncate_bytes(&response.html, max_bytes))
        } else {
            Some(response.html.clone())
        };

        let response_host = response.url.host_str();
        let links: Vec<PageLink> = seo_data
            .outgoing_links
            .iter()
            .map(|l| {
                let target_host = Url::parse(&l.url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.to_owned()));
                PageLink {
                    from_url: response.url.to_string(),
                    to_url: l.url.clone(),
                    config_id: config_id.to_string(),
                    project_id: project_id.to_string(),
                    link_type: "a".to_string(),
                    anchor_text: Some(l.anchor_text.clone()),
                    is_follow: l.is_follow,
                    rel_tokens: l.rel_tokens.clone(),
                    is_sponsored: l.is_sponsored,
                    is_ugc: l.is_ugc,
                    is_internal: response_host.is_some() && response_host == target_host.as_deref(),
                }
            })
            .collect();

        let result_id = Uuid::new_v4().to_string();
        let response_headers_json = if response.headers.is_empty() {
            None
        } else {
            serde_json::to_string(&response.headers).ok()
        };
        // Custom extraction values, evaluated on the full HTML (before the
        // 100KB truncation for storage) with the project's rules loaded once
        // at crawl start. No rules → no values.
        let custom_extractions_json = if extractions.is_empty() {
            None
        } else {
            let values = crate::crawler::extraction::extract(&response.html, extractions);
            serde_json::to_string(&values).ok()
        };
        let result = CrawlResult {
            id: result_id.clone(),
            config_id: config_id.to_string(),
            project_id: project_id.to_string(),
            url: response.url.to_string(),
            status_code: Some(response.status),
            blocked: response.blocked,
            title: seo_data.title,
            meta_description: seo_data.meta_description,
            h1: seo_data.h1,
            canonical: seo_data.canonical,
            size_bytes: Some(response.size_bytes),
            load_time_ms: Some(response.load_time_ms),
            is_indexable: Some(
                !seo_data
                    .meta_robots
                    .as_deref()
                    .map(|r| r.contains("noindex"))
                    .unwrap_or(false),
            ),
            depth,
            parent_url: None,
            crawl_timestamp: chrono::Utc::now().to_rfc3339(),
            links: links.clone(),
            html_lang: seo_data.html_lang,
            hreflang_json,
            semantic_issues_json,
            html_body,
            readability_score: seo_data.readability_score,
            content_hash: seo_data.content_hash,
            duplicate_group_id: None,
            keywords_json,
            og_json,
            pagespeed_score: None,
            pagespeed_json: None,
            seo_score,
            seo_audit_json,
            redirect_from_url: response.redirect_from_url.clone(),
            response_headers_json,
            custom_extractions_json,
            extraction_html_truncated,
        };

        // Send result to DbWriter (async, non-blocking)
        let _ = db_tx.send(CrawlResultMsg::Page(Box::new(result))).await;
        if !links.is_empty() {
            let _ = db_tx.send(CrawlResultMsg::Links(links)).await;
        }
        if !response.redirect_chain.is_empty() {
            let _ = db_tx
                .send(CrawlResultMsg::Redirects(RedirectRecord {
                    page_id: result_id,
                    project_id: project_id.to_string(),
                    redirect_from_url: response.redirect_from_url.clone(),
                    chain: response.redirect_chain.clone(),
                }))
                .await;
        }

        // Dedup + enqueue discovered URLs inline (single write-lock pair).
        // This replaces the old shared mpsc channel + dedicated receiver task,
        // which serialized every discovered URL through one task.
        // In list mode nothing is enqueued: the listed URLs are the crawl.
        let mut new_urls = 0u32;
        if !list_mode {
            let mut visited_write = visited.write().await;
            let mut to_enqueue: Vec<(String, u32)> = Vec::new();
            for outgoing_url in &outgoing_urls {
                if !outgoing_url.starts_with("http://") && !outgoing_url.starts_with("https://") {
                    continue;
                }
                if let Ok(parsed) = Url::parse(outgoing_url) {
                    if !parsed.query().unwrap_or("").is_empty() {
                        continue;
                    }
                }
                // Skip non-page files (assets, documents, media)
                if is_static_asset(outgoing_url) {
                    continue;
                }
                // Same-origin filter
                if same_origin_only {
                    if let Ok(parsed) = Url::parse(outgoing_url) {
                        let origin =
                            format!("{}://{}", parsed.scheme(), parsed.host_str().unwrap_or(""));
                        if !allowed_origins.contains(&origin) {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
                // Include/Exclude patterns
                if !include_patterns.is_empty() || !exclude_patterns.is_empty() {
                    let matches_include = if include_patterns.is_empty() {
                        true
                    } else {
                        include_patterns.iter().any(|p| {
                            glob::Pattern::new(p).is_ok_and(|pat| pat.matches(outgoing_url))
                        })
                    };
                    let matches_exclude = exclude_patterns
                        .iter()
                        .any(|p| glob::Pattern::new(p).is_ok_and(|pat| pat.matches(outgoing_url)));
                    if !matches_include || matches_exclude {
                        continue;
                    }
                }

                // Normalize once; check + insert under the visited write lock so
                // concurrent tasks can't double-enqueue the same URL.
                let normalized = Deduplicator::normalize(outgoing_url);
                if visited_write.contains(&normalized) {
                    continue;
                }
                visited_write.put(normalized, ());
                to_enqueue.push((outgoing_url.clone(), depth + 1));
            }

            // Enqueue into the frontier (respects max_urls / max_depth quota).
            let mut frontier_write = frontier.write().await;
            for (candidate, candidate_depth) in to_enqueue {
                if frontier_write.push(candidate, candidate_depth) {
                    new_urls += 1;
                }
            }
        }

        Ok((1, new_urls, response.status))
    }
}

/// Returns true if the URL points to a static asset (not an HTML page)
fn is_static_asset(url: &str) -> bool {
    // Strip query string and fragment for extension check
    let path = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url);

    // If URL ends with a known non-HTML extension, skip it
    let path_lower = path.to_lowercase();
    let skip_extensions = [
        ".css", ".js", ".mjs", ".cjs", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".svg",
        ".ico", ".bmp", ".tiff", ".woff", ".woff2", ".ttf", ".eot", ".otf", ".pdf", ".doc",
        ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".zip", ".gz", ".tar", ".rar", ".7z", ".mp3",
        ".mp4", ".webm", ".ogg", ".wav", ".flac", ".avi", ".mov", ".mkv", ".m4v", ".xml", ".json",
        ".txt", ".csv", ".apk", ".exe", ".dmg", ".deb", ".rpm", ".mp3", ".aac", ".wma",
    ];

    for ext in &skip_extensions {
        if path_lower.ends_with(ext) {
            return true;
        }
    }

    // Also skip URLs with no extension that look like file downloads
    // (e.g., /path/to/file.zip?foo=bar already caught above, but
    //  /download/12345 is fine — it might be a page)

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Fresh retry context for `fetch_and_parse` tests (2 retries, as in
    /// production). The caller keeps the handle when it must assert on it.
    fn test_retry_ctx() -> RetryCtx {
        RetryCtx {
            max_retries: 2,
            status: Arc::new(RwLock::new(FetchStatus::default())),
            retries_total: Arc::new(AtomicU32::new(0)),
        }
    }

    /// Spawns a tiny local site WITHOUT robots.txt or sitemap.xml that exposes
    /// two internal links (/a, /b) and one external link. Returns the origin.
    async fn spawn_no_sitemap_site() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{}", addr);

        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let req = String::from_utf8_lossy(&buf);
                let path = req.split_whitespace().nth(1).unwrap_or("/");

                let (status, content_type, body) = match path {
                    "/" => (
                        "200 OK",
                        "text/html; charset=utf-8",
                        r#"<!DOCTYPE html><html lang="en"><head><title>Home</title></head><body><h1>Home</h1><a href="/a">Page A</a><a href="/b">Page B</a><a href="https://external.example/">External</a></body></html>"#,
                    ),
                    "/a" => (
                        "200 OK",
                        "text/html; charset=utf-8",
                        r#"<!DOCTYPE html><html lang="en"><head><title>A</title></head><body><h1>A</h1></body></html>"#,
                    ),
                    "/b" => (
                        "200 OK",
                        "text/html; charset=utf-8",
                        r#"<!DOCTYPE html><html lang="en"><head><title>B</title></head><body><h1>B</h1></body></html>"#,
                    ),
                    _ => (
                        "404 Not Found",
                        "text/html; charset=utf-8",
                        "<html><body>404</body></html>",
                    ),
                };

                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nContent-Type: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    content_type,
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        origin
    }

    #[test]
    fn sitemap_url_filtering_applies_same_origin_and_patterns() {
        let allowed = vec!["https://example.com".to_string()];
        let none: Vec<String> = Vec::new();
        let includes = vec!["https://example.com/blog/*".to_string()];
        let excludes = vec!["*/private*".to_string()];

        // http(s) + same-origin.
        assert!(CrawlEngine::sitemap_url_allowed(
            "https://example.com/a",
            &allowed,
            true,
            &none,
            &none
        ));
        assert!(!CrawlEngine::sitemap_url_allowed(
            "https://other.example/a",
            &allowed,
            true,
            &none,
            &none
        ));
        // Across origins only when same_origin_only is off; non-http is always rejected.
        assert!(CrawlEngine::sitemap_url_allowed(
            "https://other.example/a",
            &allowed,
            false,
            &none,
            &none
        ));
        assert!(!CrawlEngine::sitemap_url_allowed(
            "ftp://example.com/a",
            &allowed,
            false,
            &none,
            &none
        ));
        assert!(!CrawlEngine::sitemap_url_allowed(
            "javascript:alert(1)",
            &allowed,
            false,
            &none,
            &none
        ));
        assert!(!CrawlEngine::sitemap_url_allowed(
            "not a url",
            &allowed,
            false,
            &none,
            &none
        ));
        // Include/exclude patterns apply to sitemap URLs too.
        assert!(CrawlEngine::sitemap_url_allowed(
            "https://example.com/blog/post-1",
            &allowed,
            true,
            &includes,
            &none
        ));
        assert!(!CrawlEngine::sitemap_url_allowed(
            "https://example.com/about",
            &allowed,
            true,
            &includes,
            &none
        ));
        assert!(!CrawlEngine::sitemap_url_allowed(
            "https://example.com/blog/private",
            &allowed,
            true,
            &none,
            &excludes
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sitemap_discovery_empty_without_sitemap() {
        let origin = spawn_no_sitemap_site().await;
        let parser = SitemapParser::new(None, "OpenCrawler/test", vec![], None, None).unwrap();
        let result = parser.discover(&origin).await;
        assert!(
            result.urls.is_empty(),
            "expected no sitemap URLs, got {:?}",
            result.urls
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn link_discovery_without_sitemap() {
        let origin = spawn_no_sitemap_site().await;
        let seed = format!("{}/", origin);

        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        // Engine builds allowed origins without the port (see CrawlEngine::start).
        let allowed = vec!["http://127.0.0.1".to_string()];

        let (pages, new_urls, _) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &test_retry_ctx(),
        )
        .await
        .unwrap();

        assert_eq!(pages, 1);
        assert_eq!(new_urls, 2, "should discover the 2 internal links");

        let discovered: Vec<(String, u32)> = frontier.read().await.drain_all();
        assert_eq!(discovered.len(), 2);
        assert!(
            discovered.iter().any(|(u, _)| u.ends_with("/a")),
            "missing /a in {:?}",
            discovered
        );
        assert!(
            discovered.iter().any(|(u, _)| u.ends_with("/b")),
            "missing /b in {:?}",
            discovered
        );
        assert!(
            !discovered.iter().any(|(u, _)| u.contains("external")),
            "external link should be filtered by same_origin_only"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fetch_and_parse_applies_custom_extractions() {
        use crate::crawler::extraction::{CustomExtraction, ExtractionMode, SelectorType};

        let origin = spawn_no_sitemap_site().await;
        let seed = format!("{}/", origin);

        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, mut db_rx) = create_db_writer_channel(1000);
        let allowed = vec!["http://127.0.0.1".to_string()];
        let rules = vec![
            CustomExtraction {
                id: "r1".into(),
                name: "heading".into(),
                selector_type: SelectorType::Xpath,
                selector: "//h1".into(),
                mode: ExtractionMode::Text,
                attribute: None,
                position: 0,
            },
            CustomExtraction {
                id: "r2".into(),
                name: "links".into(),
                selector_type: SelectorType::Css,
                selector: "a".into(),
                mode: ExtractionMode::Count,
                attribute: None,
                position: 1,
            },
        ];

        let (pages, _, _) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &rules,
            false,
            &test_retry_ctx(),
        )
        .await
        .unwrap();
        assert_eq!(pages, 1);

        // The Page message carries the computed values.
        let mut found = None;
        while let Some(msg) = db_rx.recv().await {
            if let CrawlResultMsg::Page(page) = msg {
                found = page.custom_extractions_json.clone();
                break;
            }
        }
        assert_eq!(
            found.as_deref(),
            Some(r#"{"heading":["Home"],"links":3}"#),
            "extraction values must be computed from the fetched HTML"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn list_mode_does_not_enqueue_discovered_links() {
        let origin = spawn_no_sitemap_site().await;
        let seed = format!("{}/", origin);

        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        let allowed = vec!["http://127.0.0.1".to_string()];

        // List mode: the page is audited but none of its links is enqueued.
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let (pages, new_urls, _) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            true,
            &test_retry_ctx(),
        )
        .await
        .unwrap();
        assert_eq!(pages, 1);
        assert_eq!(new_urls, 0, "list mode must not enqueue discovered links");
        assert!(
            frontier.read().await.drain_all().is_empty(),
            "frontier must stay empty in list mode"
        );

        // Spider mode: the same page enqueues /a and /b (external is filtered
        // by same_origin_only).
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let (pages, new_urls, _) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &test_retry_ctx(),
        )
        .await
        .unwrap();
        assert_eq!(pages, 1);
        assert_eq!(new_urls, 2, "spider mode must enqueue /a and /b");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn link_discovery_skips_visited_urls() {
        let origin = spawn_no_sitemap_site().await;
        let seed = format!("{}/", origin);

        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        // Simulate the discovery visited set pre-seeded with the seed URL and a
        // sitemap URL (/a), exactly as CrawlEngine::start now does.
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        visited
            .write()
            .await
            .put(Deduplicator::normalize(&seed), ());
        visited
            .write()
            .await
            .put(Deduplicator::normalize(&format!("{}/a", origin)), ());
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let allowed = vec!["http://127.0.0.1".to_string()];
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));

        let (pages, new_urls, _) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &test_retry_ctx(),
        )
        .await
        .unwrap();

        assert_eq!(pages, 1);
        assert_eq!(
            new_urls, 1,
            "should skip the already-visited /a and only discover /b"
        );

        let discovered: Vec<(String, u32)> = frontier.read().await.drain_all();
        assert_eq!(discovered.len(), 1);
        assert!(discovered[0].0.ends_with("/b"), "got {:?}", discovered);
    }

    /// Serves one page whose only link is injected by JavaScript. The same
    /// shape as `spawn_no_sitemap_site`, but the link is invisible to a
    /// static fetch — only a rendered DOM contains it.
    async fn spawn_js_site() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{}", addr);

        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let req = String::from_utf8_lossy(&buf);
                let path = req.split_whitespace().nth(1).unwrap_or("/");

                let (status, body) = match path {
                    "/" => (
                        "200 OK",
                        r#"<!DOCTYPE html><html lang="en"><head><title>JS Home</title></head><body><h1>JS Home</h1><div id="app"></div><script>document.getElementById('app').innerHTML='<a href="/injected">Injected</a>';</script></body></html>"#,
                    ),
                    "/injected" => (
                        "200 OK",
                        r#"<!DOCTYPE html><html lang="en"><head><title>Injected</title></head><body><h1>Injected</h1></body></html>"#,
                    ),
                    _ => ("404 Not Found", "<html><body>404</body></html>"),
                };

                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        origin
    }

    /// With JS rendering on, `fetch_and_parse` must discover the link that
    /// only exists in the rendered DOM — proving the rendered HTML flows
    /// through the normal parse/check pipeline. Skipped when no system
    /// Chrome is installed.
    /// Spawns a server that fails the first `fail_times` requests to any
    /// path with 500, then answers 200 with a minimal page. Returns the
    /// origin and the hit counter.
    async fn spawn_flaky_site(fail_times: u32) -> (String, Arc<AtomicU32>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{}", addr);
        let hits = Arc::new(AtomicU32::new(0));

        let hits_clone = hits.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let n = hits_clone.fetch_add(1, Ordering::Relaxed) + 1;
                let response = if n <= fail_times {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    let body =
                        "<html><head><title>Flaky</title></head><body><p>ok</p></body></html>";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });

        (origin, hits)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fetch_retries_5xx_then_succeeds() {
        let (origin, hits) = spawn_flaky_site(2).await;
        let seed = format!("{}/", origin);

        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let allowed = vec!["http://127.0.0.1".to_string()];
        let retry_ctx = test_retry_ctx();

        let (pages, _, status) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &retry_ctx,
        )
        .await
        .unwrap();

        assert_eq!(pages, 1);
        assert_eq!(status, 200);
        // Two failed attempts + the successful one.
        assert_eq!(hits.load(Ordering::Relaxed), 3);
        assert_eq!(retry_ctx.retries_total.load(Ordering::Relaxed), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fetch_does_not_retry_404() {
        let origin = spawn_no_sitemap_site().await;
        let seed = format!("{}/missing", origin);

        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let allowed = vec!["http://127.0.0.1".to_string()];
        let retry_ctx = test_retry_ctx();

        let (pages, _, status) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &retry_ctx,
        )
        .await
        .unwrap();

        assert_eq!(pages, 1);
        assert_eq!(status, 404);
        assert_eq!(retry_ctx.retries_total.load(Ordering::Relaxed), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fetch_timeout_retries_then_records_last_error() {
        // Server that accepts the connection and never answers.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{}", addr);
        tokio::spawn(async move {
            loop {
                let (socket, _) = match listener.accept().await {
                    Ok(s) => s,
                    Err(_) => break,
                };
                // Hold the socket open without answering, forever.
                std::mem::forget(socket);
            }
        });
        let seed = format!("{}/", origin);

        // 200 ms client timeout, 1 retry: ~0.2 + 1 s backoff + 0.2 s.
        let fetcher =
            HttpFetcher::new(None, "OpenCrawler/test", 200, vec![], vec![], None, None).unwrap();
        let parser = SeoParser::new();
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let allowed = vec!["http://127.0.0.1".to_string()];
        let retry_ctx = RetryCtx {
            max_retries: 1,
            status: Arc::new(RwLock::new(FetchStatus::default())),
            retries_total: Arc::new(AtomicU32::new(0)),
        };

        let result = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &retry_ctx,
        )
        .await;

        assert!(
            result.is_err(),
            "expected a timeout error, got {:?}",
            result
        );
        assert_eq!(retry_ctx.retries_total.load(Ordering::Relaxed), 1);
        let status = retry_ctx.status.read().await;
        let last = status.last_error.as_ref().expect("last_error set");
        assert_eq!(last.kind, FetchErrorKind::Timeout);
        assert!(last.url.contains(&origin));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn link_discovery_finds_js_injected_links() {
        use crate::crawler::fetcher::{check_js_availability, ChromiumFetcher};

        if !check_js_availability().available {
            eprintln!("skipping: no Chrome/Chromium installed");
            return;
        }
        let origin = spawn_js_site().await;
        let seed = format!("{}/", origin);

        let http =
            HttpFetcher::new(None, "OpenCrawler/test", 10_000, vec![], vec![], None, None).unwrap();
        let fetcher = ChromiumFetcher::new(http, 5000, 30_000).unwrap();
        let parser = SeoParser::new();
        let visited = Arc::new(RwLock::new(LruCache::new(NonZeroUsize::new(1000).unwrap())));
        let frontier = Arc::new(RwLock::new(Frontier::new(10, 100_000)));
        let (db_tx, _db_rx) = create_db_writer_channel(1000);
        let allowed = vec!["http://127.0.0.1".to_string()];

        let (pages, new_urls, _) = CrawlEngine::fetch_and_parse(
            &fetcher,
            &Url::parse(&seed).unwrap(),
            &parser,
            "test-config",
            "test-project",
            &visited,
            &frontier,
            &allowed,
            true,
            &[],
            &[],
            0,
            db_tx,
            None,
            &[],
            false,
            &test_retry_ctx(),
        )
        .await
        .unwrap();

        assert_eq!(pages, 1);
        assert_eq!(new_urls, 1, "should discover the JS-injected link");
        let discovered: Vec<(String, u32)> = frontier.read().await.drain_all();
        assert_eq!(discovered.len(), 1);
        assert!(
            discovered[0].0.ends_with("/injected"),
            "got {:?}",
            discovered
        );
    }
}
