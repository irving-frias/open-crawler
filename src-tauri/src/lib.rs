pub mod commands;
pub mod crawler;
pub mod crux;
pub mod db;
pub mod error;
pub mod features;
pub mod models;
pub mod nesting_table;
pub mod net_guard;
pub mod pagespeed;
pub mod secrets;
pub mod seo;
pub mod transfer;

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};
use tauri::Manager;
use tokio::sync::RwLock;
use tracing::info;

use crate::models::CrawlProgress;

#[derive(Hash, Eq, PartialEq, Clone)]
pub struct ResultsCacheKey {
    pub project_id: String,
    pub page: u32,
    pub page_size: u32,
    pub semantic_issue_type: Option<String>,
    pub search: Option<String>,
    pub status_filter: Vec<u32>,
    pub severity_filter: Vec<String>,
    pub domain_filter: Option<String>,
    pub depth_filter: Option<u32>,
    pub missing_title: bool,
    pub duplicate_title: bool,
    pub noindex_only: bool,
    pub is_404: bool,
}

pub struct CrawlState {
    pub cancellation: tokio_util::sync::CancellationToken,
    pub progress: CrawlProgress,
}

/// Tracks a running project-wide SEO re-audit so it can be polled and stopped
/// independently per project (parallel windows).
pub struct SeoAuditState {
    pub cancellation: tokio_util::sync::CancellationToken,
    pub progress: crate::features::seo::commands::SeoAuditProgress,
}

pub struct ExtractionState {
    pub cancellation: tokio_util::sync::CancellationToken,
    pub progress: crate::features::extraction::commands::ExtractionProgress,
}

/// Tracks a running bulk recrawl (failed or selected pages) per project so it
/// can be polled and cancelled independently, like the SEO re-audit.
pub struct RecrawlState {
    pub cancellation: tokio_util::sync::CancellationToken,
    pub progress: crate::features::results::commands::RecrawlProgress,
}

type ResultsCacheArc = std::sync::Arc<
    std::sync::Mutex<lru::LruCache<ResultsCacheKey, (Vec<crate::models::CrawlResult>, u32)>>,
>;

pub struct AppState {
    pub db: Mutex<rusqlite::Connection>,
    pub crawls: Arc<RwLock<HashMap<String, CrawlState>>>,
    pub seo_audits: Arc<RwLock<HashMap<String, SeoAuditState>>>,
    pub extractions: Arc<RwLock<HashMap<String, ExtractionState>>>,
    pub recrawls: Arc<RwLock<HashMap<String, RecrawlState>>>,
    pub results_cache: ResultsCacheArc,
    pub transfer_server: std::sync::Mutex<Option<crate::transfer::server::TransferServerState>>,
}

