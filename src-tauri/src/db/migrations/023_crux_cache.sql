-- CrUX field-data cache (T31): one row per origin. CrUX is a 28-day
-- rolling window refreshed weekly, so origin records are trusted for 7
-- days (CRUX_CACHE_TTL_DAYS). URL-level records are never cached: they
-- are queried live (<1 s) and fall back to this table when the URL has
-- no data of its own.
CREATE TABLE IF NOT EXISTS crux_cache (
    origin TEXT PRIMARY KEY,
    record_json TEXT NOT NULL,
    fetched_at TEXT NOT NULL DEFAULT (datetime('now'))
);
