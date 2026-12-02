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
}
