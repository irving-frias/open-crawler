use rusqlite::params;

use crate::error::AppError;
use crate::models::{
    AnchorAgg, AnchorQuality, BrokenInternalLink, DepthBucket, DomainAgg, InternalLinking,
    LinkAnalysis, OrphanPage, RankedUrl,
};

use super::CrawlRepo;

/// Anchor phrases that do not describe the linked resource and add no
/// topical signal (lowercased, trimmed).
const GENERIC_ANCHORS: &[&str] = &[
    "here",
    "click here",
    "read more",
    "learn more",
    "more",
    "this",
    "that",
    "link",
    "continue reading",
    "see more",
    "find out more",
    "get started",
    "sign up",
    "sign in",
    "login",
    "register",
    "download",
    "next",
    "previous",
    "back",
    "home",
    "go",
];

/// Spanish generic anchors (same idea as `GENERIC_ANCHORS`, for the
/// Spanish-language web this tool audits most).
const GENERIC_ANCHORS_ES: &[&str] = &[
    "aquí",
    "haz clic aquí",
    "haz clic",
    "clic",
    "clic aquí",
    "leer más",
    "más información",
    "ver más",
    "saber más",
    "continuar leyendo",
    "más",
    "esto",
    "eso",
    "enlace",
    "ir",
    "siguiente",
    "anterior",
    "atrás",
    "inicio",
    "descargar",
    "regístrate",
    "registrarse",
    "iniciar sesión",
    "acceder",
    "entrar",
    "comprar",
    "ver",
];

impl<'a> CrawlRepo<'a> {
    fn link_count(&self, project_id: &str, extra: &str) -> Result<usize, AppError> {
        let n: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM page_links WHERE project_id = ?1 {extra}"),
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    fn page_count(&self, project_id: &str, extra: &str) -> Result<usize, AppError> {
        let n: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM crawled_pages WHERE project_id = ?1 {extra}"),
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// Pages that have no incoming internal link (excluding self links). These
    /// are hard to discover for both crawlers and users unless they are seeds.
    /// Returns `(urls, total)` for `page` (1-based) with `page_size` rows,
    /// ordered by URL so OFFSET paging is stable across reloads.
    pub fn orphan_pages_page(
        &self,
        project_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<String>, usize), AppError> {
        let where_ = "SELECT p.url FROM crawled_pages p
             WHERE p.project_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM page_links l
                   WHERE l.project_id = ?1
                     AND l.is_internal = 1
                     AND l.from_url != l.to_url
                     AND l.to_url = p.url
               )
             ORDER BY p.url";
        let count: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM ({where_})"),
            params![project_id],
            |row| row.get(0),
        )?;
        let offset = (page.saturating_sub(1)) as i64 * page_size as i64;
        let limit = page_size as i64;
        let mut stmt = self.conn.prepare(&format!("{where_} LIMIT ?2 OFFSET ?3"))?;
        let urls = stmt
            .query_map(params![project_id, limit, offset], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((urls, count as usize))
    }

    /// Pages that point to no internal page (dead ends in the crawl graph).
    /// Returns `(urls, total)` for `page` (1-based) with `page_size` rows.
    pub fn dead_end_pages_page(
        &self,
        project_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<String>, usize), AppError> {
        let where_ = "SELECT p.url FROM crawled_pages p
             WHERE p.project_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM page_links l
                   WHERE l.project_id = ?1
                     AND l.is_internal = 1
                     AND l.from_url = p.url
               )
             ORDER BY p.url";
        let count: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM ({where_})"),
            params![project_id],
            |row| row.get(0),
        )?;
        let offset = (page.saturating_sub(1)) as i64 * page_size as i64;
        let limit = page_size as i64;
        let mut stmt = self.conn.prepare(&format!("{where_} LIMIT ?2 OFFSET ?3"))?;
        let urls = stmt
            .query_map(params![project_id, limit, offset], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((urls, count as usize))
    }

