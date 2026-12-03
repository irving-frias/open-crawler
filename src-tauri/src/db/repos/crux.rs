use rusqlite::params;
use rusqlite::OptionalExtension;

use crate::crux::{CruxRecord, CRUX_CACHE_TTL_DAYS};
use crate::error::AppError;

use super::CrawlRepo;

impl<'a> CrawlRepo<'a> {
    /// Returns the cached CrUX origin record only if it was fetched
    /// within the TTL. Returns `None` when there is no stored record, it
    /// is older than the TTL, or the stored JSON no longer parses — in all
    /// three cases the caller must re-fetch from the API.
    ///
    /// Freshness is evaluated in SQLite (`datetime('now', ...)`), so the
    /// comparison uses the same clock that stamped `fetched_at`.
    pub fn get_cached_crux(&self, origin: &str) -> Result<Option<CruxRecord>, AppError> {
        let max_age = format!("-{} days", CRUX_CACHE_TTL_DAYS);
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT record_json FROM crux_cache
                 WHERE origin = ?1 AND fetched_at >= datetime('now', ?2)",
                params![origin, max_age],
                |row| row.get(0),
            )
            .optional()?;
        Ok(json.and_then(|json| serde_json::from_str::<CruxRecord>(&json).ok()))
    }

    pub fn save_crux(&self, origin: &str, record: &CruxRecord) -> Result<(), AppError> {
        let json = serde_json::to_string(record)?;
        self.conn.execute(
            "INSERT INTO crux_cache (origin, record_json, fetched_at)
             VALUES (?1, ?2, datetime('now'))
             ON CONFLICT(origin) DO UPDATE SET
                 record_json = excluded.record_json,
                 fetched_at = datetime('now')",
            params![origin, json],
        )?;
        Ok(())
    }

    /// CWV summary for the report (F2-T02): the fresh cached CrUX record
    /// of every distinct origin of the project's crawled pages, plus the
    /// stored lab PageSpeed aggregate (pages with a score + average).
    /// Origins without a fresh cached record are simply absent — the
    /// export never calls the CrUX API, so no live data means the section
    /// reports "No configurado" instead of inventing numbers.
    pub fn get_cwv_summary(
        &self,
        project_id: &str,
    ) -> Result<(Vec<CruxRecord>, u32, Option<f64>), AppError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT
               CASE WHEN instr(substr(url, instr(url, '://') + 3), '/') > 0
                    THEN substr(url, 1, instr(url, '://') + 2
                         + instr(substr(url, instr(url, '://') + 3), '/') - 1)
                    ELSE url END
             FROM crawled_pages
             WHERE project_id = ?1 AND url LIKE '%://%'",
        )?;
        let raw_origins: Vec<String> = stmt
            .query_map(params![project_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        let mut origins = Vec::new();
        for raw in raw_origins {
            // Validates the SQL-derived origin (scheme + host, no path);
            // malformed rows are skipped instead of breaking the report.
            if let Ok(origin) = crate::crux::origin_of(&raw) {
                if let Some(record) = self.get_cached_crux(&origin)? {
                    origins.push(record);
                }
            }
        }
        let (pages, avg): (i64, Option<f64>) = self.conn.query_row(
            "SELECT COUNT(*), AVG(pagespeed_score) FROM crawled_pages
             WHERE project_id = ?1 AND pagespeed_score IS NOT NULL",
            params![project_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((origins, pages as u32, avg))
    }
}
