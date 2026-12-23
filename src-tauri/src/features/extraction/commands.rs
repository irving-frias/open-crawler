use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::RwLock;

use crate::crawler::extraction::{
    extract, extract_one, validate, CustomExtraction, ExtractionRunResult, ExtractionSource,
};
use crate::crawler::fetcher::{HtmlFetcher, HttpFetcher};
use crate::db::repos::extraction::ExtractionResultsPage;
use crate::error::AppError;
use crate::features::{with_repo, with_repo_arc};
use crate::AppState;

/// The project's custom extraction rules, in display order.
#[tauri::command]
pub async fn get_custom_extractions(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Vec<CustomExtraction>, AppError> {
    with_repo(&state, move |repo| repo.get_custom_extractions(&project_id)).await
}

#[tauri::command]
pub async fn save_custom_extractions(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    rules: Vec<CustomExtraction>,
) -> Result<Vec<CustomExtraction>, AppError> {
    with_repo(&state, move |repo| {
        repo.save_custom_extractions(&project_id, &rules)
    })
    .await
}

async fn fetch_html(
    http: &reqwest::Client,
    state: &Arc<RwLock<AppState>>,
    project_id: &str,
    url: &str,
) -> Result<String, AppError> {
    let pid = project_id.to_string();
    let config = with_repo_arc(state, move |repo| repo.get_latest_session_config(&pid)).await?;
    let (cookies, site_auth) = config.map(|c| (c.cookies, c.site_auth)).unwrap_or_default();
    let fetcher = HttpFetcher::new(
        Some(http.clone()),
        crate::models::crawl_config::IMPLICIT_USER_AGENT,
        30_000,
        Vec::new(),
        cookies,
        site_auth,
        None,
    )?;
    let parsed = url::Url::parse(url)?;
    Ok(fetcher.fetch(&parsed).await?.html)
}

/// Tests a draft against an explicit URL. No result or downloaded HTML is
/// persisted; the selector is validated before any network request.
#[tauri::command]
pub async fn test_custom_extraction(
    http: State<'_, reqwest::Client>,
    rule: CustomExtraction,
    url: String,
) -> Result<ExtractionRunResult, AppError> {
    validate(&rule).map_err(AppError::InvalidConfig)?;
    let parsed = url::Url::parse(&url)?;
    let fetcher = HttpFetcher::new(
        Some(http.inner().clone()),
        crate::models::crawl_config::IMPLICIT_USER_AGENT,
        30_000,
        Vec::new(),
        Vec::new(),
        None,
        None,
    )?;
    let response = fetcher.fetch(&parsed).await?;
    let value = extract_one(&response.html, &rule).map_err(AppError::InvalidConfig)?;
    Ok(ExtractionRunResult::new(
        &rule,
        value,
        ExtractionSource::Network,
        false,
        false,
    ))
}

#[derive(Debug, Clone, Serialize)]
pub struct PageExtractionRun {
    pub page_id: String,
    pub url: String,
    pub results: Vec<ExtractionRunResult>,
}

/// Evaluates saved rules, or draft rules supplied by the detail panel, against
/// one page. Local HTML is preferred. `refresh` is an explicit network fetch;
/// `apply` is the only mode that persists values (and refreshed HTML).
#[tauri::command]
pub async fn run_page_custom_extraction(
    http: State<'_, reqwest::Client>,
    state: State<'_, Arc<RwLock<AppState>>>,
    page_id: String,
    rules: Option<Vec<CustomExtraction>>,
    refresh: Option<bool>,
    apply: Option<bool>,
) -> Result<PageExtractionRun, AppError> {
    let refresh = refresh.unwrap_or(false);
    let apply = apply.unwrap_or(false);
    let id = page_id.clone();
    let page = with_repo(&state, move |repo| repo.get_page_for_extraction(&id))
        .await?
        .ok_or_else(|| AppError::InvalidConfig("page not found".into()))?;
    let pid = page.project_id.clone();
    let rules = match rules {
        Some(drafts) => {
            for rule in &drafts {
                validate(rule).map_err(AppError::InvalidConfig)?;
            }
            drafts
        }
        None => with_repo(&state, move |repo| repo.get_custom_extractions(&pid)).await?,
    };
    let local = page.html.as_deref().filter(|html| !html.is_empty());
    if local.is_none() && !refresh {
        return Err(AppError::InvalidConfig(
            "No stored HTML for this page. Use refresh to download it explicitly.".into(),
        ));
    }
    let (html, source, downloaded) = if refresh || local.is_none() {
        (
            fetch_html(http.inner(), state.inner(), &page.project_id, &page.url).await?,
            ExtractionSource::Network,
            true,
        )
    } else {
        (
            local.unwrap_or_default().to_string(),
            ExtractionSource::StoredHtml,
            false,
        )
    };
    let html_truncated = page.html_truncated && source == ExtractionSource::StoredHtml;
    let values = extract(&html, &rules);
    let results = rules
        .iter()
        .map(|rule| {
            ExtractionRunResult::new(
                rule,
                values
                    .get(&rule.name)
                    .cloned()
                    .unwrap_or(serde_json::json!([])),
                source,
                html_truncated,
                apply,
            )
        })
        .collect();
    if apply {
        // A draft applied from the detail must not erase values from the
        // project's other rules. Recompute intentionally replaces all values.
        let mut merged = page
            .values_json
            .as_deref()
            .and_then(|json| {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(json).ok()
            })
            .unwrap_or_default();
        merged.extend(values);
        let json = serde_json::to_string(&merged)?;
        let downloaded_html = downloaded.then_some(html.clone());
        let url = page.url.clone();
        with_repo(&state, move |repo| {
            repo.apply_page_extraction(&page, &json, downloaded_html.as_deref())
        })
        .await?;
        return Ok(PageExtractionRun {
            page_id,
            url,
            results,
        });
    }
    Ok(PageExtractionRun {
        page_id,
        url: page.url,
        results,
    })
}

#[tauri::command]
pub async fn get_custom_extraction_results(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    rule_id: String,
    search: Option<String>,
    include_empty: Option<bool>,
    page: Option<u32>,
    page_size: Option<u32>,
) -> Result<ExtractionResultsPage, AppError> {
    with_repo(&state, move |repo| {
        repo.get_extraction_results(
            &project_id,
            &rule_id,
            search.as_deref(),
            include_empty.unwrap_or(true),
            page.unwrap_or(1),
            page_size.unwrap_or(50),
        )
    })
    .await
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExtractionProgress {
    pub project_id: String,
    pub running: bool,
    pub processed: u32,
    pub total: u32,
    pub updated: u32,
    pub skipped: u32,
    pub errors: u32,
    pub cancelled: bool,
}

/// Recomputes saved rules from local HTML in bounded keyset-paginated batches.
/// Missing or historically truncated HTML is counted as skipped, never fetched
/// silently. Each batch commits independently and cancellation is cooperative.
#[tauri::command]
pub async fn recompute_custom_extractions(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<ExtractionProgress, AppError> {
    let pid = project_id.clone();
    let (rules, total) = with_repo(&state, move |repo| {
        Ok((
            repo.get_custom_extractions(&pid)?,
            repo.count_extraction_pages(&pid)?,
        ))
    })
    .await?;
    let token = tokio_util::sync::CancellationToken::new();
    let initial = ExtractionProgress {
        project_id: project_id.clone(),
        running: true,
        total,
        ..Default::default()
    };
    {
        let app = state.read().await;
        let mut jobs = app.extractions.write().await;
        if jobs
            .get(&project_id)
            .is_some_and(|job| job.progress.running)
        {
            return Err(AppError::InvalidConfig(
                "Extraction recompute is already running for this project".into(),
            ));
        }
        jobs.insert(
            project_id.clone(),
            crate::ExtractionState {
                cancellation: token.clone(),
                progress: initial.clone(),
            },
        );
    }
    let result = recompute_batches(state.inner(), &project_id, &rules, &token).await;
    {
        let app = state.write().await;
        let mut jobs = app.extractions.write().await;
        if let Some(job) = jobs.get_mut(&project_id) {
            job.progress.running = false;
            if let Err(error) = &result {
                job.progress.errors += 1;
                tracing::warn!("Extraction recompute failed: {error}");
            }
        }
    }
    result
}

async fn recompute_batches(
    state: &Arc<RwLock<AppState>>,
    project_id: &str,
    rules: &[CustomExtraction],
    token: &tokio_util::sync::CancellationToken,
) -> Result<ExtractionProgress, AppError> {
    let mut after: Option<String> = None;
    loop {
        if token.is_cancelled() {
            break;
        }
        let pid = project_id.to_string();
        let cursor = after.clone();
        let pages = with_repo_arc(state, move |repo| {
            repo.list_extraction_pages(&pid, cursor.as_deref(), 50)
        })
        .await?;
        if pages.is_empty() {
            break;
        }
        after = pages.last().map(|page| page.page_id.clone());
        let owned_rules = rules.to_vec();
        let batch_token = token.clone();
        let rows = tokio::task::spawn_blocking(move || {
            let mut rows = Vec::with_capacity(pages.len());
            let mut skipped = 0;
            for page in pages {
                if batch_token.is_cancelled() {
                    break;
                }
                match page.html.as_deref().filter(|html| !html.is_empty()) {
                    Some(html) if !page.html_truncated => rows.push((
                        page.page_id,
                        serde_json::to_string(&extract(html, &owned_rules)).ok(),
                    )),
                    _ => skipped += 1,
                }
            }
            (rows, skipped)
        })
        .await
        .map_err(|e| AppError::Crawl(e.to_string()))?;
        let processed = rows.0.len() as u32 + rows.1;
        let updated = rows.0.len() as u32;
        with_repo_arc(state, move |repo| {
            repo.update_custom_extractions_batch(&rows.0)
        })
        .await?;
        let app = state.read().await;
        let mut jobs = app.extractions.write().await;
        if let Some(job) = jobs.get_mut(project_id) {
            job.progress.processed += processed;
            job.progress.updated += updated;
            job.progress.skipped += rows.1;
            job.progress.cancelled = token.is_cancelled();
        }
    }
    let app = state.read().await;
    let mut jobs = app.extractions.write().await;
    Ok(jobs
        .get_mut(project_id)
        .map(|job| {
            job.progress.cancelled = token.is_cancelled();
            job.progress.clone()
        })
        .unwrap_or_default())
}

#[tauri::command]
pub async fn get_custom_extraction_status(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<Option<ExtractionProgress>, AppError> {
    let app = state.read().await;
    let progress = app
        .extractions
        .read()
        .await
        .get(&project_id)
        .map(|job| job.progress.clone());
    Ok(progress)
}

#[tauri::command]
pub async fn stop_custom_extraction_recompute(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
) -> Result<(), AppError> {
    let app = state.read().await;
    if let Some(job) = app.extractions.read().await.get(&project_id) {
        job.cancellation.cancel();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crawler::extraction::{ExtractionMode, SelectorType};
    use crate::db::schema::run_migrations;
    use rusqlite::Connection;

    fn test_state() -> Arc<RwLock<AppState>> {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at)
             VALUES ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
        Arc::new(RwLock::new(AppState {
            db: std::sync::Mutex::new(conn),
            crawls: Arc::new(RwLock::new(std::collections::HashMap::new())),
            seo_audits: Arc::new(RwLock::new(std::collections::HashMap::new())),
            extractions: Arc::new(RwLock::new(std::collections::HashMap::new())),
            recrawls: Arc::new(RwLock::new(std::collections::HashMap::new())),
            results_cache: Arc::new(std::sync::Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(8).unwrap(),
            ))),
            transfer_server: std::sync::Mutex::new(None),
        }))
    }

    #[tokio::test]
    async fn recompute_uses_bounded_batches_and_skips_incomplete_html() {
        let state = test_state();
        {
            let app = state.read().await;
            let conn = app.db.lock().unwrap();
            for index in 0..55 {
                let html = match index {
                    53 => None,
                    _ => Some(format!("<span class='price'>{index}</span>")),
                };
                conn.execute(
                    "INSERT INTO crawled_pages
                     (id, config_id, project_id, url, html_body, extraction_html_truncated, crawl_timestamp)
                     VALUES (?1, 'cfg', 'p1', ?2, ?3, ?4, datetime('now'))",
                    rusqlite::params![
                        format!("page-{index:03}"),
                        format!("https://x.com/{index}"),
                        html,
                        i64::from(index == 54)
                    ],
                )
                .unwrap();
            }
        }
        let rule = CustomExtraction {
            id: "r1".into(),
            name: "price".into(),
            selector_type: SelectorType::Css,
            selector: ".price".into(),
            mode: ExtractionMode::Text,
            attribute: None,
            position: 0,
        };
        let token = tokio_util::sync::CancellationToken::new();
        state.read().await.extractions.write().await.insert(
            "p1".into(),
            crate::ExtractionState {
                cancellation: token.clone(),
                progress: ExtractionProgress {
                    project_id: "p1".into(),
                    running: true,
                    total: 55,
                    ..Default::default()
                },
            },
        );
        let result = recompute_batches(&state, "p1", &[rule], &token)
            .await
            .unwrap();
        assert_eq!(result.processed, 55);
        assert_eq!(result.updated, 53);
        assert_eq!(result.skipped, 2);
        assert!(!result.cancelled);
        {
            let app = state.read().await;
            let conn = app.db.lock().unwrap();
            let json: String = conn
                .query_row(
                    "SELECT custom_extractions_json FROM crawled_pages WHERE id = 'page-052'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(json, r#"{"price":["52"]}"#);
        }

        token.cancel();
        let result = recompute_batches(&state, "p1", &[], &token).await.unwrap();
        assert_eq!(result.processed, 55, "a cancelled run adds no work");
        assert!(result.cancelled);
    }
}
