use std::collections::HashMap;

use rusqlite::{params, params_from_iter, types::Value as SqlValue};

use crate::error::AppError;
use crate::models::{RedirectChain, RedirectHopRow, RedirectSummary};

use super::CrawlRepo;

/// CTE shared by the summary and the chains queries. `chains` has one row per
/// redirected page with the derived flags; `cp` is LEFT JOINed so a chain whose
/// target page is gone still shows up (and counts as broken).
const CHAINS_CTE: &str = "WITH per_page AS (
        SELECT
            pr.page_id,
            COUNT(*) AS hop_count,
            MAX(CASE WHEN pr.status_code NOT IN (301, 308) THEN 1 ELSE 0 END) AS is_temporary,
            MAX(CASE WHEN pr.from_url = pr.to_url
                      OR EXISTS (
                          SELECT 1 FROM page_redirects prev
                          WHERE prev.page_id = pr.page_id
                            AND prev.hop_index <= pr.hop_index
                            AND prev.from_url = pr.to_url
                      ) THEN 1 ELSE 0 END) AS is_loop
        FROM page_redirects pr
        WHERE pr.project_id = ?1
        GROUP BY pr.page_id
    ),
    chains AS (
        SELECT
            pp.page_id,
            pp.hop_count,
            pp.is_temporary,
            pp.is_loop,
            COALESCE(cp.url, '') AS page_url,
            cp.status_code AS final_status,
            cp.title AS title,
            CASE
                WHEN cp.id IS NULL THEN 1
                WHEN COALESCE(cp.status_code, 0) >= 400 AND COALESCE(cp.blocked, 0) = 0 THEN 1
                ELSE 0
            END AS broken
        FROM per_page pp
        LEFT JOIN crawled_pages cp ON cp.id = pp.page_id
    )";

/// Filter clause for [`CrawlRepo::get_redirect_chains_page`]. Unknown values
/// fall back to `all` so the command never fails on a stale client.
fn filter_clause(filter: &str) -> &'static str {
    match filter {
        "chain" => "WHERE hop_count > 1",
        "loop" => "WHERE is_loop = 1",
        "temporary" => "WHERE is_temporary = 1",
        "broken" => "WHERE broken = 1",
        _ => "",
    }
}

type ChainRow = (
    String,
    String,
    Option<i64>,
    Option<String>,
    i64,
    i64,
    i64,
    i64,
);

