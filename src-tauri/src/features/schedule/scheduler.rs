use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;
use tracing::{error, info, warn};

use crate::db::CrawlRepo;
use crate::error::AppError;
use crate::features::crawl::commands::start_crawl_internal;
use crate::models::CrawlConfig;
use crate::AppState;

use crate::db::repos::schedule::{compute_next_run, now_rfc3339_secs};

const TICK_INTERVAL_SECS: u64 = 60;

/// Payload of the `scheduled-job-ran` event. `catch_up` is true when the job
/// was overdue and fired by the startup catch-up instead of a regular tick.
pub fn scheduled_job_event(job_id: &str, project_id: &str, catch_up: bool) -> serde_json::Value {
    serde_json::json!({
        "job_id": job_id,
        "project_id": project_id,
        "catch_up": catch_up,
    })
}

/// Background task that polls for due `scheduled_jobs` once a minute and
/// launches their crawls. Runs for the lifetime of the app process.
pub async fn run_scheduler(app: AppHandle, state: Arc<RwLock<AppState>>) {
    info!("Scheduler started (tick: {}s)", TICK_INTERVAL_SECS);

    // Catch up on jobs that became due while the app was not running (or the
    // machine was asleep). Runs once before the periodic ticks so a job missed
    // overnight fires as soon as the app opens again.
    if let Err(e) = run_due_jobs(&app, &state, true).await {
        error!("Scheduler catch-up failed: {}", e);
    }

    let mut tick = tokio::time::interval(Duration::from_secs(TICK_INTERVAL_SECS));
    // The first tick fires immediately; skip it since the catch-up already ran
    // and regular jobs are evaluated on subsequent ticks.
    tick.tick().await;

    loop {
        tick.tick().await;
        if let Err(e) = run_due_jobs(&app, &state, false).await {
            error!("Scheduler tick failed: {}", e);
        }
    }
}

async fn run_due_jobs(
    app: &AppHandle,
    state: &Arc<RwLock<AppState>>,
    catch_up: bool,
) -> Result<(), AppError> {
    let now = now_rfc3339_secs();

    let jobs = {
        let state = state.clone();
        let now = now.clone();
        tokio::task::spawn_blocking(move || {
            let state_read = state.blocking_read();
            let db = state_read
                .db
                .lock()
                .map_err(|e| AppError::Crawl(e.to_string()))?;
            let repo = CrawlRepo::new(&db, None);
            repo.get_due_scheduled_jobs(&now)
        })
        .await
        .map_err(|e| AppError::Crawl(format!("Scheduler DB worker panicked: {e}")))?
    }?;

    for job in jobs {
        // Never run two crawls of the same project at once.
        {
            let state_read = state.read().await;
            let crawls = state_read.crawls.read().await;
            if crawls.contains_key(&job.project_id) {
                warn!(
                    "Scheduled job {} skipped: crawl already running for project {}",
                    job.id, job.project_id
                );
                advance_next_run(state, &job).await;
                continue;
            }
        }

        info!(
            "Scheduled job {} firing for project {}",
            job.id, job.project_id
        );

        advance_next_run(state, &job).await;

        let mut config: CrawlConfig = match serde_json::from_str(&job.config_json) {
            Ok(c) => c,
            Err(e) => {
                error!("Scheduled job {} has invalid config_json: {}", job.id, e);
                continue;
            }
        };
        // Marks the crawl as scheduled so the engine runs the alert check
        // once the crawl snapshot exists (manual crawls never alert).
        config.scheduled_job_id = Some(job.id.clone());

        let _ = app.emit(
            "scheduled-job-ran",
            scheduled_job_event(&job.id, &job.project_id, catch_up),
        );

        if let Err(e) =
            start_crawl_internal(app.clone(), state.clone(), config, &job.project_id, true).await
        {
            error!("Failed to run scheduled job {}: {}", job.id, e);
        }
    }

    Ok(())
}

/// Records `last_run` and rolls `next_run` forward to the following cron
/// occurrence so the same due job does not fire again on the next tick.
async fn advance_next_run(state: &Arc<RwLock<AppState>>, job: &crate::models::ScheduledJob) {
    let now = now_rfc3339_secs();
    let job_id = job.id.clone();
    let cron_expression = job.cron_expression.clone();
    let state = state.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let state_read = state.blocking_read();
        let db = state_read
            .db
            .lock()
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        let repo = CrawlRepo::new(&db, None);
        repo.set_job_last_run(&job_id, &now)?;
        if let Some(next) = compute_next_run(&cron_expression, &now)? {
            repo.set_job_next_run(&job_id, &next)?;
        }
        Ok::<(), AppError>(())
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduled_job_event_marks_catch_up_only_when_requested() {
        let tick = scheduled_job_event("job-1", "proj-1", false);
        assert_eq!(tick["job_id"], "job-1");
        assert_eq!(tick["project_id"], "proj-1");
        assert_eq!(tick["catch_up"], false);

        let catch_up = scheduled_job_event("job-2", "proj-2", true);
        assert_eq!(catch_up["job_id"], "job-2");
        assert_eq!(catch_up["project_id"], "proj-2");
        assert_eq!(catch_up["catch_up"], true);
    }
}
