use serde::{Deserialize, Serialize};

pub const IMPLICIT_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36 OpenCrawler/1.0";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxyConfig {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

/// HTTP Basic Auth credentials for the site being crawled (not the proxy).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SiteAuth {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrawlConfig {
    pub id: Option<String>,
    pub project_id: Option<String>,
    pub seed_urls: Vec<String>,
    /// Explicit URL list for list mode: when non-empty, the crawl audits
    /// exactly these URLs and follows no discovered links (no sitemap
    /// discovery either). Empty means classic spider mode from `seed_urls`.
    #[serde(default)]
    pub url_list: Vec<String>,
    /// Origin of `url_list` when it came from a sitemap (T54): the sitemap
    /// URL the user loaded the list from. Recorded only — the engine still
    /// audits `url_list` as-is, so a list edited by hand keeps working
    /// even if it no longer matches the sitemap.
    #[serde(default)]
    pub sitemap_url: Option<String>,
    #[serde(default = "default_max_depth")]
    pub max_depth: u32,
    #[serde(default = "default_true")]
    pub respect_robots: bool,
    #[serde(default = "default_concurrency")]
    pub concurrency: u32,
    #[serde(default = "default_delay_ms")]
    pub delay_ms: u64,
    #[serde(default = "default_max_body_size")]
    pub max_body_size: usize,
    #[serde(default = "default_true")]
    pub same_origin_only: bool,
    #[serde(default = "default_true")]
    pub check_sitemap: bool,
    #[serde(default = "default_max_crawl_secs")]
    pub max_crawl_time_secs: u64,
    #[serde(default = "default_true")]
    pub check_semantics: bool,
    /// Render pages in a headless system Chrome before parsing (JS mode, off
    /// by default). When true, pages are rendered with JavaScript — SPAs and
    /// JS-injected content become visible to the crawl and the SEO checks.
    /// Requires Google Chrome or Chromium installed; the crawl fails fast
    /// with a clear message when no browser is found.
    #[serde(default)]
    pub render_js: bool,
    /// Virtual time budget in milliseconds for the headless Chrome render
    /// (scripts and delayed rendering settle within this budget).
    #[serde(default = "default_render_wait_ms")]
    pub render_wait_ms: u64,
    #[serde(default)]
    pub include_patterns: Vec<String>,
    #[serde(default)]
    pub exclude_patterns: Vec<String>,
    #[serde(default)]
    pub custom_headers: Vec<(String, String)>,
    #[serde(default)]
    pub cookies: Vec<String>,
    #[serde(default)]
    pub site_auth: Option<SiteAuth>,
    #[serde(default = "default_request_timeout_ms")]
    pub request_timeout_ms: u64,
    /// Extra fetch attempts per URL after a transient failure (timeout,
    /// connection error, 5xx). 0 disables retries. Backoff is 1 s × attempt.
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
    /// Id of the `scheduled_jobs` row that launched this crawl, set only
    /// by the cron scheduler. When present, the engine runs the alert
    /// check after the crawl snapshot is created; manual crawls leave it
    /// empty and never alert. Not part of the crawl behaviour itself, so
    /// it is omitted from serialized configs.
    #[serde(default, skip_serializing)]
    pub scheduled_job_id: Option<String>,
}

fn default_max_depth() -> u32 {
    10
}
fn default_true() -> bool {
    true
}
fn default_concurrency() -> u32 {
    10
}
fn default_delay_ms() -> u64 {
    100
}
fn default_max_body_size() -> usize {
    5 * 1024 * 1024 // 5MB
}
fn default_max_crawl_secs() -> u64 {
    3600 // 1 hour
}
fn default_request_timeout_ms() -> u64 {
    30000 // 30 seconds
}
fn default_render_wait_ms() -> u64 {
    5000 // 5 seconds of virtual time for the headless Chrome render
}

fn default_max_retries() -> u32 {
    2 // extra attempts per URL after a transient fetch failure (T11)
}

impl CrawlConfig {
    pub fn user_agent(&self) -> &str {
        IMPLICIT_USER_AGENT
    }
}

impl Default for CrawlConfig {
    fn default() -> Self {
        Self {
            id: None,
            project_id: None,
            seed_urls: Vec::new(),
            url_list: Vec::new(),
            sitemap_url: None,
            max_depth: default_max_depth(),
            respect_robots: default_true(),
            concurrency: default_concurrency(),
            delay_ms: default_delay_ms(),
            max_body_size: default_max_body_size(),
            same_origin_only: true,
            check_sitemap: true,
            max_crawl_time_secs: default_max_crawl_secs(),
            check_semantics: true,
            render_js: false,
            render_wait_ms: default_render_wait_ms(),
            include_patterns: Vec::new(),
            exclude_patterns: Vec::new(),
            custom_headers: Vec::new(),
            cookies: Vec::new(),
            site_auth: None,
            request_timeout_ms: default_request_timeout_ms(),
            max_retries: default_max_retries(),
            proxy: None,
            scheduled_job_id: None,
        }
    }
}
