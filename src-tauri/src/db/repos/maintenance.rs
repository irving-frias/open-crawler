use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::error::AppError;
use crate::models::{CacheClearReport, StorageUsage};

use super::{spool_root, CrawlRepo};

fn nonneg(value: i64) -> u64 {
    value.max(0) as u64
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            total += dir_size(&entry.path());
        } else if meta.is_file() {
            total += meta.len();
        }
    }
    total
}

/// One maintenance sweep (T15): delete rows whose parent is gone, across
/// every project-keyed table. Returns per-table deleted counts, so the UI
/// can report what was cleaned. Runs in a single transaction, children
/// before parents.
impl<'a> CrawlRepo<'a> {
    pub fn cleanup_orphans(&self) -> Result<BTreeMap<String, u64>, AppError> {
        // (report key, DELETE statement). Order matters: children first.
        const CLEANUPS: &[(&str, &str)] = &[
            (
                "crawl_snapshot_data",
                "DELETE FROM crawl_snapshot_data WHERE snapshot_id NOT IN (SELECT id FROM crawl_snapshots)",
            ),
            (
                "crawl_snapshots",
                "DELETE FROM crawl_snapshots WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "scheduled_jobs",
                "DELETE FROM scheduled_jobs WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "custom_extractions",
                "DELETE FROM custom_extractions WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "project_alert_settings",
                "DELETE FROM project_alert_settings WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "crawl_config",
                "DELETE FROM crawl_config WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "crawled_pages",
                "DELETE FROM crawled_pages WHERE config_id NOT IN (SELECT id FROM crawl_config)",
            ),
            (
                "page_links",
                "DELETE FROM page_links WHERE config_id NOT IN (SELECT id FROM crawl_config)",
            ),
            (
                "crawl_errors",
                "DELETE FROM crawl_errors WHERE config_id NOT IN (SELECT id FROM crawl_config)",
            ),
            (
                "page_issues",
                "DELETE FROM page_issues WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "page_keywords",
                "DELETE FROM page_keywords WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "seo_category_scores",
                "DELETE FROM seo_category_scores WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "seo_check_issues",
                "DELETE FROM seo_check_issues WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "project_seo_counts",
                "DELETE FROM project_seo_counts WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "crawl_sessions",
                "DELETE FROM crawl_sessions WHERE project_id NOT IN (SELECT id FROM projects)",
            ),
            (
                "crawl_queue",
                "DELETE FROM crawl_queue WHERE session_id NOT IN (SELECT id FROM crawl_sessions)",
            ),
        ];

        let tx = self.conn.unchecked_transaction()?;
        let mut report = BTreeMap::new();
        for (table, sql) in CLEANUPS {
            let deleted = tx.execute(sql, params![])?;
            report.insert(table.to_string(), deleted as u64);
        }
        tx.commit()?;
        Ok(report)
    }

    /// Paths of the main database file and its WAL companion, derived from
    /// `PRAGMA database_list`. Both are `None` for in-memory databases.
    fn database_paths(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        let file: String = self
            .conn
            .query_row(
                "SELECT file FROM pragma_database_list WHERE name = 'main'",
                [],
                |row| row.get(0),
            )
            .unwrap_or_default();
        if file.is_empty() {
            return (None, None);
        }
        let path = PathBuf::from(&file);
        let wal = PathBuf::from(format!("{file}-wal"));
        (Some(path), Some(wal))
    }

    fn database_file_bytes(&self) -> (u64, u64) {
        let (db, wal) = self.database_paths();
        (
            db.as_deref().map(file_len).unwrap_or(0),
            wal.as_deref().map(file_len).unwrap_or(0),
        )
    }

    fn count(&self, sql: &str) -> Result<u64, AppError> {
        let value: i64 = self.conn.query_row(sql, [], |row| row.get(0))?;
        Ok(nonneg(value))
    }