/// Open (creating it if needed) the app database and build the shared
/// `AppState`: connection + performance pragmas + migrations. Shared by the
/// desktop app (`setup`) and headless runs (MCP server, CLI).
pub fn open_app_state(db_path: &std::path::Path) -> Result<AppState, crate::error::AppError> {
    info!("Opening database at: {:?}", db_path);
    let conn = rusqlite::Connection::open(db_path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    // WAL + synchronous=NORMAL is the recommended fast/durable combo: the
    // checkpoint guarantees crash-consistency and NORMAL only risks losing
    // the latest transactions on OS power loss (never DB corruption).
    // This is the single biggest write-throughput lever for the DbWriter.
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    // 128MB page cache (negative value = kilobytes) and mmap for fast reads.
    conn.pragma_update(None, "cache_size", -131072)?;
    conn.pragma_update(None, "mmap_size", 268435456)?;
    // Keep sort/intermediate results out of the disk for the json_each
    // grouping and ORDER BY queries.
    conn.pragma_update(None, "temp_store", "MEMORY")?;

    // Run migrations
    crate::db::schema::run_migrations(&conn)?;

    // R6: sweep orphaned HTML spool files (re-crawls, cleanup_orphans,
    // crashes). Best-effort: a failure here must never block startup.
    match crate::db::repos::sweep_html_spool(&conn) {
        Ok(n) if n > 0 => info!(
            "R6: barrido de spool HTML: {} archivos huérfanos eliminados",
            n
        ),
        Ok(_) => {}
        Err(e) => tracing::warn!("R6: barrido de spool HTML falló (se ignora): {}", e),
    }

    Ok(AppState {
        db: Mutex::new(conn),
        crawls: Arc::new(RwLock::new(HashMap::new())),
        seo_audits: Arc::new(RwLock::new(HashMap::new())),
        extractions: Arc::new(RwLock::new(HashMap::new())),
        recrawls: Arc::new(RwLock::new(HashMap::new())),
        results_cache: Arc::new(Mutex::new(lru::LruCache::new(
            NonZeroUsize::new(512).unwrap(),
        ))),
        transfer_server: std::sync::Mutex::new(None),
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    info!("Starting Open Crawler");

    let builder = {
        let base = tauri::Builder::default()
            .plugin(tauri_plugin_opener::init())
            .plugin(tauri_plugin_dialog::init())
            .plugin(tauri_plugin_fs::init())
            .plugin(tauri_plugin_notification::init())
            .plugin(tauri_plugin_process::init())
            .plugin(tauri_plugin_share::init())
            .plugin(tauri_plugin_updater::Builder::new().build());

        #[cfg(mobile)]
        {
            base.plugin(tauri_plugin_mobile_sharetarget::init())
        }
        #[cfg(not(mobile))]
        {
            // T57: single-instance y window-state son plugins solo de
            // escritorio — sus crates se compilan vacíos en Android/iOS
            // (`#![cfg(not(any(target_os = "android", target_os = "ios")))]`)
            // y registrarlos aquí rompía el build de Android.
            base.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                // A second launch restores and focuses the existing main window
                // (even if it was hidden to the tray) instead of opening a
                // second instance that would fight over the DB.
                crate::features::app::tray::show_main_window(app);
            }))
            .plugin(tauri_plugin_window_state::Builder::default().build())
            .on_window_event(|window, event| {
                crate::features::app::tray::handle_window_event(window, event);
            })
        }
    };

    let app = builder
        .setup(|app| {
            let app_data_dir = match app.path().app_data_dir() {
                Ok(dir) => dir,
                Err(e) => {
                    tracing::error!("Failed to get app data dir: {}", e);
                    return Err(e.into());
                }
            };

            if let Err(e) = std::fs::create_dir_all(&app_data_dir) {
                tracing::error!("Failed to create app data dir: {}", e);
                return Err(e.into());
            }

            let db_path = app_data_dir.join("open-crawler.db");
            let state = match open_app_state(&db_path) {
                Ok(state) => state,
                Err(e) => {
                    tracing::error!("Failed to open database: {}", e);
                    return Err(Box::new(e) as Box<dyn std::error::Error>);
                }
            };

            // Read the close-to-tray preference before moving the state into
            // Tauri's managed state; default is enabled on desktop.
            let minimize_to_tray = {
                let db = state.db.lock().map_err(|e| {
                    Box::new(crate::error::AppError::Crawl(e.to_string()))
                        as Box<dyn std::error::Error>
                })?;
                match crate::db::CrawlRepo::new(&db, None).get_setting("minimize_to_tray") {
                    Ok(Some(value)) => value != "false",
                    _ => true,
                }
            };
            app.manage(crate::features::app::tray::TrayPreferences::new(
                minimize_to_tray,
            ));

            app.manage(Arc::new(RwLock::new(state)));

            // System tray icon (desktop only): restores the main window or
            // quits the app. Mobile keeps the normal OS lifecycle.
            #[cfg(not(mobile))]
            crate::features::app::tray::setup_tray(app)?;

            // Shared HTTP client (connection pool + DNS reused across commands
            // instead of building a fresh client per request). Redirects are
            // followed manually by the crawler so chains can be captured; other
            // consumers hit fixed endpoints and handle 3xx themselves.
            let http_client = reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .gzip(true)
                .brotli(true)
                .build()
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
            app.manage(http_client);

            // Start the cron scheduler (background task, one tick per minute).
            {
                let app_handle = app.handle().clone();
                let state = app.state::<Arc<RwLock<AppState>>>().inner().clone();
                tauri::async_runtime::spawn(crate::features::schedule::scheduler::run_scheduler(
                    app_handle, state,
                ));
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // app
            crate::commands::is_mobile,
            crate::commands::get_platform,
            crate::commands::get_favicon,
            crate::commands::open_project_window,
            crate::commands::close_project_window,
            crate::commands::list_open_project_windows,
            crate::commands::is_project_window,
            // projects
            crate::commands::create_project,
            crate::commands::list_projects,
            crate::commands::get_project,
            crate::commands::rename_project,
            crate::commands::delete_project,
            crate::commands::get_project_stats,
            // crawl
            crate::commands::start_crawl,
            crate::commands::stop_crawl,
            crate::commands::get_crawl_status,
            crate::commands::get_running_crawls,
            crate::commands::check_resumable_crawl,
            crate::commands::get_last_crawl_config,
            crate::commands::check_js_rendering_available,
            crate::commands::resolve_sitemap_urls,
            // results
            crate::commands::get_results,
            crate::commands::get_filter_options,
            crate::commands::get_site_tree,
            crate::commands::get_site_tree_full,
            crate::commands::get_site_tree_stream,
            crate::commands::get_page_detail,
            crate::commands::get_page_id_by_url,
            crate::commands::get_semantic_issue_counts,
            crate::commands::get_page_html,
            crate::commands::inline_assets,
            crate::commands::recrawl_page,
            crate::commands::count_failed_pages,
            crate::commands::start_bulk_recrawl,
            crate::commands::get_recrawl_status,
            crate::commands::stop_recrawl,
            crate::commands::capture_page_screenshot,
            // analytics
            crate::commands::get_dashboard_stats,
            crate::commands::get_duplicate_groups,
            crate::commands::get_duplicate_groups_page,
            crate::commands::get_project_keywords,
            crate::commands::get_project_keywords_page,
            crate::commands::get_link_analysis,
            crate::commands::get_internal_linking,
            crate::commands::get_project_has_links,
            crate::commands::get_orphan_pages_page,
            crate::commands::get_dead_end_pages_page,
            crate::commands::get_top_anchors_page,
            crate::commands::get_external_domains_page,
            crate::commands::get_redirect_summary,
            crate::commands::get_redirect_chains_page,
            // snapshots
            crate::commands::list_crawl_snapshots,
            crate::commands::compare_crawls_page,
            crate::commands::get_snapshot_retention,
            crate::commands::set_snapshot_retention,
            // maintenance
            crate::commands::cleanup_orphans,
            crate::commands::get_storage_usage,
            crate::commands::clear_screenshots,
            crate::commands::vacuum_database,
            crate::commands::clear_caches,
            // pagespeed
            crate::commands::get_pagespeed_score,
            crate::commands::get_pagespeed_scores_bulk,
            // crux
            crate::commands::get_crux_record,
            // seo
            crate::commands::get_seo_audit,
            crate::commands::run_seo_audit,
            crate::commands::get_seo_overview,
            crate::commands::get_seo_category_issues,
            crate::commands::get_seo_issue_pages,
            crate::commands::get_health_score,
            crate::commands::run_seo_audit_all,
            crate::commands::get_seo_audit_status,
            crate::commands::stop_seo_audit,
            crate::commands::suggest_fix,
            // settings
            crate::commands::get_settings,
            crate::commands::save_settings,
            // schedule
            crate::commands::list_scheduled_jobs,
            crate::commands::create_scheduled_job,
            crate::commands::update_scheduled_job,
            crate::commands::delete_scheduled_job,
            // alerts
            crate::commands::get_alert_settings,
            crate::commands::save_alert_settings,
            crate::commands::test_alert_notification,
            // custom extraction
            crate::commands::get_custom_extractions,
            crate::commands::save_custom_extractions,
            crate::commands::test_custom_extraction,
            crate::commands::recompute_custom_extractions,
            crate::commands::run_page_custom_extraction,
            crate::commands::get_custom_extraction_results,
            crate::commands::get_custom_extraction_status,
            crate::commands::stop_custom_extraction_recompute,
            // export
            crate::commands::export_full,
            crate::commands::export_sitemap,
            crate::commands::export_report_pdf,
            crate::commands::open_report_pdf,
            // transfer
            crate::transfer::commands::export_package,
            crate::transfer::commands::import_package,
            crate::transfer::commands::start_transfer_server,
            crate::transfer::commands::stop_transfer_server,
            crate::transfer::commands::get_active_transfer,
            crate::transfer::commands::download_transfer,
            crate::transfer::commands::import_shared_intent,
            crate::transfer::commands::open_share_sheet,
            crate::transfer::commands::bt_send,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        #[cfg(all(not(mobile), target_os = "macos"))]
        if let tauri::RunEvent::Reopen { .. } = event {
            crate::features::app::tray::show_main_window(app_handle);
        }
        #[cfg(not(all(not(mobile), target_os = "macos")))]
        let _ = (app_handle, event);
    });
}
