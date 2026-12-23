use serde::Serialize;

/// Footprint of the local database and its cached files on disk, plus the
/// row counts that back the cleanup actions in Settings.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct StorageUsage {
    pub db_bytes: u64,
    pub wal_bytes: u64,
    pub html_spool_bytes: u64,
    pub screenshots_bytes: u64,
    pub screenshots_count: u64,
    pub pages: u64,
    pub snapshots: u64,
    pub pagespeed_cached: u64,
    pub crux_cached: u64,
}

/// What `clear_caches` removed: in-memory results pages, cached PageSpeed
/// responses and cached CrUX origin records.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct CacheClearReport {
    pub results_cache_entries: u64,
    pub pagespeed_entries: u64,
    pub crux_entries: u64,
}