    /// Current disk footprint of the database, HTML spool and screenshots,
    /// together with cached PageSpeed/CrUX entries and row totals.
    pub fn storage_usage(&self) -> Result<StorageUsage, AppError> {
        let (db_bytes, wal_bytes) = self.database_file_bytes();
        let html_spool_bytes = spool_root(self.conn)
            .map(|root| dir_size(&root))
            .unwrap_or(0);
        let (screenshots_bytes, screenshots_count): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(LENGTH(screenshot_png)), 0), COUNT(*)
             FROM crawled_pages WHERE screenshot_png IS NOT NULL",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        Ok(StorageUsage {
            db_bytes,
            wal_bytes,
            html_spool_bytes,
            screenshots_bytes: nonneg(screenshots_bytes),
            screenshots_count: nonneg(screenshots_count),
            pages: self.count("SELECT COUNT(*) FROM crawled_pages")?,
            snapshots: self.count("SELECT COUNT(*) FROM crawl_snapshots")?,
            pagespeed_cached: self.count(
                "SELECT COUNT(*) FROM crawled_pages
                 WHERE pagespeed_json IS NOT NULL OR pagespeed_score IS NOT NULL",
            )?,
            crux_cached: self.count("SELECT COUNT(*) FROM crux_cache")?,
        })
    }

    /// Drops every stored screenshot BLOB (content is re-captured on demand)
    /// and returns how many rows were cleared.
    pub fn clear_screenshots(&self) -> Result<u64, AppError> {
        let changed = self.conn.execute(
            "UPDATE crawled_pages SET screenshot_png = NULL
             WHERE screenshot_png IS NOT NULL",
            [],
        )?;
        Ok(changed as u64)
    }

    /// Rebuilds the database file to reclaim free pages and returns the bytes
    /// freed (main DB + WAL before minus after). The WAL is checkpointed and
    /// truncated so the measurement reflects the compacted file.
    pub fn vacuum_database(&self) -> Result<u64, AppError> {
        let (db_before, wal_before) = self.database_file_bytes();
        let before = db_before + wal_before;
        self.conn.execute_batch("VACUUM")?;
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
        let (db_after, wal_after) = self.database_file_bytes();
        let after = db_after + wal_after;
        Ok(before.saturating_sub(after))
    }

    /// Empties the in-memory results cache and the persisted API caches
    /// (PageSpeed fields on pages, CrUX origin records).
    pub fn clear_caches(&self) -> Result<CacheClearReport, AppError> {
        let results_cache_entries = match self.results_cache {
            Some(cache) => {
                let mut guard = cache.lock().map_err(|e| AppError::Crawl(e.to_string()))?;
                let entries = guard.len() as u64;
                guard.clear();
                entries
            }
            None => 0,
        };
        let pagespeed_entries = self.conn.execute(
            "UPDATE crawled_pages
             SET pagespeed_score = NULL,
                 pagespeed_json = NULL,
                 pagespeed_fetched_at = NULL
             WHERE pagespeed_score IS NOT NULL OR pagespeed_json IS NOT NULL",
            [],
        )? as u64;
        let crux_entries = self.conn.execute("DELETE FROM crux_cache", [])? as u64;
        Ok(CacheClearReport {
            results_cache_entries,
            pagespeed_entries,
            crux_entries,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use crate::{ResultsCacheArc, ResultsCacheKey};
    use lru::LruCache;
    use rusqlite::Connection;
    use std::num::NonZeroUsize;
    use std::sync::{Arc, Mutex};

    fn seed(conn: &Connection) {
        run_migrations(conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES
                ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at) VALUES
                ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
    }

    fn file_conn(dir: &tempfile::TempDir) -> &'static Connection {
        let conn = Box::leak(Box::new(
            Connection::open(dir.path().join("test.db")).unwrap(),
        ));
        seed(conn);
        conn
    }

    fn cache_key() -> ResultsCacheKey {
        ResultsCacheKey {
            project_id: "p1".to_string(),
            page: 1,
            page_size: 50,
            semantic_issue_type: None,
            search: None,
            status_filter: Vec::new(),
            severity_filter: Vec::new(),
            domain_filter: None,
            depth_filter: None,
            missing_title: false,
            duplicate_title: false,
            noindex_only: false,
            is_404: false,
        }
    }

    #[test]
    fn storage_usage_reports_files_and_rows() {
        let dir = tempfile::TempDir::new().unwrap();
        let conn = file_conn(&dir);
        conn.execute(
            "INSERT INTO crawled_pages
                (id, config_id, project_id, url, crawl_timestamp, screenshot_png,
                 pagespeed_score, pagespeed_json)
             VALUES ('pg1', 'cfg', 'p1', 'https://x.com/', '2026-01-01T00:00:00Z',
                     ?1, 90.0, '{}')",
            params![vec![7u8; 4096]],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO crux_cache (origin, record_json) VALUES ('https://x.com', '{}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO crawl_snapshots (id, project_id, config_id, snapshot_time)
             VALUES ('snap1', 'p1', 'cfg', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        let spool_dir = dir.path().join("test_html_spool").join("p1");
        fs::create_dir_all(&spool_dir).unwrap();
        fs::write(spool_dir.join("pg1.html.gz"), vec![1u8; 1234]).unwrap();

        let repo = CrawlRepo::new(conn, None);
        let usage = repo.storage_usage().unwrap();
        assert!(usage.db_bytes > 0);
        assert_eq!(usage.html_spool_bytes, 1234);
        assert_eq!(usage.screenshots_bytes, 4096);
        assert_eq!(usage.screenshots_count, 1);
        assert_eq!(usage.pages, 1);
        assert_eq!(usage.snapshots, 1);
        assert_eq!(usage.pagespeed_cached, 1);
        assert_eq!(usage.crux_cached, 1);

        assert_eq!(repo.clear_screenshots().unwrap(), 1);
        assert_eq!(repo.clear_screenshots().unwrap(), 0);
        let after = repo.storage_usage().unwrap();
        assert_eq!(after.screenshots_count, 0);
        assert_eq!(after.screenshots_bytes, 0);
        // Pages and their other data remain untouched.
        assert_eq!(after.pages, 1);
        assert_eq!(after.pagespeed_cached, 1);
    }

    #[test]
    fn clear_caches_empties_memory_db_and_crux() {
        let dir = tempfile::TempDir::new().unwrap();
        let conn = file_conn(&dir);
        conn.execute(
            "INSERT INTO crawled_pages
                (id, config_id, project_id, url, crawl_timestamp,
                 pagespeed_score, pagespeed_json, pagespeed_fetched_at)
             VALUES ('pg1', 'cfg', 'p1', 'https://x.com/', '2026-01-01T00:00:00Z',
                     88.0, '{}', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO crux_cache (origin, record_json) VALUES ('https://x.com', '{}')",
            [],
        )
        .unwrap();

        let cache: ResultsCacheArc =
            Arc::new(Mutex::new(LruCache::new(NonZeroUsize::new(4).unwrap())));
        cache.lock().unwrap().put(cache_key(), (Vec::new(), 0));
        let repo = CrawlRepo::new(conn, Some(&cache));

        let report = repo.clear_caches().unwrap();
        assert_eq!(
            report,
            CacheClearReport {
                results_cache_entries: 1,
                pagespeed_entries: 1,
                crux_entries: 1,
            }
        );
        assert_eq!(cache.lock().unwrap().len(), 0);
        let usage = repo.storage_usage().unwrap();
        assert_eq!(usage.pagespeed_cached, 0);
        assert_eq!(usage.crux_cached, 0);
        assert_eq!(usage.pages, 1);
        assert_eq!(repo.clear_caches().unwrap(), CacheClearReport::default());
    }

    #[test]
    fn vacuum_database_reports_freed_bytes() {
        let dir = tempfile::TempDir::new().unwrap();
        let conn = file_conn(&dir);
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        let blob = "x".repeat(512 * 1024);
        conn.execute(
            "INSERT INTO crawled_pages
                (id, config_id, project_id, url, crawl_timestamp, html_body)
             VALUES ('big', 'cfg', 'p1', 'https://x.com/big', '2026-01-01T00:00:00Z', ?1)",
            params![blob],
        )
        .unwrap();
        conn.execute("DELETE FROM crawled_pages WHERE id = 'big'", [])
            .unwrap();

        let repo = CrawlRepo::new(conn, None);
        let before = repo.storage_usage().unwrap();
        assert!(before.db_bytes + before.wal_bytes > 400 * 1024);
        let freed = repo.vacuum_database().unwrap();
        assert!(freed > 300 * 1024, "freed={freed}");
        let after = repo.storage_usage().unwrap();
        assert!(after.db_bytes + after.wal_bytes < before.db_bytes + before.wal_bytes);
    }
}
