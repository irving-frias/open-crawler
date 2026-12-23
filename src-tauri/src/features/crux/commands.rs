use std::sync::Arc;

use tauri::State;
use tokio::sync::RwLock;

use crate::crux::{origin_of, query_crux, CruxRecord, CruxTarget};
use crate::error::AppError;
use crate::features::{with_repo, with_repo_arc};
use crate::AppState;

/// Resolves the CrUX record for `url` through `fetch`:
///
/// 1. Live query at URL level — the most specific data.
/// 2. If the URL has no data (404), the cached origin record when fresh.
/// 3. Otherwise a live query at origin level, saved to the cache.
///
/// `fetch` is any async function `CruxTarget -> Option<CruxRecord>` (the
/// Tauri command passes the real API call; tests pass a scripted fake).
/// A fetch failure at URL level fails the whole resolution — the origin
/// is only a fallback for *missing data*, not for errors.
pub(crate) async fn resolve_crux_record<F, Fut>(
    state: &Arc<RwLock<AppState>>,
    url: &str,
    fetch: F,
) -> Result<CruxRecord, AppError>
where
    F: Fn(CruxTarget) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = Result<Option<CruxRecord>, AppError>> + Send,
{
    let origin = origin_of(url)?;

    if let Some(record) = fetch(CruxTarget::Url(url.to_string())).await? {
        return Ok(record);
    }

    let origin_lookup = origin.clone();
    let cached = with_repo_arc(state, move |repo| repo.get_cached_crux(&origin_lookup)).await?;
    if let Some(mut record) = cached {
        record.cached = true;
        return Ok(record);
    }

    let record = fetch(CruxTarget::Origin(origin.clone()))
        .await?
        .ok_or_else(|| {
            AppError::Crux(
                "Sin datos de campo para esta URL ni su origen: el sitio aún no tiene suficientes visitas reales en Chrome".to_string(),
            )
        })?;
    let origin_save = origin.clone();
    let record_save = record.clone();
    let _ = with_repo_arc(state, move |repo| {
        repo.save_crux(&origin_save, &record_save)
    })
    .await;
    Ok(record)
}

