use serde::{Deserialize, Serialize};

/// Aggregate link metrics for a project, computed from `page_links`.
///
/// Everything is derived with plain SQL over the enriched link rows
/// (`rel_tokens`, `is_sponsored`, `is_ugc`, `is_internal`), so the panel does
/// not need the raw link graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkAnalysis {
    pub total_links: usize,
    pub internal_links: usize,
    pub external_links: usize,
    pub self_links: usize,
    pub followed_links: usize,
    pub nofollow_links: usize,
    pub sponsored_links: usize,
    pub ugc_links: usize,
    pub unique_internal_targets: usize,
    pub internal_pages: usize,
    pub orphan_count: usize,
    pub orphan_pages: Vec<String>,
    pub dead_end_count: usize,
    pub dead_end_pages: Vec<String>,
    pub top_anchors: Vec<AnchorAgg>,
    pub anchor_quality: AnchorQuality,
    pub external_domains: Vec<DomainAgg>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnchorAgg {
    pub anchor: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainAgg {
    pub domain: String,
    pub count: usize,
    pub nofollow: usize,
    pub sponsored: usize,
    pub ugc: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnchorQuality {
    pub descriptive: usize,
    pub generic: usize,
    pub url_anchors: usize,
    pub empty: usize,
}

/// Internal-linking view (T30 / E1.4 / M-01): PageRank, BFS depth, orphans
/// and broken internal targets for one project, computed on demand from
/// `page_links` + `crawled_pages` (no new table in v1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalLinking {
    pub total_internal_links: usize,
    pub urls_with_inlinks: usize,
    pub orphan_count: usize,
    /// Top 50 orphans, with their score and status when known.
    pub orphans: Vec<OrphanPage>,
    /// Mean BFS depth over reachable pages (None when nothing is reachable).
    pub avg_depth: Option<f64>,
    pub max_depth: u32,
    /// Crawled pages not reachable from the home URL via followed links.
    pub unreachable_pages: usize,
    pub depth_distribution: Vec<DepthBucket>,
    /// Highest internal PageRank first (0–100, max = 100).
    pub pagerank_top: Vec<RankedUrl>,
    /// Lowest PageRank among pages that do have inlinks (candidates to
    /// reinforce), ascending.
    pub pagerank_bottom: Vec<RankedUrl>,
    pub generic_anchors: Vec<AnchorAgg>,
    /// Internal targets that redirect (3xx) or are missing (404), by link count.
    pub broken_links: Vec<BrokenInternalLink>,
    /// Total internal links pointing at a 3xx target.
    pub links_to_redirects: usize,
    /// Total internal links pointing at a 404 target.
    pub links_to_404: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanPage {
    pub url: String,
    pub score: Option<f64>,
    pub status_code: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedUrl {
    pub url: String,
    /// Internal PageRank, normalized so the strongest page scores 100.
    pub rank: f64,
    pub inlinks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DepthBucket {
    pub depth: u32,
    pub pages: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokenInternalLink {
    pub url: String,
    pub status_code: u16,
    /// How many internal links point at this URL.
    pub links: usize,
}
