use rusqlite::params;
use rusqlite::OptionalExtension;
use std::path::Path;

use crate::error::AppError;
use crate::models::{CrawlResult, FilterOptions, PageDetail, PageLink};
use crate::ResultsCacheKey;

use super::crawl::deserialize_rel_tokens;
use super::{
    compress_png, decompress_png, read_html_body, read_html_body_root, spool_root, CrawlRepo,
};

impl<'a> CrawlRepo<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn get_results(
        &self,
        project_id: &str,
        page: u32,
        page_size: u32,
        semantic_issue_type: Option<&str>,
        search: Option<&str>,
        status_filter: Option<&[u32]>,
        severity_filter: Option<&[String]>,
        domain_filter: Option<&str>,
        depth_filter: Option<u32>,
        missing_title: bool,
        duplicate_title: bool,
        noindex_only: bool,
        is_404: bool,
    ) -> Result<(Vec<CrawlResult>, u32), AppError> {
        let cache_key = ResultsCacheKey {
            project_id: project_id.to_string(),
            page,
            page_size,
            semantic_issue_type: semantic_issue_type.map(|s| s.to_string()),
            search: search.map(|s| s.to_string()),
            status_filter: status_filter.unwrap_or_default().to_vec(),
            severity_filter: severity_filter.unwrap_or_default().to_vec(),
            domain_filter: domain_filter.map(|s| s.to_string()),
            depth_filter,
            missing_title,
            duplicate_title,
            noindex_only,
            is_404,
        };

        if let Some(cache_arc) = self.results_cache {
            let mut cache = cache_arc.lock().unwrap();
            if let Some(cached) = cache.get(&cache_key) {
                return Ok(cached.clone());
            }
        }

        let offset = (page - 1) * page_size;

        let mut and_clauses = vec!["project_id = ?1".to_string()];
        let mut filter_clauses: Vec<String> = Vec::new();
        let mut param_index = 2u32;

        // Text search narrows whatever facet union is active, so it stays ANDed.
        if let Some(s) = search {
            if !s.is_empty() {
                and_clauses.push(format!(
                    "(url LIKE ?{} OR title LIKE ?{} OR h1 LIKE ?{})",
                    param_index, param_index, param_index
                ));
                param_index += 1;
            }
        }

        if let Some(_issue_type) = semantic_issue_type {
            filter_clauses.push(format!(
                "EXISTS (SELECT 1 FROM page_issues pi WHERE pi.page_id = crawled_pages.id AND pi.project_id = crawled_pages.project_id AND pi.issue_type = ?{})",
                param_index
            ));
            param_index += 1;
        }

        if let Some(statuses) = status_filter {
            if !statuses.is_empty() {
                let placeholders: Vec<String> = statuses
                    .iter()
                    .map(|_| {
                        let idx = param_index;
                        param_index += 1;
                        format!("?{}", idx)
                    })
                    .collect();
                filter_clauses.push(format!("status_code IN ({})", placeholders.join(",")));
            }
        }

        if let Some(severities) = severity_filter {
            if !severities.is_empty() {
                let placeholders: Vec<String> = severities
                    .iter()
                    .map(|_| {
                        let idx = param_index;
                        param_index += 1;
                        format!("?{}", idx)
                    })
                    .collect();
                filter_clauses.push(format!(
                    "EXISTS (SELECT 1 FROM page_issues pi WHERE pi.page_id = crawled_pages.id AND pi.project_id = crawled_pages.project_id AND pi.severity IN ({}))",
                    placeholders.join(",")
                ));
            }
        }

        if let Some(domain) = domain_filter {
            if !domain.is_empty() {
                filter_clauses.push(format!(
                    "(url LIKE ?{} OR url LIKE ?{})",
                    param_index,
                    param_index + 1
                ));
                param_index += 2;
            }
        }

        if let Some(_depth) = depth_filter {
            filter_clauses.push(format!("depth <= ?{}", param_index));
            param_index += 1;
        }

        if missing_title {
            filter_clauses.push("(title IS NULL OR trim(title) = '')".to_string());
        }

        if duplicate_title {
            // Correlated COUNT over the whole project is O(n^2); the new
            // (project_id, title) index turns this into a short-circuiting
            // index range scan looking for a second row with the same title.
            filter_clauses.push(
                "title IS NOT NULL AND trim(title) <> '' AND EXISTS (
                    SELECT 1 FROM crawled_pages c2
                    WHERE c2.project_id = crawled_pages.project_id
                      AND c2.title = crawled_pages.title
                      AND c2.id != crawled_pages.id
                 )"
                .to_string(),
            );
        }

        if noindex_only {
            filter_clauses.push("is_indexable = 0".to_string());
        }

        if is_404 {
            filter_clauses.push("status_code = 404".to_string());
        }

        // Selected filters are unions (OR): a page matches if it satisfies ANY
        // active filter. Only the project scoping and the text search are ANDed.
        if !filter_clauses.is_empty() {
            and_clauses.push(format!("({})", filter_clauses.join(" OR ")));
        }

        let where_sql = and_clauses.join(" AND ");
        let count_sql = format!("SELECT COUNT(*) FROM crawled_pages WHERE {}", where_sql);
        // Con búsqueda de texto, forzar el índice de cobertura
        // idx_pages_search: el planificador prefiere idx_pages_project_ts
        // (sirve el ORDER BY sin sort) y acaba leyendo la tabla por fila
        // para evaluar los LIKE, que en filas de ~66 KB con overflow son
        // ~126 s a 100k. Con el índice forzado la página se resuelve desde
        // el índice y solo se leen las 50 filas devueltas (T14).
        let search_index_hint = if search.is_some_and(|s| !s.is_empty()) {
            "INDEXED BY idx_pages_search"
        } else {
            ""
        };
        // Note: html_body is intentionally excluded from the list projection. It
        // is only served by get_page_detail/get_page_html, so list queries stay
        // small (less IPC payload, no per-row gzip+base64 decompression) and the
        // results cache does not hold megabytes of raw HTML.
        //
        // The same reasoning applies to the large per-page JSON blobs
        // (hreflang_json, keywords_json, og_json, pagespeed_json,
        // seo_audit_json, response_headers_json): the list view only reads
        // scalar columns plus semantic_issues_json, so shipping those blobs
        // over IPC (and storing them in the results cache) is pure overhead.
        // get_page_detail/get_seo_audit serve them on demand.
        let query_sql = format!(
            "SELECT id, config_id, project_id, url, status_code, title, meta_description, h1, canonical, size_bytes, load_time_ms, is_indexable, depth, parent_url, crawl_timestamp, html_lang, semantic_issues_json, readability_score, content_hash, duplicate_group_id, pagespeed_score, seo_score, blocked, redirect_from_url, custom_extractions_json, extraction_html_truncated
             FROM crawled_pages {} WHERE {}
             ORDER BY crawl_timestamp DESC
             LIMIT ?{} OFFSET ?{}",
            search_index_hint, where_sql, param_index, param_index + 1
        );

        // Build params for count query
        let mut count_params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        count_params.push(Box::new(project_id.to_string()));
        if let Some(s) = search {
            if !s.is_empty() {
                count_params.push(Box::new(format!("%{}%", s)));
            }
        }
        if let Some(issue_type) = semantic_issue_type {
            count_params.push(Box::new(issue_type.to_string()));
        }
        if let Some(statuses) = status_filter {
            for s in statuses {
                count_params.push(Box::new(*s as i32));
            }
        }
        if let Some(severities) = severity_filter {
            for sev in severities {
                count_params.push(Box::new(sev.clone()));
            }
        }
        if let Some(domain) = domain_filter {
            if !domain.is_empty() {
                count_params.push(Box::new(format!("https://{}/%", domain)));
                count_params.push(Box::new(format!("http://{}/%", domain)));
            }
        }
        if let Some(depth) = depth_filter {
            count_params.push(Box::new(depth as i32));
        }

        let total: u32 = self.conn.query_row(
            &count_sql,
            rusqlite::params_from_iter(count_params.iter().map(|p| p.as_ref())),
            |row| row.get(0),
        )?;

        // Build params for query (same base + limit/offset)
        let mut query_params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        query_params.push(Box::new(project_id.to_string()));
        if let Some(s) = search {
            if !s.is_empty() {
                query_params.push(Box::new(format!("%{}%", s)));
            }
        }
        if let Some(issue_type) = semantic_issue_type {
            query_params.push(Box::new(issue_type.to_string()));
        }
        if let Some(statuses) = status_filter {
            for s in statuses {
                query_params.push(Box::new(*s as i32));
            }
        }
        if let Some(severities) = severity_filter {
            for sev in severities {
                query_params.push(Box::new(sev.clone()));
            }
        }
        if let Some(domain) = domain_filter {
            if !domain.is_empty() {
                query_params.push(Box::new(format!("https://{}/%", domain)));
                query_params.push(Box::new(format!("http://{}/%", domain)));
            }
        }
        if let Some(depth) = depth_filter {
            query_params.push(Box::new(depth as i32));
        }
        query_params.push(Box::new(page_size as i32));
        query_params.push(Box::new(offset as i32));

        let mut stmt = self.conn.prepare(&query_sql)?;
        let results = stmt
            .query_map(
                rusqlite::params_from_iter(query_params.iter().map(|p| p.as_ref())),
                Self::row_to_result_light,
            )?
            .collect::<Result<Vec<_>, _>>()?;

        if let Some(cache_arc) = self.results_cache {
            let mut cache = cache_arc.lock().unwrap();
            cache.put(cache_key, (results.clone(), total));
        }

        Ok((results, total))
    }

    /// Row mapper for the list query (get_results). Same projection as
    /// `row_to_result` but without `html_body` and the large per-page JSON
    /// blobs — those columns are not selected. The corresponding fields are
    /// left `None` and only populated by get_page_detail.
    fn row_to_result_light(row: &rusqlite::Row) -> Result<CrawlResult, rusqlite::Error> {
        Ok(CrawlResult {
            id: row.get(0)?,
            config_id: row.get(1)?,
            project_id: row.get(2)?,
            url: row.get(3)?,
            status_code: row.get::<_, Option<i32>>(4)?.map(|s| s as u16),
            title: row.get(5)?,
            meta_description: row.get(6)?,
            h1: row.get(7)?,
            canonical: row.get(8)?,
            size_bytes: row.get::<_, Option<i64>>(9)?.map(|s| s as usize),
            load_time_ms: row.get::<_, Option<i64>>(10)?.map(|l| l as u64),
            is_indexable: row.get::<_, Option<i32>>(11)?.map(|i| i != 0),
            depth: row.get::<_, i32>(12)? as u32,
            parent_url: row.get(13)?,
            crawl_timestamp: row.get(14)?,
            links: Vec::new(),
            html_lang: row.get(15)?,
            hreflang_json: None,
            semantic_issues_json: row.get(16)?,
            html_body: None,
            readability_score: row.get(17)?,
            content_hash: row.get(18)?,
            duplicate_group_id: row.get(19)?,
            keywords_json: None,
            og_json: None,
            pagespeed_score: row.get(20)?,
            pagespeed_json: None,
            seo_score: row.get(21)?,
            seo_audit_json: None,
            blocked: row.get::<_, i32>(22)? != 0,
            redirect_from_url: row.get(23)?,
            response_headers_json: None,
            custom_extractions_json: row.get(24)?,
            extraction_html_truncated: row.get::<_, i32>(25)? != 0,
        })
    }

    fn row_to_result(
        row: &rusqlite::Row,
        spool: Option<&Path>,
    ) -> Result<CrawlResult, rusqlite::Error> {
        Ok(CrawlResult {
            id: row.get(0)?,
            config_id: row.get(1)?,
            project_id: row.get(2)?,
            url: row.get(3)?,
            status_code: row.get::<_, Option<i32>>(4)?.map(|s| s as u16),
            title: row.get(5)?,
            meta_description: row.get(6)?,
            h1: row.get(7)?,
            canonical: row.get(8)?,
            size_bytes: row.get::<_, Option<i64>>(9)?.map(|s| s as usize),
            load_time_ms: row.get::<_, Option<i64>>(10)?.map(|l| l as u64),
            is_indexable: row.get::<_, Option<i32>>(11)?.map(|i| i != 0),
            depth: row.get::<_, i32>(12)? as u32,
            parent_url: row.get(13)?,
            crawl_timestamp: row.get(14)?,
            links: Vec::new(),
            html_lang: row.get(15)?,
            hreflang_json: row.get(16)?,
            semantic_issues_json: row.get(17)?,
            html_body: read_html_body_root(spool, &row.get(18)?),
            readability_score: row.get(19)?,
            content_hash: row.get(20)?,
            duplicate_group_id: row.get(21)?,
            keywords_json: row.get(22)?,
            og_json: row.get(23)?,
            pagespeed_score: row.get(24)?,
            pagespeed_json: row.get(25)?,
            seo_score: row.get(26)?,
            seo_audit_json: row.get(27)?,
            blocked: row.get::<_, i32>(28)? != 0,
            redirect_from_url: row.get(29)?,
            response_headers_json: row.get(30)?,
            custom_extractions_json: row.get(31)?,
            extraction_html_truncated: row.get::<_, i32>(32)? != 0,
        })
    }

    /// Distinct filter values across the whole project (not just the
    /// current page): status codes from `crawled_pages`, severities and
    /// issue types from `page_issues`. The filter bar used to derive these
    /// from the 50 rows on screen, so options from other pages never
    /// appeared.
    pub fn get_filter_options(&self, project_id: &str) -> Result<FilterOptions, AppError> {
        let status_codes: Vec<u32> = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT status_code FROM crawled_pages
                 WHERE project_id = ?1 AND status_code IS NOT NULL ORDER BY status_code",
            )?;
            let rows = stmt
                .query_map(params![project_id], |row| row.get::<_, i32>(0))?
                .collect::<Result<Vec<i32>, _>>()?;
            rows.into_iter().map(|s| s as u32).collect()
        };
        let severities: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT severity FROM page_issues
                 WHERE project_id = ?1 AND severity IS NOT NULL AND trim(severity) <> ''
                 ORDER BY severity",
            )?;
            let rows = stmt
                .query_map(params![project_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<String>, _>>()?;
            rows
        };
        let issue_types: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT issue_type FROM page_issues
                 WHERE project_id = ?1 AND issue_type IS NOT NULL AND trim(issue_type) <> ''
                 ORDER BY issue_type",
            )?;
            let rows = stmt
                .query_map(params![project_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<String>, _>>()?;
            rows
        };
        Ok(FilterOptions {
            status_codes,
            severities,
            issue_types,
        })
    }

    /// Id of the most recent crawl of a URL in a project, if any.
    pub fn get_page_id_by_url(
        &self,
        project_id: &str,
        url: &str,
    ) -> Result<Option<String>, AppError> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM crawled_pages
                 WHERE project_id = ?1 AND url = ?2
                 ORDER BY crawl_timestamp DESC LIMIT 1",
                params![project_id, url],
                |row| row.get(0),
            )
            .optional()?;
        Ok(id)
    }

    pub fn get_page_detail(&self, page_id: &str) -> Result<PageDetail, AppError> {
        let spool = spool_root(self.conn);
        let mut result = self.conn.query_row(
            "SELECT id, config_id, project_id, url, status_code, title, meta_description, h1, canonical, size_bytes, load_time_ms, is_indexable, depth, parent_url, crawl_timestamp, html_lang, hreflang_json, semantic_issues_json, html_body, readability_score, content_hash, duplicate_group_id, keywords_json, og_json, pagespeed_score, pagespeed_json, seo_score, seo_audit_json, blocked, redirect_from_url, response_headers_json, custom_extractions_json, extraction_html_truncated
             FROM crawled_pages WHERE id = ?1",
            params![page_id],
                            |row| Self::row_to_result(row, spool.as_deref()),
        )?;
        // S2: rows without a stored audit JSON carry compact skeletons;
        // fill the field so the detail panel (which parses it) works
        // unchanged.
        if result.seo_audit_json.is_none() {
            self.fill_seo_audit_json(std::slice::from_mut(&mut result))?;
        }

        let mut stmt = self.conn.prepare(
            "SELECT from_url, to_url, config_id, project_id, link_type, anchor_text, is_follow, rel_tokens, is_sponsored, is_ugc, is_internal
             FROM page_links WHERE from_url = ?1",
        )?;

        let links = stmt
            .query_map(params![result.url], |row| {
                Ok(PageLink {
                    from_url: row.get(0)?,
                    to_url: row.get(1)?,
                    config_id: row.get(2)?,
                    project_id: row.get(3)?,
                    link_type: row.get(4)?,
                    anchor_text: row.get(5)?,
                    is_follow: row.get::<_, i32>(6)? != 0,
                    rel_tokens: deserialize_rel_tokens(row.get::<_, Option<String>>(7)?.as_deref()),
                    is_sponsored: row.get::<_, i32>(8)? != 0,
                    is_ugc: row.get::<_, i32>(9)? != 0,
                    is_internal: row.get::<_, i32>(10)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(PageDetail {
            page: result,
            links,
        })
    }

    pub fn get_page_html(&self, page_id: &str) -> Result<Option<String>, AppError> {
        let html: Option<String> = self.conn.query_row(
            "SELECT html_body FROM crawled_pages WHERE id = ?1",
            params![page_id],
            |row| row.get(0),
        )?;
        Ok(read_html_body(self.conn, &html))
    }

    pub fn save_screenshot(&self, page_id: &str, png_data: &[u8]) -> Result<(), AppError> {
        self.conn.execute(
            "UPDATE crawled_pages SET screenshot_png = ?1 WHERE id = ?2",
            params![compress_png(&Some(png_data.to_vec())).as_deref(), page_id],
        )?;
        Ok(())
    }

    pub fn get_screenshot(&self, page_id: &str) -> Result<Option<Vec<u8>>, AppError> {
        let data: Option<Vec<u8>> = self.conn.query_row(
            "SELECT screenshot_png FROM crawled_pages WHERE id = ?1",
            params![page_id],
            |row| row.get(0),
        )?;
        Ok(decompress_png(&data))
    }

    pub fn find_page_id(&self, project_id: &str, url: &str) -> Result<Option<String>, AppError> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM crawled_pages WHERE project_id = ?1 AND url = ?2
                 ORDER BY crawl_timestamp DESC LIMIT 1",
                params![project_id, url],
                |row| row.get(0),
            )
            .optional()?;
        Ok(id)
    }

    pub fn list_page_id_urls(&self, project_id: &str) -> Result<Vec<(String, String)>, AppError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, url FROM crawled_pages WHERE project_id = ?1 ORDER BY url")?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// One stored page, with everything the SEO re-audit needs, read in a
    /// single SELECT: the stored `html_body` (decompressed), the crawl-time
    /// context (status, size, load time, PageSpeed score, response headers)
    /// and the URL. This is what `run_seo_audit_all` uses so a re-audit does
    /// not re-download pages it already has on disk (see `StoredPageForAudit`).
    pub fn list_pages_for_seo_audit(
        &self,
        project_id: &str,
    ) -> Result<Vec<StoredPageForAudit>, AppError> {
        // The spool root is resolved once for the whole list (one PRAGMA),
        // not once per row.
        let spool = spool_root(self.conn);
        let mut stmt = self.conn.prepare(
            "SELECT id, url, status_code, size_bytes, load_time_ms,
                    pagespeed_score, html_body, response_headers_json
             FROM crawled_pages WHERE project_id = ?1 ORDER BY url",
        )?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                // `html_body` is a spool ref (`file:...`) or the legacy
                // gzip+base64 value; raw HTML for very old rows (same rule
                // as `get_page_html`).
                let stored_html: Option<String> = row.get(6)?;
                let html_body = read_html_body_root(spool.as_deref(), &stored_html);
                Ok(StoredPageForAudit {
                    page_id: row.get(0)?,
                    url: row.get(1)?,
                    status_code: row.get::<_, Option<u16>>(2)?.unwrap_or(200),
                    size_bytes: row.get::<_, Option<i64>>(3)?.unwrap_or(0) as usize,
                    load_time_ms: row.get::<_, Option<i64>>(4)?.unwrap_or(0) as u64,
                    pagespeed_score: row.get(5)?,
                    html_body,
                    response_headers_json: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Ids of pages that failed in the last crawl: HTTP >= 400 (excluding
    /// anti-bot blocked pages) or no status at all (timeouts/connection
    /// errors). Drives the bulk "recrawl failed pages" action.
    pub fn list_failed_page_ids(&self, project_id: &str) -> Result<Vec<String>, AppError> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM crawled_pages
             WHERE project_id = ?1
               AND (status_code IS NULL OR (status_code >= 400 AND COALESCE(blocked, 0) = 0))
             ORDER BY url ASC, crawl_timestamp DESC",
        )?;
        let ids = stmt
            .query_map(params![project_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    /// Count of pages returned by [`Self::list_failed_page_ids`], without
    /// materializing the ids.
    pub fn count_failed_pages(&self, project_id: &str) -> Result<u32, AppError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM crawled_pages
             WHERE project_id = ?1
               AND (status_code IS NULL OR (status_code >= 400 AND COALESCE(blocked, 0) = 0))",
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(n as u32)
    }

    /// Keeps only the requested page ids that belong to `project_id`,
    /// preserving the caller's order and dropping duplicates.
    pub fn filter_page_ids_in_project(
        &self,
        project_id: &str,
        ids: &[String],
    ) -> Result<Vec<String>, AppError> {
        let mut seen = std::collections::HashSet::new();
        let unique: Vec<String> = ids
            .iter()
            .filter(|id| seen.insert((*id).clone()))
            .cloned()
            .collect();
        if unique.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; unique.len()].join(", ");
        let sql =
            format!("SELECT id FROM crawled_pages WHERE project_id = ? AND id IN ({placeholders})");
        let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(unique.len() + 1);
        values.push(rusqlite::types::Value::Text(project_id.to_string()));
        values.extend(unique.iter().cloned().map(rusqlite::types::Value::Text));
        let mut stmt = self.conn.prepare(&sql)?;
        let existing: std::collections::HashSet<String> = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<_, _>>()?;
        Ok(unique
            .into_iter()
            .filter(|id| existing.contains(id))
            .collect())
    }
}

/// A crawled page as stored in the database, with the fields the SEO audit
/// needs. `html_body` is `None` when the page was stored without HTML (old
/// crawls, or pages whose body exceeded the storage cap) — callers must
/// re-fetch those over HTTP instead of auditing an empty document.
#[derive(Debug, Clone)]
pub struct StoredPageForAudit {
    pub page_id: String,
    pub url: String,
    pub status_code: u16,
    pub size_bytes: usize,
    pub load_time_ms: u64,
    pub pagespeed_score: Option<f64>,
    pub html_body: Option<String>,
    pub response_headers_json: Option<String>,
}

#[cfg(test)]
mod recrawl_tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use rusqlite::{params, Connection};

    fn test_repo() -> CrawlRepo<'static> {
        let conn = Box::leak(Box::new(Connection::open_in_memory().unwrap()));
        run_migrations(conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES
                ('p1', 'P1', datetime('now'), datetime('now')),
                ('p2', 'P2', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at) VALUES
                ('cfg1', 'p1', '[]', datetime('now')),
                ('cfg2', 'p2', '[]', datetime('now'));",
        )
        .unwrap();
        CrawlRepo::new(conn, None)
    }

    fn page(
        repo: &CrawlRepo<'_>,
        id: &str,
        project_id: &str,
        config_id: &str,
        url: &str,
        status: Option<i64>,
        blocked: i64,
    ) {
        repo.conn
            .execute(
                "INSERT INTO crawled_pages
                    (id, config_id, project_id, url, status_code, blocked, crawl_timestamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '2026-01-01T00:00:00Z')",
                params![id, config_id, project_id, url, status, blocked],
            )
            .unwrap();
    }

    #[test]
    fn failed_pages_exclude_blocked_and_ok() {
        let repo = test_repo();
        page(&repo, "a", "p1", "cfg1", "https://x.com/a", Some(404), 0);
        page(&repo, "b", "p1", "cfg1", "https://x.com/b", None, 0);
        page(&repo, "c", "p1", "cfg1", "https://x.com/c", Some(503), 1);
        page(&repo, "d", "p1", "cfg1", "https://x.com/d", Some(200), 0);
        page(&repo, "e", "p2", "cfg2", "https://y.com/e", Some(500), 0);

        assert_eq!(repo.count_failed_pages("p1").unwrap(), 2);
        assert_eq!(
            repo.list_failed_page_ids("p1").unwrap(),
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(repo.count_failed_pages("p2").unwrap(), 1);
        assert!(repo.list_failed_page_ids("missing").unwrap().is_empty());
    }

    #[test]
    fn selected_ids_are_filtered_by_project_and_deduped() {
        let repo = test_repo();
        page(&repo, "a", "p1", "cfg1", "https://x.com/a", Some(404), 0);
        page(&repo, "b", "p1", "cfg1", "https://x.com/b", Some(200), 0);
        page(&repo, "e", "p2", "cfg2", "https://y.com/e", Some(500), 0);

        let requested = vec![
            "b".to_string(),
            "e".to_string(),
            "a".to_string(),
            "b".to_string(),
            "missing".to_string(),
        ];
        assert_eq!(
            repo.filter_page_ids_in_project("p1", &requested).unwrap(),
            vec!["b".to_string(), "a".to_string()]
        );
        assert!(repo
            .filter_page_ids_in_project("p1", &[])
            .unwrap()
            .is_empty());
    }
}
