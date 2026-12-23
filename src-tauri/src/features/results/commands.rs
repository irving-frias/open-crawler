use std::sync::Arc;

use futures::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::crawler::fetcher::HtmlFetcher;
use crate::error::AppError;
use crate::features::{with_repo, with_repo_arc};
use crate::models::{
    CrawlResult, FilterOptions, IssueCount, PageDetail, PaginatedResults, SiteTreeFullNode,
    SiteTreeNode,
};
use crate::{AppState, RecrawlState};

/// Progress of a bulk recrawl (failed or selected pages) for one project.
#[derive(Debug, Clone, Serialize)]
pub struct RecrawlProgress {
    pub project_id: String,
    pub processed: u32,
    pub total: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub percent: f32,
}

impl RecrawlProgress {
    fn new(project_id: &str, total: u32) -> Self {
        Self {
            project_id: project_id.to_string(),
            processed: 0,
            total,
            succeeded: 0,
            failed: 0,
            percent: if total == 0 { 100.0 } else { 0.0 },
        }
    }
}

/// How many pages the bulk recrawl processes in parallel.
const RECRAWL_CONCURRENCY: usize = 4;

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn get_results(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    page: u32,
    page_size: u32,
    semantic_issue_type: Option<String>,
    search: Option<String>,
    status_filter: Option<Vec<u32>>,
    severity_filter: Option<Vec<String>>,
    domain_filter: Option<String>,
    depth_filter: Option<u32>,
    missing_title: Option<bool>,
    duplicate_title: Option<bool>,
    noindex_only: Option<bool>,
    is_404: Option<bool>,
) -> Result<PaginatedResults, AppError> {
    let (items, total) = with_repo(&state, move |repo| {
        repo.get_results(
            &project_id,
            page,
            page_size,
            semantic_issue_type.as_deref(),
            search.as_deref(),
            status_filter.as_deref(),
            severity_filter.as_deref(),
            domain_filter.as_deref(),
            depth_filter,
            missing_title.unwrap_or(false),
            duplicate_title.unwrap_or(false),
            noindex_only.unwrap_or(false),
            is_404.unwrap_or(false),
        )
    })
    .await?;

    Ok(PaginatedResults {
        items,
        total,
        page,
        page_size,
    })
}