    /// Most-used anchor phrases, aggregated in SQL. Returns `(anchors, total)`
    /// for `page` (1-based) with `page_size` rows.
    pub fn top_anchors_page(
        &self,
        project_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<AnchorAgg>, usize), AppError> {
        let total: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM (
                 SELECT anchor_text FROM page_links
                 WHERE project_id = ?1 AND trim(coalesce(anchor_text, '')) != ''
                 GROUP BY anchor_text
             )",
            params![project_id],
            |row| row.get(0),
        )?;
        let offset = (page.saturating_sub(1)) as i64 * page_size as i64;
        let limit = page_size as i64;
        let mut stmt = self.conn.prepare(
            "SELECT anchor_text, COUNT(*) AS c FROM page_links
             WHERE project_id = ?1 AND trim(coalesce(anchor_text, '')) != ''
             GROUP BY anchor_text ORDER BY c DESC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt
            .query_map(params![project_id, limit, offset], |row| {
                Ok(AnchorAgg {
                    anchor: row.get(0)?,
                    count: row.get::<_, i64>(1)? as usize,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((rows, total as usize))
    }

    /// External links aggregated by host (scheme-less authority, port stripped,
    /// lowercased) with a single GROUP BY, so the top domains come back
    /// directly instead of materializing every external row in Rust. The host
    /// extraction mirrors the backfill in migration 014 (`is_internal`),
    /// keeping both views consistent. Returns `(domains, total)` for `page`
    /// (1-based) with `page_size` rows.
    fn external_domain_rows_sql() -> &'static str {
        "SELECT
            lower(CASE WHEN instr(auth, ':') = 0 THEN auth
                       ELSE substr(auth, 1, instr(auth, ':') - 1) END) AS host,
            COUNT(*) AS count,
            SUM(CASE WHEN is_follow = 0 THEN 1 ELSE 0 END) AS nofollow,
            SUM(is_sponsored) AS sponsored,
            SUM(is_ugc) AS ugc
         FROM (
             SELECT
                 CASE WHEN instr(to_url, '://') = 0 THEN to_url
                      ELSE substr(to_url, instr(to_url, '://') + 3,
                          CASE WHEN instr(substr(to_url, instr(to_url, '://') + 3), '/') = 0
                               THEN length(substr(to_url, instr(to_url, '://') + 3))
                               ELSE instr(substr(to_url, instr(to_url, '://') + 3), '/') - 1 END)
                      END AS auth,
                 is_follow, is_sponsored, is_ugc
             FROM page_links
             WHERE project_id = ?1 AND is_internal = 0
         )
         GROUP BY host
         ORDER BY count DESC"
    }

    pub fn external_domains_page(
        &self,
        project_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<DomainAgg>, usize), AppError> {
        let sql = Self::external_domain_rows_sql();
        let total: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM ({sql})"),
            params![project_id],
            |row| row.get(0),
        )?;
        let offset = (page.saturating_sub(1)) as i64 * page_size as i64;
        let limit = page_size as i64;
        let mut stmt = self.conn.prepare(&format!("{sql} LIMIT ?2 OFFSET ?3"))?;
        let rows = stmt
            .query_map(params![project_id, limit, offset], |row| {
                Ok(DomainAgg {
                    domain: row.get(0)?,
                    count: row.get::<_, i64>(1)? as usize,
                    nofollow: row.get::<_, Option<i64>>(2)?.unwrap_or(0) as usize,
                    sponsored: row.get::<_, Option<i64>>(3)?.unwrap_or(0) as usize,
                    ugc: row.get::<_, Option<i64>>(4)?.unwrap_or(0) as usize,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((rows, total as usize))
    }

    fn anchor_quality(&self, project_id: &str) -> Result<AnchorQuality, AppError> {
        let generic_sql = GENERIC_ANCHORS
            .iter()
            .map(|a| format!("'{}'", a.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", ");
        let norm = "trim(coalesce(lower(anchor_text), ''))";
        let row = self.conn.query_row(
            &format!(
                "SELECT
                    SUM(CASE WHEN trim(coalesce(anchor_text, '')) = '' THEN 1 ELSE 0 END),
                    SUM(CASE WHEN {norm} IN ({generic_sql}) THEN 1 ELSE 0 END),
                    SUM(CASE WHEN anchor_text = to_url THEN 1 ELSE 0 END),
                    SUM(CASE WHEN trim(coalesce(anchor_text, '')) != ''
                                  AND anchor_text != to_url
                                  AND {norm} NOT IN ({generic_sql})
                             THEN 1 ELSE 0 END)
                 FROM page_links WHERE project_id = ?1"
            ),
            params![project_id],
            |row| {
                Ok(AnchorQuality {
                    empty: row.get::<_, Option<i64>>(0)?.unwrap_or(0) as usize,
                    generic: row.get::<_, Option<i64>>(1)?.unwrap_or(0) as usize,
                    url_anchors: row.get::<_, Option<i64>>(2)?.unwrap_or(0) as usize,
                    descriptive: row.get::<_, Option<i64>>(3)?.unwrap_or(0) as usize,
                })
            },
        )?;
        Ok(row)
    }

    /// Computes the aggregate link metrics for a project (see
    /// [`LinkAnalysis`]). All lookups are scoped to `project_id`.
    pub fn get_link_analysis(&self, project_id: &str) -> Result<LinkAnalysis, AppError> {
        let (orphan_pages, orphan_count) = self.orphan_pages_page(project_id, 1, 10)?;
        let (dead_end_pages, dead_end_count) = self.dead_end_pages_page(project_id, 1, 10)?;
        let unique_internal_targets: i64 = self.conn.query_row(
            "SELECT COUNT(DISTINCT to_url) FROM page_links WHERE project_id = ?1 AND is_internal = 1",
            params![project_id],
            |row| row.get(0),
        )?;

        Ok(LinkAnalysis {
            total_links: self.link_count(project_id, "")?,
            internal_links: self.link_count(project_id, "AND is_internal = 1")?,
            external_links: self.link_count(project_id, "AND is_internal = 0")?,
            self_links: self.link_count(project_id, "AND from_url = to_url")?,
            followed_links: self.link_count(project_id, "AND is_follow = 1")?,
            nofollow_links: self.link_count(project_id, "AND is_follow = 0")?,
            sponsored_links: self.link_count(project_id, "AND is_sponsored = 1")?,
            ugc_links: self.link_count(project_id, "AND is_ugc = 1")?,
            unique_internal_targets: unique_internal_targets as usize,
            internal_pages: self.page_count(project_id, "")?,
            orphan_count,
            orphan_pages,
            dead_end_count,
            dead_end_pages,
            top_anchors: self.top_anchors_page(project_id, 1, 20)?.0,
            anchor_quality: self.anchor_quality(project_id)?,
            external_domains: self.external_domains_page(project_id, 1, 50)?.0,
        })
    }

    /// Whether the project has any links stored at all (used by the UI to
    /// decide between "no crawl yet" and "site has no outbound links").
    pub fn project_has_links(&self, project_id: &str) -> Result<bool, AppError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM page_links WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(n > 0)
    }

    /// Fetches a single page's stored links for a UI badge count.
    pub fn get_page_link_count(&self, url: &str) -> Result<usize, AppError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM page_links WHERE from_url = ?1",
            params![url],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// Internal-linking view (T30 / E1.4 / M-01): PageRank, BFS depth,
    /// orphans and broken internal targets in one call.
    ///
    /// The graph is the followed-internal subgraph (`is_internal = 1` and
    /// `is_follow = 1`); nodes are the project's crawled pages (audit or
    /// not — a page is in the graph because it was crawled, and the orphan
    /// definition already counts every crawled page). Self-links are
    /// ignored: they carry no weight to another page and do not count as an
    /// inlink. PageRank runs on demand in memory (damping 0.85, 30
    /// iterations); BFS depth is measured from the home URL over the real
    /// graph, not the discovery depth stored at crawl time.
    pub fn get_internal_linking(&self, project_id: &str) -> Result<InternalLinking, AppError> {
        use std::collections::{HashMap, VecDeque};

        // Nodes: every crawled page of the project.
        let mut node_stmt = self
            .conn
            .prepare("SELECT url FROM crawled_pages WHERE project_id = ?1 ORDER BY url")?;
        let nodes: Vec<String> = node_stmt
            .query_map(params![project_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(node_stmt);
        let index: HashMap<&str, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, u)| (u.as_str(), i))
            .collect();

        // Followed internal edges, both ends in the node set.
        let mut edge_stmt = self.conn.prepare(
            "SELECT from_url, to_url FROM page_links
             WHERE project_id = ?1 AND is_internal = 1 AND is_follow = 1",
        )?;
        let edge_rows: Vec<(String, String)> = edge_stmt
            .query_map(params![project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(edge_stmt);
        let mut outlinks: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        let mut inlinks: Vec<usize> = vec![0; nodes.len()];
        for (from, to) in &edge_rows {
            if from == to {
                continue;
            }
            if let (Some(&f), Some(&t)) = (index.get(from.as_str()), index.get(to.as_str())) {
                outlinks[f].push(t);
                inlinks[t] += 1;
            }
        }

        let empty = InternalLinking {
            total_internal_links: self.link_count(project_id, "AND is_internal = 1")?,
            urls_with_inlinks: self.conn.query_row(
                "SELECT COUNT(DISTINCT to_url) FROM page_links WHERE project_id = ?1 AND is_internal = 1",
                params![project_id],
                |row| row.get::<_, i64>(0),
            )? as usize,
            orphan_count: 0,
            orphans: Vec::new(),
            avg_depth: None,
            max_depth: 0,
            unreachable_pages: nodes.len(),
            depth_distribution: Vec::new(),
            pagerank_top: Vec::new(),
            pagerank_bottom: Vec::new(),
            generic_anchors: Vec::new(),
            broken_links: Vec::new(),
            links_to_redirects: 0,
            links_to_404: 0,
        };
        if nodes.is_empty() {
            return Ok(empty);
        }

        // Home URL: first seed URL when it was crawled, else the shallowest
        // crawled page (the seed itself has depth 0).
        let home_idx = self
            .home_url(project_id)?
            .and_then(|u| index.get(u.as_str()).copied())
            .or_else(|| {
                self.conn
                    .query_row(
                        "SELECT url FROM crawled_pages WHERE project_id = ?1 ORDER BY depth ASC, url ASC LIMIT 1",
                        params![project_id],
                        |row| row.get::<_, String>(0),
                    )
                    .ok()
                    .and_then(|u| index.get(u.as_str()).copied())
            });

        // BFS depths from home.
        let mut depths: Vec<Option<u32>> = vec![None; nodes.len()];
        if let Some(home) = home_idx {
            let mut queue = VecDeque::new();
            depths[home] = Some(0);
            queue.push_back(home);
            while let Some(u) = queue.pop_front() {
                let d = depths[u].expect("queued node always has a depth");
                for &v in &outlinks[u] {
                    if depths[v].is_none() {
                        depths[v] = Some(d + 1);
                        queue.push_back(v);
                    }
                }
            }
        }
        let reachable: Vec<u32> = depths.iter().filter_map(|d| *d).collect();
        let avg_depth = if reachable.is_empty() {
            None
        } else {
            Some(reachable.iter().map(|d| f64::from(*d)).sum::<f64>() / reachable.len() as f64)
        };
        let max_depth = reachable.iter().max().copied().unwrap_or(0);
        let unreachable_pages = nodes.len() - reachable.len();
        let mut buckets: HashMap<u32, usize> = HashMap::new();
        for d in &reachable {
            *buckets.entry(*d).or_default() += 1;
        }
        let mut depth_distribution: Vec<DepthBucket> = buckets
            .into_iter()
            .map(|(depth, pages)| DepthBucket { depth, pages })
            .collect();
        depth_distribution.sort_by_key(|b| b.depth);

        // Internal PageRank: damping 0.85, 30 iterations, dangling nodes
        // spread their rank evenly. Normalized so the strongest page is 100.
        let n = nodes.len() as f64;
        let damping = 0.85;
        let mut rank = vec![1.0 / n; nodes.len()];
        let outdeg: Vec<usize> = outlinks.iter().map(|o| o.len()).collect();
        for _ in 0..30 {
            let dangling: f64 = (0..nodes.len())
                .filter(|&i| outdeg[i] == 0)
                .map(|i| rank[i])
                .sum();
            let mut next = vec![(1.0 - damping) / n + damping * dangling / n; nodes.len()];
            for (j, outs) in outlinks.iter().enumerate() {
                if outs.is_empty() {
                    continue;
                }
                let share = damping * rank[j] / outs.len() as f64;
                for &t in outs {
                    next[t] += share;
                }
            }
            rank = next;
        }
        let max_rank = rank.iter().cloned().fold(0.0, f64::max);
        let ranked: Vec<RankedUrl> = if max_rank > 0.0 {
            let mut v: Vec<RankedUrl> = (0..nodes.len())
                .map(|i| RankedUrl {
                    url: nodes[i].clone(),
                    rank: rank[i] / max_rank * 100.0,
                    inlinks: inlinks[i],
                })
                .collect();
            v.sort_by(|a, b| {
                b.rank
                    .partial_cmp(&a.rank)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            v
        } else {
            Vec::new()
        };
        let pagerank_top: Vec<RankedUrl> = ranked.iter().take(20).cloned().collect();
        let pagerank_bottom: Vec<RankedUrl> = ranked
            .iter()
            .filter(|r| r.inlinks > 0)
            .rev()
            .take(20)
            .cloned()
            .collect();

        // Orphans (top 50) with score and status.
        let (orphan_urls, orphan_count) = self.orphan_pages_page(project_id, 1, 50)?;
        let mut orphans: Vec<OrphanPage> = Vec::with_capacity(orphan_urls.len());
        if !orphan_urls.is_empty() {
            let placeholders: Vec<String> = (2..=orphan_urls.len() + 1)
                .map(|i| format!("?{i}"))
                .collect();
            let sql = format!(
                "SELECT url, seo_score, status_code FROM crawled_pages
                 WHERE project_id = ?1 AND url IN ({})",
                placeholders.join(", ")
            );
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
                vec![Box::new(project_id.to_string())];
            for u in &orphan_urls {
                params.push(Box::new(u.clone()));
            }
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt
                .query_map(
                    rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
                    |row| {
                        Ok(OrphanPage {
                            url: row.get(0)?,
                            score: row.get::<_, Option<f64>>(1)?,
                            status_code: row.get::<_, Option<i64>>(2)?.map(|s| s as u16),
                        })
                    },
                )?
                .collect::<Result<Vec<_>, _>>()?;
            // Keep the URL order from `orphan_pages_page` (alphabetical).
            let by_url: HashMap<String, OrphanPage> =
                rows.into_iter().map(|r| (r.url.clone(), r)).collect();
            for u in &orphan_urls {
                if let Some(r) = by_url.get(u) {
                    orphans.push(OrphanPage {
                        url: r.url.clone(),
                        score: r.score,
                        status_code: r.status_code,
                    });
                }
            }
        }

        // Generic anchors (English + Spanish), top 20 by usage.
        let generic_sql = GENERIC_ANCHORS
            .iter()
            .chain(GENERIC_ANCHORS_ES.iter())
            .map(|a| format!("'{}'", a.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", ");
        let mut anchor_stmt = self.conn.prepare(&format!(
            "SELECT anchor_text, COUNT(*) FROM page_links
             WHERE project_id = ?1 AND lower(trim(coalesce(anchor_text, ''))) IN ({generic_sql})
             GROUP BY anchor_text ORDER BY 2 DESC LIMIT 20"
        ))?;
        let generic_anchors: Vec<AnchorAgg> = anchor_stmt
            .query_map(params![project_id], |row| {
                Ok(AnchorAgg {
                    anchor: row.get(0)?,
                    count: row.get::<_, i64>(1)? as usize,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(anchor_stmt);

        // Internal links to redirects (3xx) and 404s.
        let mut broken_stmt = self.conn.prepare(
            "SELECT l.to_url, p.status_code, COUNT(*) FROM page_links l
             JOIN crawled_pages p ON p.project_id = l.project_id AND p.url = l.to_url
             WHERE l.project_id = ?1 AND l.is_internal = 1
               AND (p.status_code BETWEEN 300 AND 399 OR p.status_code = 404)
             GROUP BY l.to_url, p.status_code ORDER BY 3 DESC LIMIT 20",
        )?;
        let broken_links: Vec<BrokenInternalLink> = broken_stmt
            .query_map(params![project_id], |row| {
                Ok(BrokenInternalLink {
                    url: row.get(0)?,
                    status_code: row.get::<_, i64>(1)? as u16,
                    links: row.get::<_, i64>(2)? as usize,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(broken_stmt);
        let links_to_redirects: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM page_links l
             JOIN crawled_pages p ON p.project_id = l.project_id AND p.url = l.to_url
             WHERE l.project_id = ?1 AND l.is_internal = 1
               AND p.status_code BETWEEN 300 AND 399",
            params![project_id],
            |row| row.get(0),
        )?;
        let links_to_404: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM page_links l
             JOIN crawled_pages p ON p.project_id = l.project_id AND p.url = l.to_url
             WHERE l.project_id = ?1 AND l.is_internal = 1 AND p.status_code = 404",
            params![project_id],
            |row| row.get(0),
        )?;

        Ok(InternalLinking {
            total_internal_links: empty.total_internal_links,
            urls_with_inlinks: empty.urls_with_inlinks,
            orphan_count,
            orphans,
            avg_depth,
            max_depth,
            unreachable_pages,
            depth_distribution,
            pagerank_top,
            pagerank_bottom,
            generic_anchors,
            broken_links,
            links_to_redirects: links_to_redirects as usize,
            links_to_404: links_to_404 as usize,
        })
    }

    /// First seed URL of the project's crawl config, if any.
    fn home_url(&self, project_id: &str) -> Result<Option<String>, AppError> {
        let row: Option<String> = self
            .conn
            .query_row(
                "SELECT seed_urls FROM crawl_config WHERE project_id = ?1 LIMIT 1",
                params![project_id],
                |row| row.get(0),
            )
            .ok();
        match row {
            Some(json) => {
                let seeds: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
                Ok(seeds.into_iter().next())
            }
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use crate::models::{CrawlResult, PageLink};
    use rusqlite::Connection;

    fn test_repo() -> CrawlRepo<'static> {
        let conn = Box::leak(Box::new(Connection::open_in_memory().unwrap()));
        run_migrations(conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at) VALUES ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
        CrawlRepo::new(conn, None)
    }

    fn page(url: &str) -> CrawlResult {
        CrawlResult {
            id: format!("id-{}", url),
            config_id: "cfg".to_string(),
            project_id: "p1".to_string(),
            url: url.to_string(),
            status_code: Some(200),
            blocked: false,
            title: None,
            meta_description: None,
            h1: None,
            canonical: None,
            size_bytes: None,
            load_time_ms: None,
            is_indexable: Some(true),
            depth: 0,
            parent_url: None,
            crawl_timestamp: "2026-01-01T00:00:00Z".to_string(),
            links: Vec::new(),
            html_lang: None,
            hreflang_json: None,
            semantic_issues_json: None,
            html_body: None,
            readability_score: None,
            content_hash: None,
            duplicate_group_id: None,
            keywords_json: None,
            og_json: None,
            pagespeed_score: None,
            pagespeed_json: None,
            seo_score: None,
            seo_audit_json: None,
            redirect_from_url: None,
            response_headers_json: None,
            custom_extractions_json: None,
            extraction_html_truncated: false,
        }
    }

    fn link(from: &str, to: &str, anchor: Option<&str>, rel: &[&str]) -> PageLink {
        let rel_tokens: Vec<String> = rel.iter().map(|r| r.to_string()).collect();
        PageLink {
            from_url: from.to_string(),
            to_url: to.to_string(),
            config_id: "cfg".to_string(),
            project_id: "p1".to_string(),
            link_type: "a".to_string(),
            anchor_text: anchor.map(|a| a.to_string()),
            is_follow: !rel_tokens.iter().any(|t| t == "nofollow"),
            rel_tokens,
            is_sponsored: rel.contains(&"sponsored"),
            is_ugc: rel.contains(&"ugc"),
            is_internal: false,
        }
    }

    #[test]
    fn test_get_link_analysis_aggregates() {
        let repo = test_repo();
        repo.save_results_batch(&[
            page("https://x.com/a"),
            page("https://x.com/b"),
            page("https://x.com/c"),
        ])
        .unwrap();

        let mut links = vec![
            link("https://x.com/a", "https://x.com/b", Some("About us"), &[]),
            link(
                "https://x.com/a",
                "https://x.com/c",
                Some("here"),
                &["nofollow"],
            ),
            link("https://x.com/b", "https://x.com/b", Some("self"), &[]),
            link(
                "https://x.com/b",
                "https://ads.y.com/land",
                Some("Buy now"),
                &["sponsored"],
            ),
            link(
                "https://x.com/c",
                "https://forum.z.com/t",
                Some("User post"),
                &["ugc"],
            ),
        ];
        for l in &mut links {
            let from_host = l
                .from_url
                .split("//")
                .nth(1)
                .and_then(|h| h.split('/').next());
            let to_host = l
                .to_url
                .split("//")
                .nth(1)
                .and_then(|h| h.split('/').next());
            l.is_internal = from_host == to_host;
        }
        repo.save_links_batch(&links).unwrap();

        let analysis = repo.get_link_analysis("p1").unwrap();
        assert_eq!(analysis.total_links, 5);
        assert_eq!(analysis.internal_links, 3);
        assert_eq!(analysis.external_links, 2);
        assert_eq!(analysis.self_links, 1);
        assert_eq!(analysis.followed_links, 4);
        assert_eq!(analysis.nofollow_links, 1);
        assert_eq!(analysis.sponsored_links, 1);
        assert_eq!(analysis.ugc_links, 1);
        assert_eq!(analysis.unique_internal_targets, 2);
        assert_eq!(analysis.internal_pages, 3);

        assert_eq!(
            analysis.orphan_count, 1,
            "only the seed page a has no incoming internal link"
        );
        assert_eq!(analysis.orphan_pages, vec!["https://x.com/a".to_string()]);

        assert_eq!(
            analysis.dead_end_count, 1,
            "only c has no internal outbound"
        );
        assert_eq!(analysis.dead_end_pages, vec!["https://x.com/c".to_string()]);

        let anchors: Vec<&str> = analysis
            .top_anchors
            .iter()
            .map(|a| a.anchor.as_str())
            .collect();
        assert_eq!(anchors.len(), 5, "all non-empty anchors are listed");
        assert!(anchors.contains(&"here"));
        assert!(anchors.contains(&"About us"));

        assert_eq!(analysis.anchor_quality.generic, 1, "\"here\" is generic");
        assert_eq!(analysis.anchor_quality.descriptive, 4);
        assert_eq!(analysis.anchor_quality.url_anchors, 0);
        assert_eq!(analysis.anchor_quality.empty, 0);

        assert_eq!(analysis.external_domains.len(), 2);
        let ads = analysis
            .external_domains
            .iter()
            .find(|d| d.domain == "ads.y.com")
            .unwrap();
        assert_eq!(ads.count, 1);
        assert!(ads.sponsored == 1);
        let forum = analysis
            .external_domains
            .iter()
            .find(|d| d.domain == "forum.z.com")
            .unwrap();
        assert!(forum.ugc == 1);
    }

    #[test]
    fn test_project_has_links_empty() {
        let repo = test_repo();
        assert!(!repo.project_has_links("p1").unwrap());
        repo.save_links_batch(&[link("https://x.com/a", "https://x.com/b", None, &[])])
            .unwrap();
        assert!(repo.project_has_links("p1").unwrap());
    }

    #[test]
    fn test_paginated_link_lists() {
        let repo = test_repo();
        let pages: Vec<CrawlResult> = (b'a'..=b'o')
            .map(|c| page(&format!("https://x.com/{}", c as char)))
            .collect();
        repo.save_results_batch(&pages).unwrap();

        let mut links = Vec::new();
        // root -> a..j (incoming internal), a..j -> root (outgoing internal).
        for c in b'a'..=b'j' {
            let p = format!("https://x.com/{}", c as char);
            links.push(link("https://x.com/root", &p, Some("hit"), &[]));
            links.push(link(&p, "https://x.com/root", Some("back"), &[]));
        }
        // One external link so the external-domains aggregation has a row.
        links.push(link(
            "https://x.com/root",
            "https://ext.example.com",
            Some("ext"),
            &[],
        ));
        // k..o (5 pages) get no links at all: orphans + dead ends.
        for l in &mut links {
            let from_host = l
                .from_url
                .split("//")
                .nth(1)
                .and_then(|h| h.split('/').next());
            let to_host = l
                .to_url
                .split("//")
                .nth(1)
                .and_then(|h| h.split('/').next());
            l.is_internal = from_host == to_host;
        }
        repo.save_links_batch(&links).unwrap();

        let (page1, total) = repo.orphan_pages_page("p1", 1, 3).unwrap();
        assert_eq!(total, 5, "k..o are the only orphans");
        assert_eq!(page1.len(), 3);
        let (page2, _) = repo.orphan_pages_page("p1", 2, 3).unwrap();
        assert_eq!(page2.len(), 2);
        let mut combined = page1;
        combined.extend(page2);
        let expected: Vec<String> = (b'k'..=b'o')
            .map(|c| format!("https://x.com/{}", c as char))
            .collect();
        assert_eq!(combined, expected);

        let (dead, dtotal) = repo.dead_end_pages_page("p1", 1, 10).unwrap();
        assert_eq!(dtotal, 5, "k..o have no outgoing internal links");
        assert_eq!(dead, expected);

        let (anchors, atotal) = repo.top_anchors_page("p1", 1, 2).unwrap();
        assert_eq!(
            atotal, 3,
            "hit, back and ext are the distinct non-empty anchors"
        );
        assert_eq!(anchors.len(), 2);
        let (anchors2, _) = repo.top_anchors_page("p1", 2, 2).unwrap();
        assert_eq!(anchors2.len(), 1);
        assert_eq!(anchors[0].count, 10, "hit is used by root for a..j");

        let (domains, dtotal2) = repo.external_domains_page("p1", 1, 10).unwrap();
        assert_eq!(dtotal2, 1);
        assert_eq!(domains.len(), 1);
        assert_eq!(domains[0].domain, "ext.example.com");
        assert_eq!(domains[0].count, 1);
    }

    /// T30: chain home → a → b, c orphan. PageRank accumulates downstream
    /// (b > a > home), because rank flows forward and the end of the chain
    /// keeps what it receives — the design's first draft expected the
    /// opposite order, which is wrong for a pure chain. BFS is home=0, a=1,
    /// b=2; c is unreachable and an orphan.
    #[test]
    fn test_internal_linking_chain_pagerank_bfs_orphans() {
        let repo = test_repo();
        repo.conn
            .execute_batch(
                "UPDATE crawl_config SET seed_urls = '[\"https://x.com/\"]' WHERE project_id = 'p1';",
            )
            .unwrap();
        repo.save_results_batch(&[
            page("https://x.com/"),
            page("https://x.com/a"),
            page("https://x.com/b"),
            page("https://x.com/c"),
        ])
        .unwrap();
        let mut links = vec![
            link("https://x.com/", "https://x.com/a", Some("Sección A"), &[]),
            link("https://x.com/a", "https://x.com/b", Some("Sección B"), &[]),
        ];
        for l in &mut links {
            l.is_internal = true;
        }
        repo.save_links_batch(&links).unwrap();

        let view = repo.get_internal_linking("p1").unwrap();
        assert_eq!(view.total_internal_links, 2);
        assert_eq!(view.urls_with_inlinks, 2);
        assert_eq!(view.orphan_count, 2, "home and c have no incoming link");
        let orphan_urls: Vec<&str> = view.orphans.iter().map(|o| o.url.as_str()).collect();
        assert!(orphan_urls.contains(&"https://x.com/c"));
        assert!(orphan_urls.contains(&"https://x.com/"));

        assert_eq!(view.max_depth, 2);
        assert_eq!(view.unreachable_pages, 1);
        assert!((view.avg_depth.unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(view.depth_distribution.len(), 3);
        assert_eq!(view.depth_distribution[0].depth, 0);
        assert_eq!(view.depth_distribution[0].pages, 1);
        assert_eq!(view.depth_distribution[1].depth, 1);
        assert_eq!(view.depth_distribution[2].depth, 2);

        assert_eq!(view.pagerank_top[0].url, "https://x.com/b");
        assert!((view.pagerank_top[0].rank - 100.0).abs() < 1e-9);
        let rank = |url: &str| {
            view.pagerank_top
                .iter()
                .find(|r| r.url == url)
                .map(|r| r.rank)
                .unwrap()
        };
        assert!(rank("https://x.com/b") > rank("https://x.com/a"));
        assert!(rank("https://x.com/a") > rank("https://x.com/"));
        // Bottom lists only pages with inlinks, ascending: a then b.
        assert_eq!(view.pagerank_bottom.len(), 2);
        assert_eq!(view.pagerank_bottom[0].url, "https://x.com/a");
        assert_eq!(view.pagerank_bottom[1].url, "https://x.com/b");
    }

    /// T30: generic anchors (Spanish "aquí"), redirect/404 targets and the
    /// summary counts on a richer graph.
    #[test]
    fn test_internal_linking_anchors_and_broken_targets() {
        let repo = test_repo();
        let mut d = page("https://x.com/d");
        d.status_code = Some(404);
        let mut e = page("https://x.com/e");
        e.status_code = Some(301);
        repo.save_results_batch(&[
            page("https://x.com/"),
            page("https://x.com/a"),
            page("https://x.com/b"),
            page("https://x.com/c"),
            d,
            e,
        ])
        .unwrap();
        let mut links = vec![
            link("https://x.com/", "https://x.com/a", Some("Sección A"), &[]),
            link("https://x.com/", "https://x.com/a", Some("aquí"), &[]),
            link("https://x.com/a", "https://x.com/b", Some("Sección B"), &[]),
            link("https://x.com/a", "https://x.com/e", Some("Promo"), &[]),
            link("https://x.com/b", "https://x.com/d", Some("Rota"), &[]),
            link(
                "https://x.com/b",
                "https://x.com/",
                Some("Página principal"),
                &[],
            ),
        ];
        for l in &mut links {
            l.is_internal = true;
        }
        repo.save_links_batch(&links).unwrap();

        let view = repo.get_internal_linking("p1").unwrap();
        assert_eq!(view.total_internal_links, 6);
        assert_eq!(view.urls_with_inlinks, 5);
        assert_eq!(view.orphan_count, 1, "only c has no incoming link");
        assert_eq!(view.orphans[0].url, "https://x.com/c");

        assert_eq!(view.max_depth, 3);
        assert_eq!(view.unreachable_pages, 1);
        assert!((view.avg_depth.unwrap() - 1.6).abs() < 1e-9);
        assert_eq!(
            view.depth_distribution
                .iter()
                .map(|b| (b.depth, b.pages))
                .collect::<Vec<_>>(),
            vec![(0, 1), (1, 1), (2, 2), (3, 1)]
        );

        assert!((view.pagerank_top[0].rank - 100.0).abs() < 1e-9);
        assert!(
            view.pagerank_top.windows(2).all(|w| w[0].rank >= w[1].rank),
            "pagerank_top must be sorted descending"
        );
        assert!(
            view.pagerank_bottom
                .windows(2)
                .all(|w| w[0].rank <= w[1].rank),
            "pagerank_bottom must be sorted ascending"
        );
        assert!(
            view.pagerank_bottom
                .iter()
                .all(|r| r.inlinks > 0 && r.url != "https://x.com/c"),
            "bottom lists only pages with inlinks"
        );

        assert_eq!(view.generic_anchors.len(), 1);
        assert_eq!(view.generic_anchors[0].anchor, "aquí");
        assert_eq!(view.generic_anchors[0].count, 1);

        assert_eq!(view.broken_links.len(), 2);
        assert_eq!(view.links_to_404, 1);
        assert_eq!(view.links_to_redirects, 1);
        let broken_404 = view
            .broken_links
            .iter()
            .find(|b| b.status_code == 404)
            .unwrap();
        assert_eq!(broken_404.url, "https://x.com/d");
        assert_eq!(broken_404.links, 1);
        let broken_301 = view
            .broken_links
            .iter()
            .find(|b| b.status_code == 301)
            .unwrap();
        assert_eq!(broken_301.url, "https://x.com/e");
    }
}
