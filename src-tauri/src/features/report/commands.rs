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

use super::pdf::{
    build_report_pdf, CheckStatusRow, CwvSection, ReportData, SecuritySection, SnapshotDiffSection,
    StructuredDataSection,
};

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

        // ---- Fase 2 sections (all gathered from stored data; nothing here
        // calls an external API or re-parses HTML) ----
        // F2-T01: internal linking graph (orphans, depth, PageRank, broken).
        let internal_linking = if overview.total_pages > 0 {
            Some(repo.get_internal_linking(&project_id)?)
        } else {
            None
        };
        // F2-T02: cached CrUX field data per origin + stored lab summary.
        let (cwv_origins, pagespeed_pages, pagespeed_avg) = repo.get_cwv_summary(&project_id)?;
        let cwv = if !cwv_origins.is_empty() || pagespeed_pages > 0 {
            Some(CwvSection {
                origins: cwv_origins,
                pagespeed_pages,
                pagespeed_avg,
            })
        } else {
            None
        };
        // F2-T03: structured data from the schema checks in main. The
        // finer T22 detail is not in main yet (see pdf.rs).
        const SCHEMA_CHECKS: [&str; 5] = [
            "json_ld_valid",
            "schema_completeness",
            "author_schema",
            "freshness_dates",
            "faq_accordion_without_schema",
        ];
        let structured_data = if repo.has_category_scores(&project_id, &["sxo"])? {
            let counts = repo.get_failing_check_counts(&project_id, &SCHEMA_CHECKS)?;
            let failing = |id: &str| {
                counts
                    .iter()
                    .find(|(c, _)| c == id)
                    .map(|(_, n)| *n)
                    .unwrap_or(0)
            };
            Some(StructuredDataSection {
                audited_pages: overview.audited_pages,
                invalid_json_ld_pages: failing("json_ld_valid"),
                incomplete_schema_pages: failing("schema_completeness"),
                missing_author_pages: failing("author_schema"),
                missing_freshness_pages: failing("freshness_dates"),
                faq_without_schema_pages: failing("faq_accordion_without_schema"),
            })
        } else {
            None
        };
        // F2-T04: security headers (6) + compliance (3), failing counts.
        const SECURITY_CHECKS: [&str; 6] = [
            "hsts_header",
            "x_content_type_options",
            "x_frame_options",
            "content_security_policy",
            "referrer_policy",
            "permissions_policy",
        ];
        const COMPLIANCE_CHECKS: [&str; 3] = [
            "privacy_policy_available",
            "cookie_consent_banner",
            "data_protection_schema",
        ];
        let security = if repo.has_category_scores(&project_id, &["security", "compliance"])? {
            let mut all_ids = Vec::with_capacity(9);
            all_ids.extend_from_slice(&SECURITY_CHECKS);
            all_ids.extend_from_slice(&COMPLIANCE_CHECKS);
            let counts = repo.get_failing_check_counts(&project_id, &all_ids)?;
            let row = |id: &str| CheckStatusRow {
                id: id.to_string(),
                failing_pages: counts
                    .iter()
                    .find(|(c, _)| c == id)
                    .map(|(_, n)| *n)
                    .unwrap_or(0),
            };
            Some(SecuritySection {
                headers: SECURITY_CHECKS.iter().map(|id| row(id)).collect(),
                compliance: COMPLIANCE_CHECKS.iter().map(|id| row(id)).collect(),
            })
        } else {
            None
        };
        // F2-T06: every failing check for the annex (not just the top 15).
        let all_issues = if include_worklist {
            repo.get_all_issue_counts(&project_id)?
        } else {
            Vec::new()
        };
        // F2-T07: latest two snapshots, new/removed/changed (10-URL samples).
        let snapshot_diff = {
            let snapshots = repo.list_crawl_snapshots(&project_id)?;
            if snapshots.len() >= 2 {
                let (after, before) = (&snapshots[0], &snapshots[1]);
                let new = repo.compare_crawl_snapshots_page(&before.id, &after.id, "new", 1, 10)?;
                let removed =
                    repo.compare_crawl_snapshots_page(&before.id, &after.id, "removed", 1, 10)?;
                let changed =
                    repo.compare_crawl_snapshots_page(&before.id, &after.id, "changed", 1, 10)?;
                Some(SnapshotDiffSection {
                    before_time: before.snapshot_time.chars().take(10).collect(),
                    after_time: after.snapshot_time.chars().take(10).collect(),
                    new_count: new.total,
                    removed_count: removed.total,
                    changed_count: changed.total,
                    unchanged_count: changed.unchanged_count,
                    new_urls: new.new_urls,
                    removed_urls: removed.removed_urls,
                    changed_urls: changed.changed_urls.iter().map(|c| c.url.clone()).collect(),
                })
            } else {
                None
            }
        };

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
            internal_linking,
            cwv,
            structured_data,
            security,
            all_issues,
            snapshot_diff,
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

/// Opens an exported report with the OS default handler.
///
/// This lives in the backend on purpose: `openPath` from
/// `@tauri-apps/plugin-opener` enforces the capability scope, and
/// `opener:allow-open-path` has no static allowlist we could match — the save
/// dialog lets the user pick any folder (Documents, Desktop, external drive),
/// so the webview got "Not allowed to open path ...". The Rust side of the
/// plugin has no scope check, and only PDF files that already exist are
/// accepted.
#[tauri::command]
pub fn open_report_pdf(app: tauri::AppHandle, path: String) -> Result<(), AppError> {
    validate_report_path(&path)?;
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| AppError::Report(format!("No se pudo abrir el informe: {e}")))
}

/// Rejects anything that is not an existing `.pdf` file, so the command cannot
/// be used to launch arbitrary files or programs from the webview.
fn validate_report_path(path: &str) -> Result<(), AppError> {
    let p = std::path::Path::new(path);
    let is_pdf = p
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        return Err(AppError::Report(format!(
            "Solo se pueden abrir informes PDF: {path}"
        )));
    }
    if !p.is_file() {
        return Err(AppError::Report(format!("El informe no existe: {path}")));
    }
    Ok(())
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
            extractions: Arc::new(RwLock::new(std::collections::HashMap::new())),
            recrawls: Arc::new(RwLock::new(std::collections::HashMap::new())),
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
            extraction_html_truncated: false,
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

    #[test]
    fn test_validate_report_path_only_accepts_existing_pdfs() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("informe.pdf");
        std::fs::write(&pdf, b"%PDF-1.4").unwrap();
        assert!(validate_report_path(pdf.to_str().unwrap()).is_ok());

        // Extension matching is case-insensitive (save dialogs may uppercase it).
        let upper = dir.path().join("INFORME.PDF");
        std::fs::write(&upper, b"%PDF-1.4").unwrap();
        assert!(validate_report_path(upper.to_str().unwrap()).is_ok());

        let txt = dir.path().join("informe.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(validate_report_path(txt.to_str().unwrap()).is_err());

        let no_ext = dir.path().join("informe");
        std::fs::write(&no_ext, b"%PDF-1.4").unwrap();
        assert!(validate_report_path(no_ext.to_str().unwrap()).is_err());

        let missing = dir.path().join("no-existe.pdf");
        assert!(validate_report_path(missing.to_str().unwrap()).is_err());
    }
}