#[tauri::command]
pub async fn get_site_tree(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    url: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<SiteTreeNode>, AppError> {
    with_repo(&state, move |repo| {
        repo.get_site_tree(&project_id, url.as_deref(), limit.unwrap_or(100))
    })
    .await
}

#[tauri::command]
pub async fn get_site_tree_full(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Vec<SiteTreeFullNode>, AppError> {
    with_repo(&state, move |repo| repo.get_site_tree_full(&project_id)).await
}

/// Streams the site tree in flat, URL-ordered batches via `site-tree-batch`
/// events, returning the total page count when done. The frontend accumulates
/// the batches and rebuilds the path hierarchy progressively, so very large
/// sites render incrementally instead of one big IPC round-trip.
#[tauri::command]
pub async fn get_site_tree_stream(
    app: AppHandle,
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    batch_size: Option<u32>,
) -> Result<u32, AppError> {
    let batch_size = batch_size.unwrap_or(500).max(50);
    let mut after_url: Option<String> = None;
    loop {
        let pid = project_id.clone();
        let cursor = after_url.clone();
        let (nodes, count) = with_repo(&state, move |repo| {
            repo.get_site_tree_pages(&pid, cursor.as_deref(), batch_size)
        })
        .await?;
        let _ = app.emit(
            "site-tree-batch",
            serde_json::json!({
                "project_id": project_id,
                "nodes": nodes,
                "total": count,
            }),
        );
        match nodes.last() {
            Some(last) => after_url = Some(last.url.clone()),
            None => return Ok(count),
        }
        if nodes.len() < batch_size as usize {
            return Ok(count);
        }
    }
}

#[tauri::command]
pub async fn get_filter_options(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<FilterOptions, AppError> {
    with_repo(&state, move |repo| repo.get_filter_options(&project_id)).await
}

#[tauri::command]
pub async fn get_page_detail(
    state: State<'_, Arc<RwLock<AppState>>>,
    page_id: String,
) -> Result<PageDetail, AppError> {
    with_repo(&state, move |repo| repo.get_page_detail(&page_id)).await
}

/// Most recent page id for a URL, so the site tree / comparator /
/// duplicates can deep-link to the page detail (T17).
#[tauri::command]
pub async fn get_page_id_by_url(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    url: String,
) -> Result<Option<String>, AppError> {
    with_repo(&state, move |repo| {
        repo.get_page_id_by_url(&project_id, &url)
    })
    .await
}

#[tauri::command]
pub async fn get_semantic_issue_counts(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Vec<IssueCount>, AppError> {
    with_repo(&state, move |repo| {
        repo.get_semantic_issue_counts(&project_id)
    })
    .await
}

#[tauri::command]
pub async fn get_page_html(
    state: State<'_, Arc<RwLock<AppState>>>,
    page_id: String,
) -> Result<Option<String>, AppError> {
    with_repo(&state, move |repo| repo.get_page_html(&page_id)).await
}

#[tauri::command]
pub async fn inline_assets(html: String, base_url: String) -> Result<String, AppError> {
    let url = url::Url::parse(&base_url)?;
    crate::crawler::assets::inline_page_assets(&html, &url).await
}

/// Re-fetches one page, re-runs the parser and SEO audit, and persists the
/// fresh result in place. Shared by the single-page command (which captures a
/// screenshot and inlines assets for the HTML preview) and the bulk recrawl
/// (which skips both for speed).
pub(crate) async fn recrawl_page_internal(
    state: &Arc<RwLock<AppState>>,
    http: &reqwest::Client,
    page_id: &str,
    capture_screenshot: bool,
    inline_assets: bool,
) -> Result<CrawlResult, AppError> {
    // Get the original page data
    let pid = page_id.to_string();
    let original = with_repo_arc(state, move |repo| repo.get_page_detail(&pid))
        .await?
        .page;

    let url = url::Url::parse(&original.url)?;
    let project_id = original.project_id.clone();
    let config_id = original.config_id.clone();
    let depth = original.depth;

    info!("Re-crawling single page: {}", original.url);

    // Reuse the project's cookies and Basic Auth so authenticated pages stay reachable.
    let project_id_cfg = project_id.clone();
    let config = with_repo_arc(state, move |repo| {
        repo.get_latest_session_config(&project_id_cfg)
    })
    .await?;
    let cookies = config
        .as_ref()
        .map(|c| c.cookies.clone())
        .unwrap_or_default();
    let site_auth = config.and_then(|c| c.site_auth);

    // Fetch the page
    let user_agent = crate::models::crawl_config::IMPLICIT_USER_AGENT;
    let fetcher = crate::crawler::fetcher::HttpFetcher::new(
        Some(http.clone()),
        user_agent,
        30000,
        Vec::new(),
        cookies,
        site_auth,
        None,
    )?;
    let response = fetcher.fetch(&url).await?;

    // Parse SEO data
    let parser = crate::crawler::parser::SeoParser::new();
    let (seo_data, _outgoing_urls) = parser.parse(&response.html, &url);

    // Re-run the SEO audit for the fresh response.
    let seo_audit = crate::seo::audit::audit_page_with_site(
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
        http,
    )
    .await;
    let seo_audit_json = serde_json::to_string(&seo_audit).ok();
    let seo_score = Some(seo_audit.score);

    // Inline assets for the HTML preview. Active extraction rules require the
    // complete fetched source so recalculation does not silently lose matches.
    let extraction_rules = {
        let pid = project_id.clone();
        with_repo_arc(state, move |repo| repo.get_custom_extractions(&pid)).await?
    };
    let mut extraction_html_truncated = false;
    let max_bytes = 100 * 1024;
    let html_body = if inline_assets {
        match crate::crawler::assets::inline_page_assets(&response.html, &url).await {
            Ok(_inlined) if !extraction_rules.is_empty() => Some(response.html.clone()),
            Ok(inlined) => Some(inlined),
            Err(_) if !extraction_rules.is_empty() => Some(response.html.clone()),
            Err(_) => {
                extraction_html_truncated = response.html.len() > max_bytes;
                if extraction_html_truncated {
                    Some(crate::crawler::truncate_bytes(&response.html, max_bytes))
                } else {
                    Some(response.html.clone())
                }
            }
        }
    } else {
        extraction_html_truncated = extraction_rules.is_empty() && response.html.len() > max_bytes;
        if extraction_html_truncated {
            Some(crate::crawler::truncate_bytes(&response.html, max_bytes))
        } else {
            Some(response.html.clone())
        }
    };

    // Capture screenshot
    let screenshot_png = if capture_screenshot {
        let url_str = original.url.clone();
        tokio::task::spawn_blocking(move || {
            crate::crawler::screenshot::capture_screenshot(&url_str)
        })
        .await
        .map_err(|e| AppError::Crawl(e.to_string()))?
        .ok()
    } else {
        None
    };

    // Serialize
    let hreflang_json = if seo_data.hreflang_links.is_empty() {
        None
    } else {
        serde_json::to_string(&seo_data.hreflang_links).ok()
    };
    let semantic_issues_json = if seo_data.semantic_issues.is_empty() {
        None
    } else {
        serde_json::to_string(&seo_data.semantic_issues).ok()
    };
    let keywords_json = if seo_data.keywords.is_empty() {
        None
    } else {
        serde_json::to_string(&seo_data.keywords).ok()
    };
    let og_json = if seo_data.og_meta.is_empty() {
        None
    } else {
        serde_json::to_string(&seo_data.og_meta).ok()
    };

    // Custom extraction values for the fresh HTML, same rules as the crawl.
    let custom_extractions_json = if extraction_rules.is_empty() {
        None
    } else {
        serde_json::to_string(&crate::crawler::extraction::extract(
            &response.html,
            &extraction_rules,
        ))
        .ok()
    };

    let result = crate::models::CrawlResult {
        id: page_id.to_string(),
        config_id,
        project_id,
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
        parent_url: original.parent_url,
        crawl_timestamp: chrono::Utc::now().to_rfc3339(),
        links: Vec::new(),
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
        redirect_from_url: None,
        response_headers_json: if response.headers.is_empty() {
            None
        } else {
            serde_json::to_string(&response.headers).ok()
        },
        custom_extractions_json,
        extraction_html_truncated,
    };

    // Save to DB
    let result_for_save = result.clone();
    let saved_page_id = page_id.to_string();
    with_repo_arc(state, move |repo| {
        repo.save_result(&result_for_save)?;
        if let Some(ref png) = screenshot_png {
            repo.save_screenshot(&saved_page_id, png)?;
        }
        Ok(())
    })
    .await?;

    info!("Re-crawl complete for: {}", original.url);
    Ok(result)
}

#[tauri::command]
pub async fn recrawl_page(
    state: State<'_, Arc<RwLock<AppState>>>,
    http: State<'_, reqwest::Client>,
    page_id: String,
) -> Result<CrawlResult, AppError> {
    let state_arc = state.inner().clone();
    let http_client = http.inner().clone();
    recrawl_page_internal(&state_arc, &http_client, &page_id, true, true).await
}

/// Number of failed pages (HTTP >= 400 not blocked, or no status) that the
/// bulk "recrawl failed" action would process.
#[tauri::command]
pub async fn count_failed_pages(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<u32, AppError> {
    with_repo(&state, move |repo| repo.count_failed_pages(&project_id)).await
}

/// Starts a background bulk recrawl for a project. `scope` is `"failed"` (all
/// failed pages of the project) or `"selected"` (uses `page_ids`, filtered to
/// pages owned by the project). Emits `recrawl-progress` per page and
/// `recrawl-complete` when done or cancelled. Returns immediately with the
/// initial progress.
#[tauri::command]
pub async fn start_bulk_recrawl(
    app: AppHandle,
    state: State<'_, Arc<RwLock<AppState>>>,
    http: State<'_, reqwest::Client>,
    project_id: String,
    scope: String,
    page_ids: Option<Vec<String>>,
) -> Result<RecrawlProgress, AppError> {
    // Guard: only one bulk recrawl per project at a time.
    {
        let state_read = state.read().await;
        let recrawls = state_read.recrawls.read().await;
        if recrawls.contains_key(&project_id) {
            return Err(AppError::Crawl(format!(
                "A recrawl is already running for project: {}",
                project_id
            )));
        }
    }

    let ids: Vec<String> = if scope == "selected" {
        let requested = page_ids.unwrap_or_default();
        let pid = project_id.clone();
        with_repo_arc(state.inner(), move |repo| {
            repo.filter_page_ids_in_project(&pid, &requested)
        })
        .await?
    } else {
        let pid = project_id.clone();
        with_repo_arc(state.inner(), move |repo| repo.list_failed_page_ids(&pid)).await?
    };

    let total = ids.len() as u32;
    let initial = RecrawlProgress::new(&project_id, total);
    if total == 0 {
        return Ok(initial);
    }

    let token = CancellationToken::new();
    {
        let state_read = state.read().await;
        let mut recrawls = state_read.recrawls.write().await;
        if recrawls.contains_key(&project_id) {
            return Err(AppError::Crawl(format!(
                "A recrawl is already running for project: {}",
                project_id
            )));
        }
        recrawls.insert(
            project_id.clone(),
            RecrawlState {
                cancellation: token.clone(),
                progress: initial.clone(),
            },
        );
    }

    let app_handle = app.clone();
    let state_task = state.inner().clone();
    let http_client = http.inner().clone();
    let token_task = token.clone();
    let project_task = project_id.clone();

    tauri::async_runtime::spawn(async move {
        let work = ids.into_iter().map(|page_id| {
            let state = state_task.clone();
            let http = http_client.clone();
            let token = token_task.clone();
            async move {
                if token.is_cancelled() {
                    return None;
                }
                let outcome = recrawl_page_internal(&state, &http, &page_id, false, false).await;
                if token.is_cancelled() {
                    return None;
                }
                Some(outcome.is_ok())
            }
        });
        let mut stream = futures::stream::iter(work).buffer_unordered(RECRAWL_CONCURRENCY);
        let mut processed = 0u32;
        let mut succeeded = 0u32;
        let mut failed = 0u32;
        let mut cancelled = false;
        while let Some(outcome) = stream.next().await {
            match outcome {
                Some(true) => {
                    processed += 1;
                    succeeded += 1;
                }
                Some(false) => {
                    processed += 1;
                    failed += 1;
                }
                None => {
                    cancelled = true;
                    break;
                }
            }
            let progress = RecrawlProgress {
                project_id: project_task.clone(),
                processed,
                total,
                succeeded,
                failed,
                percent: (processed as f32 / total as f32) * 100.0,
            };
            {
                let guard = state_task.read().await;
                let mut recrawls = guard.recrawls.write().await;
                if let Some(entry) = recrawls.get_mut(&project_task) {
                    entry.progress = progress.clone();
                }
            }
            let _ = app_handle.emit("recrawl-progress", &progress);
        }

        cancelled = cancelled || token_task.is_cancelled();
        {
            let guard = state_task.read().await;
            let mut recrawls = guard.recrawls.write().await;
            recrawls.remove(&project_task);
        }
        let _ = app_handle.emit(
            "recrawl-complete",
            serde_json::json!({
                "project_id": project_task,
                "cancelled": cancelled,
                "processed": processed,
                "succeeded": succeeded,
                "failed": failed,
                "total": total,
            }),
        );
    });

    Ok(initial)
}

/// Progress of a running bulk recrawl for a project, if any.
#[tauri::command]
pub async fn get_recrawl_status(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Option<RecrawlProgress>, AppError> {
    let state = state.inner().clone();
    let state_read = state.read().await;
    let recrawls = state_read.recrawls.read().await;
    Ok(recrawls.get(&project_id).map(|s| s.progress.clone()))
}

/// Cancels the running bulk recrawl for a project at the next page boundary.
#[tauri::command]
pub async fn stop_recrawl(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<(), AppError> {
    let state = state.inner().clone();
    let state_read = state.read().await;
    let recrawls = state_read.recrawls.read().await;
    if let Some(recrawl) = recrawls.get(&project_id) {
        recrawl.cancellation.cancel();
        info!(
            "Bulk recrawl cancellation signal sent for project: {}",
            project_id
        );
    }
    Ok(())
}

#[tauri::command]
pub async fn capture_page_screenshot(
    state: State<'_, Arc<RwLock<AppState>>>,
    page_id: String,
) -> Result<Option<String>, AppError> {
    // Check if screenshot already exists
    let pid = page_id.clone();
    let existing = with_repo(&state, move |repo| repo.get_screenshot(&pid)).await?;
    if let Some(png) = existing {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        return Ok(Some(format!("data:image/png;base64,{}", b64)));
    }

    // Get page URL
    let pid = page_id.clone();
    let url = with_repo(&state, move |repo| {
        let detail = repo.get_page_detail(&pid)?;
        Ok(detail.page.url)
    })
    .await?;

    info!("Capturing screenshot for: {}", url);

    // Capture screenshot
    let png_data = {
        let url_clone = url.clone();
        tokio::task::spawn_blocking(move || {
            crate::crawler::screenshot::capture_screenshot(&url_clone)
        })
        .await
        .map_err(|e| AppError::Crawl(e.to_string()))?
        .map_err(|e| AppError::Crawl(e.to_string()))?
    };

    // Save to DB
    let png_for_save = png_data.clone();
    with_repo(&state, move |repo| {
        repo.save_screenshot(&page_id, &png_for_save)
    })
    .await?;

    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_data);
    Ok(Some(format!("data:image/png;base64,{}", b64)))
}
