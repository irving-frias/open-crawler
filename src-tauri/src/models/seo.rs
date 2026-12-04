use serde::{Deserialize, Serialize};

/// Aggregate SEO stats across a project's crawled pages.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SeoOverview {
    /// Number of pages that have been audited (seo_score present).
    pub audited_pages: u32,
    /// Total pages in the project (audited or not).
    pub total_pages: u32,
    /// Average SEO score across audited pages (0..100).
    pub avg_score: Option<f64>,
    /// Overall letter grade for the average score (A..F).
    pub avg_grade: Option<String>,
    /// Number of audited pages per letter grade.
    pub grade_distribution: Vec<GradeCount>,
    /// Average score per category across audited pages.
    pub category_averages: Vec<SeoCategoryAvg>,
    /// Most common failing checks across all audited pages.
    pub top_issues: Vec<SeoIssueCount>,
    /// Total priority fixes across all audited pages.
    pub total_fixes: u32,
    /// Site-level link health checks (orphans, dead ends, anchor quality,
    /// link-nature balance) computed from the crawl's `page_links` graph.
    #[serde(default)]
    pub link_checks: Vec<crate::seo::audit::CheckResult>,
    /// 0..100 score derived from `link_checks` (None when there is no link
    /// data yet, e.g. before the first crawl completes).
    #[serde(default)]
    pub link_score: Option<f64>,
    /// Letter grade derived from `link_score`.
    #[serde(default)]
    pub link_grade: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GradeCount {
    pub grade: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeoCategoryAvg {
    pub category: String,
    pub avg_score: f64,
    pub pages: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeoIssueCount {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub occurrences: u32,
    /// Impact score (T28): occurrences × severity weight (error 3, warning
    /// 2, info 1). The overview orders top issues by this score.
    #[serde(default)]
    pub impact_score: u32,
    pub message: String,
    pub guidance: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// Concrete offending elements (up to 3) sampled from failing pages, so the
    /// overview can point at real markup instead of a bare check name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<crate::crawler::parser::SemanticIssue>,
}

/// Site Health Score (E1.3 / M-06): one 0-100 number for the whole site, with
/// its published formula (100 × audited pages with no error-severity failed
/// check / audited pages) and the per-snapshot history behind it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthScore {
    /// 0-100, one decimal; None when nothing has been audited yet.
    pub score: Option<f64>,
    /// Band key suffix (`excellent` | `good` | `fair` | `poor`); None with
    /// no score.
    pub band: Option<String>,
    /// Audited pages (seo_score present).
    pub total_pages: u32,
    /// Audited pages with no failed check at all (clean).
    pub clean_pages: u32,
    /// Audited pages with at least one error-severity failed check.
    pub pages_with_errors: u32,
    /// Audited pages with failed checks but no error (warnings/info only).
    pub pages_with_warnings_only: u32,
    /// One point per snapshot, oldest first (at most 12, the retention
    /// default). Points with no audited pages carry `score: None`.
    pub history: Vec<HealthPoint>,
}

/// One page affected by a failing check, loaded on demand from the site panel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeoIssuePage {
    pub page_id: String,
    pub url: String,
    pub title: Option<String>,
    pub seo_score: Option<f64>,
    pub severity: String,
    pub message: String,
    pub guidance: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub examples: Vec<crate::crawler::parser::SemanticIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeoIssuePageResult {
    pub pages: Vec<SeoIssuePage>,
    pub total: u32,
    pub page: u32,
    pub page_size: u32,
}

/// One Health Score value in time, from a crawl snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthPoint {
    pub snapshot_time: String,
    pub score: Option<f64>,
}

/// Worst audited page for the PDF report (T29): lowest SEO score first,
/// with the count of error-severity failed checks on the page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorstPage {
    pub url: String,
    pub score: f64,
    pub errors: u32,
}
