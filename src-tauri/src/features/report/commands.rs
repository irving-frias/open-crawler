//! Tauri command for the white-label PDF report (T29).
//!
//! The command gathers Health Score + overview + worst pages + brand
//! settings in one repo call, builds the PDF with printpdf, and writes it to
//! the path the user chose in the save dialog.

use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::features::with_repo_arc;
use crate::models::SeoOverview;
use crate::AppState;

use super::pdf::{build_report_pdf, ReportData};

/// Sections the user toggled in the export dialog (mirrors the frontend
/// `ReportOptions`: snake_case field names, as sent by the invoke call).
#[derive(Debug, Clone, Deserialize)]
pub struct ReportOptions {
    pub include_summary: bool,
    pub include_worklist: bool,
    pub include_top_urls: bool,
    /// `"es"` or `"en"` — the language selected in the app.
    #[serde(default)]
    pub locale: String,
    /// Work-list issues already localized by the frontend (it owns the check
    /// translations); the DB stores them in English.
    #[serde(default)]
    pub localized_issues: Vec<LocalizedIssue>,
}

/// One work-list issue with its localized text.
#[derive(Debug, Clone, Deserialize)]
pub struct LocalizedIssue {
    pub id: String,
    pub message: String,
    pub guidance: String,
}

/// Replaces the stored (English) message/guidance of each top issue with the
/// frontend-localized text when one was sent for that id. Issues without a
/// localized entry keep the stored text.
fn apply_localized_issues(mut overview: SeoOverview, localized: &[LocalizedIssue]) -> SeoOverview {
    if localized.is_empty() {
        return overview;
    }
    for issue in overview.top_issues.iter_mut() {
        if let Some(l) = localized.iter().find(|l| l.id == issue.id) {
            issue.message = l.message.clone();
            issue.guidance = l.guidance.clone();
        }
    }
    overview
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportExportResult {
    pub path: String,
}

#[tauri::command]
pub async fn export_report_pdf(
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    options: ReportOptions,
    file_path: String,
) -> Result<ReportExportResult, AppError> {
    export_report_pdf_inner(state.inner(), project_id, options, file_path).await
}

/// Inner implementation over a plain `Arc`, so tests can run it against an
/// in-memory `AppState` without Tauri state.
pub(crate) async fn export_report_pdf_inner(
    state: &Arc<RwLock<AppState>>,
    project_id: String,
    options: ReportOptions,
    file_path: String,
) -> Result<ReportExportResult, AppError> {
    let include_top = options.include_top_urls;
    let ReportOptions {
        include_summary,
        include_worklist,
        include_top_urls,
        locale,
        localized_issues,
    } = options;
    let data = with_repo_arc(state, move |repo| {
        let project = repo
            .get_project(&project_id)?
            .ok_or_else(|| AppError::Crawl(format!("Project not found: {project_id}")))?;
        let health = repo.get_health_score(&project_id)?;
        let overview =
            apply_localized_issues(repo.get_seo_overview(&project_id)?, &localized_issues);
        let worst_pages = if include_top {
            repo.get_worst_pages(&project_id, 10)?
        } else {
            Vec::new()
        };
        let agency_name = repo
            .get_setting("agency_name")?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let agency_color = repo.get_setting("agency_color")?;
        let logo_bytes = repo
            .get_setting("agency_logo")?
            .and_then(|data_url| decode_data_url(&data_url));
        // Date of the latest snapshot, else the project's last update.
        let crawl_date = health
            .history
            .last()
            .map(|p| p.snapshot_time.chars().take(10).collect::<String>())
            .unwrap_or_else(|| project.updated_at.chars().take(10).collect());
        Ok(ReportData {
            project_name: project.name,
            crawl_date,
            locale,
            agency_name,
            agency_color,
            logo_bytes,
            health,
            overview,
            worst_pages,
            include_summary,
            include_worklist,
            include_top_urls,
        })
    })
    .await?;

    // Fase 1 (ADR-0002): Chrome headless renders the new HTML structure
    // (tagged PDF + outline); without Chrome — or when it fails — the
    // printpdf builder keeps the export working with the legacy structure.
    // The render runs on a blocking thread: Chrome is a subprocess that
    // takes seconds, and it must not stall the async runtime.
    let bytes =
        tokio::task::spawn_blocking(move || {
            match super::chrome_pdf::render_pdf_via_chrome(&super::html::render_report_html(&data))
            {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::warn!("Chrome PDF render failed ({e}); using printpdf fallback");
                    build_report_pdf(&data)
                }
            }
        })
        .await
        .map_err(|e| AppError::Crawl(format!("PDF render task failed: {e}")))?;
    std::fs::write(&file_path, &bytes)?;
    Ok(ReportExportResult { path: file_path })
}