impl<'a> CrawlRepo<'a> {
    /// Counters for the redirects report (one scan over `page_redirects`).
    pub fn redirect_summary(&self, project_id: &str) -> Result<RedirectSummary, AppError> {
        let sql = format!(
            "{CHAINS_CTE}
             SELECT
                COUNT(*),
                COALESCE(SUM(hop_count), 0),
                COALESCE(SUM(CASE WHEN is_temporary = 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(is_temporary), 0),
                COALESCE(SUM(CASE WHEN hop_count > 1 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(is_loop), 0),
                COALESCE(SUM(broken), 0)
             FROM chains"
        );
        let summary = self.conn.query_row(&sql, params![project_id], |row| {
            Ok(RedirectSummary {
                total_redirected: row.get::<_, i64>(0)? as u32,
                total_hops: row.get::<_, i64>(1)? as u32,
                permanent: row.get::<_, i64>(2)? as u32,
                temporary: row.get::<_, i64>(3)? as u32,
                chains: row.get::<_, i64>(4)? as u32,
                loops: row.get::<_, i64>(5)? as u32,
                broken_targets: row.get::<_, i64>(6)? as u32,
            })
        })?;
        Ok(summary)
    }

    /// Paginated redirect chains for `page` (1-based) with `page_size` rows,
    /// filtered by `filter` (`all` | `chain` | `loop` | `temporary` |
    /// `broken`). Returns `(chains, total matching pages)`.
    pub fn get_redirect_chains_page(
        &self,
        project_id: &str,
        filter: &str,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<RedirectChain>, u32), AppError> {
        let where_ = filter_clause(filter);
        let total = self.count_redirect_chains(project_id, where_)?;
        let offset = (page.saturating_sub(1)) as i64 * page_size as i64;
        let limit = page_size as i64;
        let chains = self.query_chains(project_id, where_, Some((limit, offset)))?;
        Ok((chains, total))
    }

    /// Every redirect chain of the project, ordered like the report, for the
    /// XLSX "Redirects" sheet.
    pub fn get_redirect_chains_for_export(
        &self,
        project_id: &str,
    ) -> Result<Vec<RedirectChain>, AppError> {
        self.query_chains(project_id, "", None)
    }

    fn count_redirect_chains(&self, project_id: &str, where_: &str) -> Result<u32, AppError> {
        let sql = format!("{CHAINS_CTE} SELECT COUNT(*) FROM chains {where_}");
        let total: i64 = self
            .conn
            .query_row(&sql, params![project_id], |row| row.get(0))?;
        Ok(total as u32)
    }

    fn query_chains(
        &self,
        project_id: &str,
        where_: &str,
        pagination: Option<(i64, i64)>,
    ) -> Result<Vec<RedirectChain>, AppError> {
        let mut sql = format!(
            "{CHAINS_CTE}
             SELECT page_id, page_url, final_status, title, hop_count, is_temporary, is_loop, broken
             FROM chains {where_}
             ORDER BY is_loop DESC, hop_count DESC, page_url ASC, page_id ASC"
        );
        let mut values: Vec<SqlValue> = vec![SqlValue::Text(project_id.to_string())];
        if let Some((limit, offset)) = pagination {
            sql.push_str(" LIMIT ?2 OFFSET ?3");
            values.push(SqlValue::Integer(limit));
            values.push(SqlValue::Integer(offset));
        }
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                ))
            })?
            .collect::<Result<Vec<ChainRow>, _>>()?;

        let page_ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
        let mut hops_by_page = self.redirect_hops_for_pages(project_id, &page_ids)?;

        let chains = rows
            .into_iter()
            .map(
                |(page_id, page_url, final_status, title, hop_count, temporary, looped, broken)| {
                    let hops = hops_by_page.remove(&page_id).unwrap_or_default();
                    RedirectChain {
                        page_id,
                        page_url,
                        final_status: final_status.map(|s| s as u16),
                        title,
                        hops,
                        is_chain: hop_count > 1,
                        is_loop: looped != 0,
                        is_temporary: temporary != 0,
                        has_broken_target: broken != 0,
                    }
                },
            )
            .collect();
        Ok(chains)
    }

    /// Hops for a set of pages, grouped by `page_id` and ordered by
    /// `hop_index` (the query orders by `page_id, hop_index`).
    fn redirect_hops_for_pages(
        &self,
        project_id: &str,
        page_ids: &[String],
    ) -> Result<HashMap<String, Vec<RedirectHopRow>>, AppError> {
        let mut grouped: HashMap<String, Vec<RedirectHopRow>> = HashMap::new();
        if page_ids.is_empty() {
            return Ok(grouped);
        }
        let placeholders = vec!["?"; page_ids.len()].join(", ");
        let sql = format!(
            "SELECT page_id, from_url, to_url, status_code, hop_index
             FROM page_redirects
             WHERE project_id = ? AND page_id IN ({placeholders})
             ORDER BY page_id, hop_index"
        );
        let mut values: Vec<SqlValue> = Vec::with_capacity(page_ids.len() + 1);
        values.push(SqlValue::Text(project_id.to_string()));
        values.extend(page_ids.iter().cloned().map(SqlValue::Text));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                RedirectHopRow {
                    from_url: row.get(1)?,
                    to_url: row.get(2)?,
                    status_code: row.get::<_, i64>(3)? as u16,
                    hop_index: row.get::<_, i64>(4)? as u32,
                },
            ))
        })?;
        for row in rows {
            let (page_id, hop) = row?;
            grouped.entry(page_id).or_default().push(hop);
        }
        Ok(grouped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use rusqlite::Connection;

    fn repo() -> CrawlRepo<'static> {
        let conn = Box::leak(Box::new(Connection::open_in_memory().unwrap()));
        run_migrations(conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at) VALUES ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
        CrawlRepo::new(conn, None)
    }

    fn page(repo: &CrawlRepo<'_>, id: &str, url: &str, status: i64, blocked: i64) {
        repo.conn
            .execute(
                "INSERT INTO crawled_pages (id, config_id, project_id, url, status_code, blocked, crawl_timestamp)
                 VALUES (?1, 'cfg', 'p1', ?2, ?3, ?4, '2026-01-01T00:00:00Z')",
                params![id, url, status, blocked],
            )
            .unwrap();
    }

    fn hop(repo: &CrawlRepo<'_>, page_id: &str, index: i64, from: &str, to: &str, status: i64) {
        repo.conn
            .execute(
                "INSERT INTO page_redirects (project_id, page_id, hop_index, from_url, to_url, status_code)
                 VALUES ('p1', ?1, ?2, ?3, ?4, ?5)",
                params![page_id, index, from, to, status],
            )
            .unwrap();
    }

    #[test]
    fn summary_and_classification() {
        let repo = repo();
        // Permanent single hop to a 200 page.
        page(&repo, "a", "https://x.com/a", 200, 0);
        hop(&repo, "a", 0, "https://x.com/old-a", "https://x.com/a", 301);
        // Two-hop chain with a temporary hop to a 404 page.
        page(&repo, "b", "https://x.com/b", 404, 0);
        hop(
            &repo,
            "b",
            0,
            "https://x.com/old-b",
            "https://x.com/mid-b",
            301,
        );
        hop(&repo, "b", 1, "https://x.com/mid-b", "https://x.com/b", 302);
        // Loop: A -> B -> A (permanent statuses).
        page(&repo, "c", "https://x.com/c", 200, 0);
        hop(
            &repo,
            "c",
            0,
            "https://x.com/loop-a",
            "https://x.com/loop-b",
            301,
        );
        hop(
            &repo,
            "c",
            1,
            "https://x.com/loop-b",
            "https://x.com/loop-a",
            301,
        );
        // Blocked 503 is not counted as broken.
        page(&repo, "d", "https://x.com/d", 503, 1);
        hop(&repo, "d", 0, "https://x.com/old-d", "https://x.com/d", 308);

        let s = repo.redirect_summary("p1").unwrap();
        assert_eq!(s.total_redirected, 4);
        assert_eq!(s.total_hops, 6);
        assert_eq!(s.permanent, 3); // a, c, d
        assert_eq!(s.temporary, 1); // b
        assert_eq!(s.chains, 2); // b, c
        assert_eq!(s.loops, 1); // c
        assert_eq!(s.broken_targets, 1); // b
    }

    #[test]
    fn filters_and_pagination() {
        let repo = repo();
        page(&repo, "a", "https://x.com/a", 200, 0);
        hop(&repo, "a", 0, "https://x.com/old-a", "https://x.com/a", 301);
        page(&repo, "b", "https://x.com/b", 404, 0);
        hop(
            &repo,
            "b",
            0,
            "https://x.com/old-b",
            "https://x.com/mid-b",
            301,
        );
        hop(&repo, "b", 1, "https://x.com/mid-b", "https://x.com/b", 302);
        page(&repo, "c", "https://x.com/c", 200, 0);
        hop(
            &repo,
            "c",
            0,
            "https://x.com/loop-a",
            "https://x.com/loop-b",
            301,
        );
        hop(
            &repo,
            "c",
            1,
            "https://x.com/loop-b",
            "https://x.com/loop-a",
            301,
        );

        let (all, total) = repo.get_redirect_chains_page("p1", "all", 1, 10).unwrap();
        assert_eq!(total, 3);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].page_id, "c", "loops sort first");
        assert!(all[0].is_loop && all[0].is_chain && !all[0].is_temporary);
        assert_eq!(all[0].hops.len(), 2);
        assert_eq!(all[0].hops[0].hop_index, 0);
        assert_eq!(all[0].page_url, "https://x.com/c");
        assert_eq!(all[0].final_status, Some(200));

        let (chains, total) = repo.get_redirect_chains_page("p1", "chain", 1, 10).unwrap();
        assert_eq!(total, 2);
        assert!(chains.iter().all(|c| c.is_chain));

        let (loops, total) = repo.get_redirect_chains_page("p1", "loop", 1, 10).unwrap();
        assert_eq!(total, 1);
        assert_eq!(loops[0].page_id, "c");

        let (temporary, total) = repo
            .get_redirect_chains_page("p1", "temporary", 1, 10)
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(temporary[0].page_id, "b");

        let (broken, total) = repo
            .get_redirect_chains_page("p1", "broken", 1, 10)
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(broken[0].page_id, "b");
        assert_eq!(broken[0].final_status, Some(404));
        assert!(broken[0].has_broken_target);

        // Unknown filter falls back to all.
        let (_, total) = repo.get_redirect_chains_page("p1", "bogus", 1, 10).unwrap();
        assert_eq!(total, 3);

        // Pagination keeps the order and returns disjoint items.
        let (page1, total) = repo.get_redirect_chains_page("p1", "all", 1, 1).unwrap();
        let (page2, _) = repo.get_redirect_chains_page("p1", "all", 2, 1).unwrap();
        assert_eq!(total, 3);
        assert_eq!(page1.len(), 1);
        assert_eq!(page2.len(), 1);
        assert_ne!(page1[0].page_id, page2[0].page_id);
    }
}