/// Returns the CrUX field-data record (p75 LCP/INP/CLS, last 28 days,
/// phones) for `url`, falling back to its origin when the URL has no data
/// of its own. Origin records are cached for 7 days.
///
/// `project_id` is accepted for API symmetry with the PageSpeed commands;
/// the cache is per-origin and shared across projects, so it is not used.
///
/// CrUX needs a Google Cloud API key with the Chrome UX Report API
/// enabled — the same `pagespeed_api_key` the PageSpeed client already
/// uses. Without a key the command fails with a clear message instead of
/// calling the API keyless (unlike PSI, CrUX does not work without one).
#[tauri::command]
pub async fn get_crux_record(
    state: State<'_, Arc<RwLock<AppState>>>,
    http: State<'_, reqwest::Client>,
    project_id: String,
    url: String,
) -> Result<CruxRecord, AppError> {
    let _ = project_id;
    let api_key = with_repo(&state, |repo| {
        crate::secrets::get(repo, "pagespeed_api_key")
    })
    .await?
    .filter(|k| !k.is_empty())
    .ok_or_else(|| {
        AppError::Crux(
            "Falta la clave de API de Google (la misma de PageSpeed): configúrala en Ajustes y habilita la API Chrome UX Report en Google Cloud".to_string(),
        )
    })?;
    let client = http.inner().clone();
    let fetch = move |target: CruxTarget| {
        let client = client.clone();
        let api_key = api_key.clone();
        async move { query_crux(&client, &target, &api_key).await }
    };
    resolve_crux_record(state.inner(), &url, fetch).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use rusqlite::Connection;
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    fn url_record(url: &str) -> CruxRecord {
        CruxRecord {
            level: "url".to_string(),
            origin: "https://x.com".to_string(),
            url: Some(url.to_string()),
            lcp_p75_ms: Some(2200),
            inp_p75_ms: Some(180),
            cls_p75: Some(0.04),
            collection_start: Some("2026-10-05".to_string()),
            collection_end: Some("2026-11-01".to_string()),
            cached: false,
        }
    }

    fn origin_record() -> CruxRecord {
        CruxRecord {
            level: "origin".to_string(),
            origin: "https://x.com".to_string(),
            url: None,
            lcp_p75_ms: Some(2500),
            inp_p75_ms: Some(200),
            cls_p75: Some(0.10),
            collection_start: Some("2026-10-05".to_string()),
            collection_end: Some("2026-11-01".to_string()),
            cached: false,
        }
    }

    type ScriptedFetch = dyn Fn(
            CruxTarget,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<CruxRecord>, AppError>> + Send>,
        > + Send
        + Sync;

    fn scripted_fetch(
        calls: Arc<AtomicUsize>,
        url_data: Option<CruxRecord>,
        origin_data: Option<CruxRecord>,
    ) -> Box<ScriptedFetch> {
        Box::new(move |target: CruxTarget| {
            calls.fetch_add(1, Ordering::SeqCst);
            let data = match target {
                CruxTarget::Url(_) => url_data.clone(),
                CruxTarget::Origin(_) => origin_data.clone(),
            };
            Box::pin(async move { Ok(data) })
        })
    }

    #[tokio::test]
    async fn url_level_wins_without_touching_origin() {
        let state = test_state();
        let calls = Arc::new(AtomicUsize::new(0));
        let record = resolve_crux_record(
            &state,
            "https://x.com/a",
            scripted_fetch(
                calls.clone(),
                Some(url_record("https://x.com/a")),
                Some(origin_record()),
            ),
        )
        .await
        .unwrap();
        assert_eq!(record.level, "url");
        assert_eq!(record.lcp_p75_ms, Some(2200));
        assert!(!record.cached);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "origin never queried");
    }

    #[tokio::test]
    async fn url_without_data_falls_back_to_live_origin_and_caches_it() {
        let state = test_state();
        let calls = Arc::new(AtomicUsize::new(0));
        let record = resolve_crux_record(
            &state,
            "https://x.com/rare",
            scripted_fetch(calls.clone(), None, Some(origin_record())),
        )
        .await
        .unwrap();
        assert_eq!(record.level, "origin");
        assert_eq!(record.lcp_p75_ms, Some(2500));
        assert!(!record.cached);
        assert_eq!(calls.load(Ordering::SeqCst), 2, "url miss + origin fetch");

        // Second resolution: the URL is still queried live (URL-first by
        // design), but the origin record comes from the cache — the origin
        // API is not called again.
        let second = resolve_crux_record(
            &state,
            "https://x.com/other",
            scripted_fetch(calls.clone(), None, Some(origin_record())),
        )
        .await
        .unwrap();
        assert!(second.cached);
        assert_eq!(second.level, "origin");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "url miss + cached origin (origin API not called again)"
        );
    }

    #[tokio::test]
    async fn no_data_anywhere_is_a_clear_error() {
        let state = test_state();
        let calls = Arc::new(AtomicUsize::new(0));
        let err = resolve_crux_record(
            &state,
            "https://x.com/rare",
            scripted_fetch(calls.clone(), None, None),
        )
        .await
        .unwrap_err();
        assert!(
            err.to_string().contains("Sin datos de campo"),
            "error was: {err}"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn url_fetch_error_fails_without_origin_fallback() {
        let state = test_state();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_in = calls.clone();
        let fetch = move |target: CruxTarget| {
            calls_in.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                match target {
                    CruxTarget::Url(_) => Err(AppError::Crux("boom".to_string())),
                    CruxTarget::Origin(_) => Ok(Some(origin_record())),
                }
            })
        };
        let err = resolve_crux_record(&state, "https://x.com/a", fetch)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("boom"), "error was: {err}");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "errors are not masked by the origin fallback"
        );
    }

    #[tokio::test]
    async fn stale_origin_cache_refetches() {
        let state = test_state();
        let calls = Arc::new(AtomicUsize::new(0));
        resolve_crux_record(
            &state,
            "https://x.com/a",
            scripted_fetch(calls.clone(), None, Some(origin_record())),
        )
        .await
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Age the cached row past the 7-day TTL: the next resolution
        // re-fetches the origin instead of serving the stale record.
        {
            let guard = state.read().await;
            let db = guard.db.lock().unwrap();
            db.execute(
                "UPDATE crux_cache SET fetched_at = datetime('now', '-8 days') WHERE origin = 'https://x.com'",
                [],
            )
            .unwrap();
        }
        let record = resolve_crux_record(
            &state,
            "https://x.com/b",
            scripted_fetch(calls.clone(), None, Some(origin_record())),
        )
        .await
        .unwrap();
        assert!(!record.cached);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            4,
            "url miss + origin re-fetch"
        );
    }
}