/// Decodes a `data:image/...;base64,...` URL into raw bytes; `None` when the
/// value is not a well-formed base64 data URL (the report then omits the logo).
fn decode_data_url(data_url: &str) -> Option<Vec<u8>> {
    let (_, payload) = data_url.split_once(',')?;
    base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use crate::models::CrawlResult;
    use rusqlite::Connection;

    fn test_state() -> Arc<RwLock<AppState>> {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at) VALUES ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
        let cache = Arc::new(std::sync::Mutex::new(lru::LruCache::new(
            std::num::NonZeroUsize::new(8).unwrap(),
        )));
        Arc::new(RwLock::new(AppState {
            db: std::sync::Mutex::new(conn),
            crawls: Arc::new(RwLock::new(std::collections::HashMap::new())),
            seo_audits: Arc::new(RwLock::new(std::collections::HashMap::new())),
            results_cache: cache,
            transfer_server: std::sync::Mutex::new(None),
        }))
    }

    fn sample_page(id: &str, url: &str, score: f64) -> CrawlResult {
        CrawlResult {
            id: id.to_string(),
            config_id: "cfg".to_string(),
            project_id: "p1".to_string(),
            url: url.to_string(),
            status_code: Some(200),
            blocked: false,
            title: Some("Sample Title".to_string()),
            meta_description: None,
            h1: None,
            canonical: None,
            size_bytes: None,
            load_time_ms: None,
            is_indexable: Some(true),
            depth: 0,
            parent_url: None,
            crawl_timestamp: "2026-01-01T00:00:00Z".to_string(),
            links: Vec::new(),
            html_lang: None,
            hreflang_json: None,
            semantic_issues_json: None,
            html_body: None,
            readability_score: None,
            content_hash: None,
            duplicate_group_id: None,
            keywords_json: None,
            og_json: None,
            pagespeed_score: None,
            pagespeed_json: None,
            seo_score: Some(score),
            seo_audit_json: None,
            redirect_from_url: None,
            response_headers_json: None,
            custom_extractions_json: None,
        }
    }

    #[tokio::test]
    async fn test_export_report_pdf_writes_valid_pdf() {
        let state = test_state();
        {
            let guard = state.read().await;
            let db = guard.db.lock().unwrap();
            db.execute_batch(
                "INSERT INTO settings (key, value) VALUES ('agency_name', 'Agencia Demo'), ('agency_color', '#2563eb');",
            )
            .unwrap();
        }
        // Seed pages + failing checks: pages through the repo, issues with
        // a direct SQL insert (the repo's connection is private outside its
        // module). One bad page (score 40, 2 errors), one good (90).
        let pages = vec![
            sample_page("pg1", "https://x.com/mala", 40.0),
            sample_page("pg2", "https://x.com/buena", 90.0),
        ];
        with_repo_arc(&state, move |repo| {
            repo.save_results_batch(&pages)?;
            Ok(())
        })
        .await
        .unwrap();
        {
            let guard = state.read().await;
            let db = guard.db.lock().unwrap();
            db.execute_batch(
                "INSERT INTO seo_check_issues (page_id, project_id, category, severity, check_id, message, guidance)
                 VALUES ('pg1', 'p1', 'meta', 'error', 'missing_title', 'Falta el título', 'Añade un title.'),
                        ('pg1', 'p1', 'technical', 'error', 'https_used', 'Sin HTTPS', 'Activa HTTPS.');",
            )
            .unwrap();
        }

        let path = std::env::temp_dir().join("oc-t29-report-test.pdf");
        let result = export_report_pdf_inner(
            &state,
            "p1".to_string(),
            ReportOptions {
                include_summary: true,
                include_worklist: true,
                include_top_urls: true,
                locale: "es".to_string(),
                localized_issues: vec![LocalizedIssue {
                    id: "missing_title".to_string(),
                    message: "Falta el título".to_string(),
                    guidance: "Añade un title.".to_string(),
                }],
            },
            path.to_string_lossy().to_string(),
        )
        .await
        .unwrap();
        assert_eq!(result.path, path.to_string_lossy().to_string());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"), "not a PDF document");
        assert!(
            bytes.len() > 2000,
            "suspiciously small PDF: {}",
            bytes.len()
        );
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn test_export_report_pdf_unknown_project_errors() {
        let state = test_state();
        let path = std::env::temp_dir().join("oc-t29-report-missing.pdf");
        let result = export_report_pdf_inner(
            &state,
            "missing".to_string(),
            ReportOptions {
                include_summary: true,
                include_worklist: true,
                include_top_urls: true,
                locale: "es".to_string(),
                localized_issues: Vec::new(),
            },
            path.to_string_lossy().to_string(),
        )
        .await;
        assert!(result.is_err());
        assert!(!path.exists());
    }

    #[test]
    fn test_apply_localized_issues_overrides_by_id() {
        use crate::models::SeoIssueCount;
        let overview = SeoOverview {
            top_issues: vec![
                SeoIssueCount {
                    id: "missing_title".to_string(),
                    category: "meta".to_string(),
                    severity: "error".to_string(),
                    occurrences: 2,
                    impact_score: 6,
                    message: "Missing <title>".to_string(),
                    guidance: "Add a title.".to_string(),
                    evidence: None,
                    examples: Vec::new(),
                },
                SeoIssueCount {
                    id: "other_check".to_string(),
                    category: "meta".to_string(),
                    severity: "warning".to_string(),
                    occurrences: 1,
                    impact_score: 2,
                    message: "Something else".to_string(),
                    guidance: "Fix it.".to_string(),
                    evidence: None,
                    examples: Vec::new(),
                },
            ],
            ..Default::default()
        };
        let out = apply_localized_issues(
            overview,
            &[LocalizedIssue {
                id: "missing_title".to_string(),
                message: "Falta el título".to_string(),
                guidance: "Añade un title.".to_string(),
            }],
        );
        assert_eq!(out.top_issues[0].message, "Falta el título");
        assert_eq!(out.top_issues[0].guidance, "Añade un title.");
        assert_eq!(
            out.top_issues[1].message, "Something else",
            "issues without a localized entry keep the stored text"
        );
    }

    #[test]
    fn test_decode_data_url() {
        let bytes = decode_data_url("data:image/png;base64,aGVsbG8=").unwrap();
        assert_eq!(bytes, b"hello");
        assert!(decode_data_url("not-a-data-url").is_none());
        assert!(decode_data_url("data:image/png;base64,!!!").is_none());
    }
}
