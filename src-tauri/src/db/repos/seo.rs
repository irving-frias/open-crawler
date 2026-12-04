use std::cmp::Ordering;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::error::AppError;
use crate::models::{
    GradeCount, HealthPoint, HealthScore, SeoCategoryAvg, SeoIssueCount, SeoOverview, WorstPage,
};
use crate::seo::audit::CheckResult;
use crate::seo::{priority, score as seo_score, SeoAuditResult};

use super::{delete_where_id_in, execute_multi_row_insert, sql_box, CrawlRepo};

/// Stored per-page SEO columns.
#[derive(Debug, Clone)]
pub struct StoredSeoAudit {
    pub score: Option<f64>,
    pub json: Option<String>,
}

/// Compact skeleton of one audit check (S2). It carries every check's
/// identity — id, category, severity, weight, passed — but NOT the
/// message/guidance: failed checks' detail lives in `seo_check_issues`,
/// and passed-check messages can embed page-specific numbers (e.g.
/// `load_time`, `title_length`), so no static registry could reproduce
/// them. The frontend localizes known check ids from its own dictionary
/// anyway (`CheckResult.message` is documented as a fallback), and the
/// export never uses passed checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CheckSkeleton {
    /// Check id, e.g. `title_present`.
    #[serde(rename = "i")]
    id: String,
    /// Category slug.
    #[serde(rename = "c")]
    category: String,
    /// Severity: error | warning | info.
    #[serde(rename = "s")]
    severity: String,
    /// Contribution weight within its category.
    #[serde(rename = "w")]
    weight: f64,
    /// Whether the check passed.
    #[serde(rename = "p")]
    passed: bool,
}

/// Serializes an audit's checks into the compact `seo_audit_skeletons`
/// form (one skeleton per check, passed and failed). Returns `None` when
/// the audit has no checks at all.
fn compact_audit(audit: &SeoAuditResult) -> Option<String> {
    if audit.checks.is_empty() {
        return None;
    }
    let skeletons: Vec<CheckSkeleton> = audit
        .checks
        .iter()
        .map(|c| CheckSkeleton {
            id: c.id.clone(),
            category: c.category.clone(),
            severity: c.severity.clone(),
            weight: c.weight,
            passed: c.passed,
        })
        .collect();
    serde_json::to_string(&skeletons).ok()
}

/// Deletes the normalized `seo_category_scores` / `seo_check_issues` rows for
/// the given page ids, one statement per table. Re-crawls replace page rows
/// per URL and the replaced ids differ from the new ones, so stale normalized
/// rows must be removed.
/// Deletes the normalized SEO rows of the given pages, keeping the
/// per-project counters (`project_seo_counts`, T14) in sync: the pages'
/// current counts are subtracted before the rows are removed. Callers must
/// call this while the `crawled_pages` rows still exist (their
/// `seo_priority_fix_count` is the old fix count); `save_result` orders its
/// deletes accordingly. If a page row is already gone, its project is read
/// from the normalized rows and only the category/check counts are
/// subtracted.
pub(crate) fn delete_seo_normalized(tx: &Connection, page_ids: &[String]) -> Result<(), AppError> {
    if page_ids.is_empty() {
        return Ok(());
    }
    for page_id in page_ids {
        let (project_id, fix_count): (String, i64) = match tx.query_row(
            "SELECT project_id, seo_priority_fix_count FROM crawled_pages WHERE id = ?1",
            params![page_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ) {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                // Page row already gone (should not happen in the current
                // call order): fall back to the normalized rows' project and
                // no fix count, so the other two counters stay exact.
                match tx.query_row(
                    "SELECT DISTINCT project_id FROM seo_category_scores WHERE page_id = ?1",
                    params![page_id],
                    |row| row.get::<_, String>(0),
                ) {
                    Ok(p) => (p, 0),
                    Err(_) => continue,
                }
            }
            Err(e) => return Err(e.into()),
        };
        let cat: i64 = tx.query_row(
            "SELECT COUNT(*) FROM seo_category_scores WHERE page_id = ?1",
            params![page_id],
            |row| row.get(0),
        )?;
        let chk: i64 = tx.query_row(
            "SELECT COUNT(*) FROM seo_check_issues WHERE page_id = ?1",
            params![page_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE project_seo_counts
             SET category_count = MAX(0, category_count - ?2),
                 check_issue_count = MAX(0, check_issue_count - ?3),
                 priority_fix_total = MAX(0, priority_fix_total - ?4)
             WHERE project_id = ?1",
            params![project_id, cat, chk, fix_count],
        )?;
    }
    for table in ["seo_category_scores", "seo_check_issues"] {
        delete_where_id_in(tx, table, "page_id", page_ids)?;
    }
    Ok(())
}

/// S2: what to persist for an audit JSON, parsed once. Returns
/// `(json_to_store, skeletons)`: `None` JSON + the compact skeletons when
/// the audit parses as a current `SeoAuditResult` (the skeletons capture
/// it fully); the raw JSON + no skeletons otherwise, so unparseable/foreign
/// audits are preserved verbatim, as before S2. Callers write both values
/// in the same INSERT/UPDATE that stores the page row, so no second
/// statement rewrites the row — the extra CASE UPDATE this replaced cost
/// ~25% throughput in the 100k window (two S2 runs: 39.800 / 32.300 pages
/// vs 52.297 R8).
pub(crate) fn audit_to_store(json: &Option<String>) -> (Option<String>, Option<String>) {
    let Some(j) = json else {
        return (None, None);
    };
    let Ok(audit) = serde_json::from_str::<SeoAuditResult>(j) else {
        return (Some(j.clone()), None);
    };
    (None, compact_audit(&audit))
}

/// Writes the normalized SEO rows (per-category scores, failing checks and
/// the priority-fix count) for a single page from its stored audit JSON.
/// Called from within the page save transaction so the normalized data is
/// always in sync with `crawled_pages`.
pub(crate) fn save_seo_normalized(
    tx: &Connection,
    project_id: &str,
    page_id: &str,
    seo_audit_json: &Option<String>,
) -> Result<(), AppError> {
    save_seo_normalized_batch(tx, &[(project_id, page_id, seo_audit_json)])
}

/// Batch variant of [`save_seo_normalized`]: one multi-row INSERT per table
/// for the whole batch (chunked under the SQLite bind-parameter limit) plus
/// a single `UPDATE ... CASE` per chunk for the `seo_priority_fix_count`
/// column. Pages with no audit JSON or unparseable JSON contribute no rows,
/// exactly like the single-page writer. Callers must have inserted the
/// `crawled_pages` rows first, since the fix-count UPDATE targets them.
pub(crate) fn save_seo_normalized_batch(
    tx: &Connection,
    pages: &[(&str, &str, &Option<String>)],
) -> Result<(), AppError> {
    let mut cat_rows: Vec<Vec<Box<dyn rusqlite::types::ToSql>>> = Vec::new();
    let mut check_rows: Vec<Vec<Box<dyn rusqlite::types::ToSql>>> = Vec::new();
    let mut fix_counts: Vec<(String, i64)> = Vec::new();
    // S2: the compact skeletons are written by the caller's INSERT (see
    // `audit_to_store`); this function only writes the normalized rows.
    // Per-project deltas for the materialized counters (T14).
    let mut deltas: std::collections::HashMap<String, (i64, i64, i64)> =
        std::collections::HashMap::new();
    for (project_id, page_id, seo_audit_json) in pages {
        let Some(json) = seo_audit_json else {
            continue;
        };
        let Ok(audit) = serde_json::from_str::<SeoAuditResult>(json) else {
            continue;
        };
        let failed = audit.checks.iter().filter(|c| !c.passed).count() as i64;
        let entry = deltas.entry(project_id.to_string()).or_default();
        entry.0 += audit.categories.len() as i64;
        entry.1 += failed;
        entry.2 += audit.priority_fixes.len() as i64;
        // Every category is persisted, including skipped ones (score None ->
        // NULL): the XLSX "SEO Audit" sheet writes one row per category and
        // `count_seo_rows` counts them from this table, so omitting skipped
        // categories would undercount. `get_seo_overview` filters NULL
        // scores out of its averages, so aggregation is unaffected.
        for cat in &audit.categories {
            cat_rows.push(vec![
                sql_box(page_id.to_string()),
                sql_box(project_id.to_string()),
                sql_box(cat.category.clone()),
                sql_box(cat.score),
            ]);
        }
        for check in audit.checks.iter().filter(|c| !c.passed) {
            let examples_json = if check.examples.is_empty() {
                None
            } else {
                serde_json::to_string(&check.examples).ok()
            };
            check_rows.push(vec![
                sql_box(page_id.to_string()),
                sql_box(project_id.to_string()),
                sql_box(check.category.clone()),
                sql_box(check.severity.clone()),
                sql_box(check.id.clone()),
                sql_box(check.message.clone()),
                sql_box(check.guidance.clone()),
                sql_box(check.evidence.clone()),
                sql_box(examples_json),
            ]);
        }
        fix_counts.push((page_id.to_string(), audit.priority_fixes.len() as i64));
    }

    execute_multi_row_insert(
        tx,
        "INSERT INTO seo_category_scores (page_id, project_id, category, score) VALUES",
        &cat_rows,
    )?;
    execute_multi_row_insert(
        tx,
        "INSERT INTO seo_check_issues
            (page_id, project_id, category, severity, check_id, message, guidance, evidence, examples_json) VALUES",
        &check_rows,
    )?;

    // One UPDATE per chunk: CASE maps each page id to its fix count.
    for chunk in fix_counts.chunks(200) {
        let mut sql = String::from("UPDATE crawled_pages SET seo_priority_fix_count = CASE id");
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        for (page_id, count) in chunk {
            sql.push_str(" WHEN ? THEN ?");
            params.push(sql_box(page_id.clone()));
            params.push(sql_box(*count));
        }
        sql.push_str(" END WHERE id IN (");
        sql.push_str(
            &std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(","),
        );
        sql.push(')');
        for (page_id, _) in chunk {
            params.push(sql_box(page_id.clone()));
        }
        tx.execute(
            &sql,
            rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
        )?;
    }

    // Keep the per-project counters in sync (T14). The INSERTs above already
    // succeeded, so a failure here fails the whole transaction like any
    // other write in this function.
    for (project_id, (cats, checks, fixes)) in &deltas {
        tx.execute(
            "INSERT INTO project_seo_counts
                 (project_id, category_count, check_issue_count, priority_fix_total)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(project_id) DO UPDATE SET
                 category_count = category_count + excluded.category_count,
                 check_issue_count = check_issue_count + excluded.check_issue_count,
                 priority_fix_total = priority_fix_total + excluded.priority_fix_total",
            params![project_id, cats, checks, fixes],
        )?;
    }
    Ok(())
}

/// Single-page write inside an already-open transaction. Shared by
/// [`CrawlRepo::update_seo_audit`] (one transaction per call) and
/// [`CrawlRepo::update_seo_audits_batch`] (one transaction for the batch).
fn update_seo_audit_in_tx(
    tx: &Connection,
    project_id: &str,
    page_id: &str,
    score: f64,
    json: Option<&str>,
    response_headers_json: Option<&str>,
) -> Result<(), AppError> {
    // S2: the full audit JSON is no longer persisted when it parses as a
    // current audit; the compact skeletons are written in this same UPDATE
    // (one parse via `audit_to_store`); unparseable JSON is stored
    // verbatim, as before.
    let (json_to_store, skeletons) = audit_to_store(&json.map(|s| s.to_string()));
    tx.execute(
        "UPDATE crawled_pages SET seo_score = ?1, seo_audit_json = ?2, seo_audit_skeletons = ?3, response_headers_json = ?4 WHERE id = ?5",
        params![score, json_to_store, skeletons, response_headers_json, page_id],
    )?;
    // Keep normalized rows in sync after a re-audit.
    delete_seo_normalized(tx, std::slice::from_ref(&page_id.to_string()))?;
    save_seo_normalized(tx, project_id, page_id, &json.map(|s| s.to_string()))?;
    Ok(())
}

/// Max pages per keyword bucket in `compute_seo_clusters`. A keyword shared
/// by more pages is generic noise with no clustering signal; comparing all
/// its pairs is what made the function quadratic (T13: 247 s at 10k worst
/// case, ~7 h extrapolated at 100k).
const MAX_CLUSTER_BUCKET_PAGES: usize = 400;

/// Shared-keyword count of two *sorted, deduplicated* keyword lists
/// (two-pointer intersection, O(|a| + |b|)).
fn count_shared_sorted(a: &[String], b: &[String]) -> usize {
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
        }
    }
    shared
}

/// Rebuilds the full `SeoAuditResult` of a page whose audit JSON was not
/// stored (S2 rows), from the compact skeletons + the normalized tables.
/// Returns `None` when the page has no compact form (legacy rows use their
/// stored JSON; pre-audit pages have neither) or when the compact form is
/// corrupt — reconstruction never fails a read (R6 pattern).
/// Categories are recomputed with `score::compute`, so their aggregates
/// match the original audit exactly; `priority_fixes` come from the same
/// pure `priority::build` the audit itself uses. Passed checks carry empty
/// `message`/`guidance` (see `PassedCheckSkeleton`); the score is the stored
/// column, not a recomputation.
pub(crate) fn reconstruct_audit(
    conn: &Connection,
    page_id: &str,
    score: f64,
) -> Result<Option<SeoAuditResult>, AppError> {
    let compact: Option<String> = conn
        .query_row(
            "SELECT seo_audit_skeletons FROM crawled_pages WHERE id = ?1",
            params![page_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let Some(compact) = compact else {
        return Ok(None);
    };
    let Ok(skeletons) = serde_json::from_str::<Vec<CheckSkeleton>>(&compact) else {
        return Ok(None);
    };
    let failed = failed_check_details(conn, page_id)?;
    let stored = stored_categories(conn, page_id)?;
    Ok(Some(assemble_audit(skeletons, &failed, score, &stored)))
}

/// The categories a page's audit had, as stored by `save_seo_normalized`
/// (`seo_category_scores` holds every category, skipped ones included).
/// Reconstruction keeps exactly this set: `score::compute` would otherwise
/// emit all twelve `CATEGORY_ORDER` entries, which overcounts audits whose
/// own `categories` list is shorter (hand-made fixtures, older engines).
fn stored_categories(
    conn: &Connection,
    page_id: &str,
) -> Result<std::collections::HashSet<String>, AppError> {
    let mut stmt = conn.prepare("SELECT category FROM seo_category_scores WHERE page_id = ?1")?;
    let rows = stmt.query_map(params![page_id], |row| row.get::<_, String>(0))?;
    rows.collect::<Result<std::collections::HashSet<_>, _>>()
        .map_err(AppError::from)
}

/// The stored detail of a page's failing checks (message, guidance,
/// evidence, examples), keyed by check id.
type FailedDetails = std::collections::HashMap<
    String,
    (
        String,
        String,
        Option<String>,
        Vec<crate::crawler::parser::SemanticIssue>,
    ),
>;

fn failed_check_details(conn: &Connection, page_id: &str) -> Result<FailedDetails, AppError> {
    let mut stmt = conn.prepare(
        "SELECT check_id, message, guidance, evidence, examples_json
         FROM seo_check_issues WHERE page_id = ?1",
    )?;
    let rows = stmt.query_map(params![page_id], |row| {
        let examples: Vec<crate::crawler::parser::SemanticIssue> = row
            .get::<_, Option<String>>(4)?
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        Ok((
            row.get::<_, String>(0)?,
            (
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                examples,
            ),
        ))
    })?;
    rows.collect::<Result<FailedDetails, _>>()
        .map_err(AppError::from)
}

/// Assembles a `SeoAuditResult` from compact skeletons + failing-check
/// detail. Shared by the single-page and batch reconstruction paths.
/// Skeletons carry every check's id/category/severity/weight/passed, so the
/// aggregates are exact; only passed-check messages are empty (the frontend
/// localizes them by id). `stored_categories` is the page's category set
/// from `seo_category_scores`; `compute` would otherwise emit all twelve
/// `CATEGORY_ORDER` entries.
fn assemble_audit(
    skeletons: Vec<CheckSkeleton>,
    failed: &FailedDetails,
    score: f64,
    stored_categories: &std::collections::HashSet<String>,
) -> SeoAuditResult {
    let mut checks: Vec<CheckResult> = skeletons
        .into_iter()
        .map(|s| {
            if let Some((message, guidance, evidence, examples)) = failed.get(&s.id) {
                CheckResult {
                    id: s.id,
                    category: s.category,
                    severity: s.severity,
                    passed: false,
                    weight: s.weight,
                    message: message.clone(),
                    guidance: guidance.clone(),
                    evidence: evidence.clone(),
                    examples: examples.clone(),
                }
            } else {
                CheckResult {
                    id: s.id,
                    category: s.category,
                    severity: s.severity,
                    passed: s.passed,
                    weight: s.weight,
                    message: String::new(),
                    guidance: String::new(),
                    evidence: None,
                    examples: Vec::new(),
                }
            }
        })
        .collect();
    // Deterministic order: category order, then id (the original run_all
    // order is grouped by category; the UI groups by category and the
    // export only iterates failing checks).
    checks.sort_by(|a, b| {
        let rank = |c: &str| {
            seo_score::CATEGORY_ORDER
                .iter()
                .position(|o| *o == c)
                .unwrap_or(usize::MAX)
        };
        rank(&a.category)
            .cmp(&rank(&b.category))
            .then(a.id.cmp(&b.id))
    });
    let (_, _, mut categories) = seo_score::compute(&checks);
    categories.retain(|c| stored_categories.contains(&c.category));
    let priority_fixes = priority::build(&checks);
    SeoAuditResult {
        score,
        grade: seo_score::grade_for(score),
        categories,
        checks,
        priority_fixes,
    }
}

/// Batch reconstruction for the export fill: one query for the pages'
/// scores + compact forms, one for all their failing checks. Pages without
/// a compact form are skipped (legacy rows are parsed from their stored
/// JSON by the caller).
pub(crate) fn reconstruct_audits_batch(
    conn: &Connection,
    page_ids: &[String],
) -> Result<std::collections::HashMap<String, SeoAuditResult>, AppError> {
    let mut out = std::collections::HashMap::new();
    if page_ids.is_empty() {
        return Ok(out);
    }
    let placeholders = std::iter::repeat_n("?", page_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let mut stmt = conn.prepare(&format!(
        "SELECT id, seo_score, seo_audit_skeletons FROM crawled_pages WHERE id IN ({placeholders})"
    ))?;
    let params: Vec<&dyn rusqlite::types::ToSql> = page_ids
        .iter()
        .map(|id| id as &dyn rusqlite::types::ToSql)
        .collect();
    let rows = stmt.query_map(&params[..], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<f64>>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut stmt = conn.prepare(&format!(
        "SELECT page_id, check_id, message, guidance, evidence, examples_json
         FROM seo_check_issues WHERE page_id IN ({placeholders})"
    ))?;
    let failed_rows = stmt.query_map(&params[..], |row| {
        let examples: Vec<crate::crawler::parser::SemanticIssue> = row
            .get::<_, Option<String>>(5)?
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            (
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                examples,
            ),
        ))
    })?;
    let mut failed_by_page: std::collections::HashMap<String, FailedDetails> =
        std::collections::HashMap::new();
    for row in failed_rows {
        let (page_id, check_id, detail) = row?;
        failed_by_page
            .entry(page_id)
            .or_default()
            .insert(check_id, detail);
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT page_id, category FROM seo_category_scores WHERE page_id IN ({placeholders})"
    ))?;
    let cat_rows = stmt.query_map(&params[..], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut cats_by_page: std::collections::HashMap<String, std::collections::HashSet<String>> =
        std::collections::HashMap::new();
    for row in cat_rows {
        let (page_id, category) = row?;
        cats_by_page.entry(page_id).or_default().insert(category);
    }
    for row in rows {
        let (id, score, compact) = row?;
        let Some(score) = score else { continue };
        let Some(compact) = compact else { continue };
        let Ok(skeletons) = serde_json::from_str::<Vec<CheckSkeleton>>(&compact) else {
            continue;
        };
        let empty = FailedDetails::new();
        let failed = failed_by_page.get(&id).unwrap_or(&empty);
        let empty_cats = std::collections::HashSet::new();
        let stored = cats_by_page.get(&id).unwrap_or(&empty_cats);
        out.insert(id, assemble_audit(skeletons, failed, score, stored));
    }
    Ok(out)
}

impl<'a> CrawlRepo<'a> {
    pub fn get_seo_audit_json(&self, page_id: &str) -> Result<Option<StoredSeoAudit>, AppError> {
        let row = self
            .conn
            .query_row(
                "SELECT seo_score, seo_audit_json FROM crawled_pages WHERE id = ?1",
                params![page_id],
                |row| {
                    Ok(StoredSeoAudit {
                        score: row.get::<_, Option<f64>>(0)?,
                        json: row.get::<_, Option<String>>(1)?,
                    })
                },
            )
            .optional()?;
        let Some(mut stored) = row else {
            return Ok(None);
        };
        // S2: rows without a stored JSON carry compact skeletons instead;
        // return the reconstructed audit so callers keep seeing a JSON.
        if stored.json.is_none() {
            if let Some(score) = stored.score {
                if let Some(audit) = reconstruct_audit(self.conn, page_id, score)? {
                    stored.json = serde_json::to_string(&audit).ok();
                }
            }
        }
        Ok(Some(stored))
    }

    /// Fills `seo_audit_json` for pages whose audit JSON was not stored
    /// (S2 rows) by batch-reconstructing them, so readers that parse the
    /// stored JSON (detail panel, export) work unchanged. Pages with a
    /// stored JSON or without any audit are left alone.
    pub fn fill_seo_audit_json(
        &self,
        pages: &mut [crate::models::CrawlResult],
    ) -> Result<(), AppError> {
        let ids: Vec<String> = pages
            .iter()
            .filter(|p| p.seo_audit_json.is_none())
            .map(|p| p.id.clone())
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let audits = reconstruct_audits_batch(self.conn, &ids)?;
        for page in pages.iter_mut() {
            if page.seo_audit_json.is_none() {
                if let Some(audit) = audits.get(&page.id) {
                    page.seo_audit_json = serde_json::to_string(audit).ok();
                }
            }
        }
        Ok(())
    }

    pub fn update_seo_audit(
        &self,
        project_id: &str,
        page_id: &str,
        score: f64,
        json: Option<&str>,
        response_headers_json: Option<&str>,
    ) -> Result<(), AppError> {
        let tx = self.conn.unchecked_transaction()?;
        update_seo_audit_in_tx(&tx, project_id, page_id, score, json, response_headers_json)?;
        tx.commit()?;
        Ok(())
    }

    /// Persists a whole re-audit in **one** transaction: one `UPDATE` per
    /// page plus its normalized rows, committed together. This is what the
    /// bulk re-audit uses — the old per-page `update_seo_audit` call inside
    /// the audit loop was one transaction per page (the N+1 write pattern).
    /// An empty batch is a no-op. On any failure nothing is committed.
    pub fn update_seo_audits_batch(
        &self,
        project_id: &str,
        audits: &[(String, f64, Option<String>, Option<String>)],
    ) -> Result<(), AppError> {
        if audits.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        for (page_id, score, json, headers_json) in audits {
            update_seo_audit_in_tx(
                &tx,
                project_id,
                page_id,
                *score,
                json.as_deref(),
                headers_json.as_deref(),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Aggregates stored SEO audits into a project-level overview using SQL
    /// over the normalized `seo_category_scores` / `seo_check_issues` tables
    /// (instead of loading every `seo_audit_json` blob and re-parsing it).
    pub fn get_seo_overview(&self, project_id: &str) -> Result<SeoOverview, AppError> {
        let total_pages: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM crawled_pages WHERE project_id = ?1",
            params![project_id],
            |r| r.get(0),
        )?;

        // Site-level link health: computed once per project from the link graph.
        let (link_checks, link_score, link_grade) = {
            let analysis = self.get_link_analysis(project_id)?;
            if analysis.internal_pages == 0 && analysis.total_links == 0 {
                (Vec::new(), None, None)
            } else {
                let checks = crate::seo::checks::run_site_link_checks(&analysis);
                let (score, grade, _) = crate::seo::score::compute(&checks);
                (checks, Some(score), Some(grade))
            }
        };

        let (audited_pages, avg_score, total_fixes): (u32, f64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(AVG(seo_score), 0),
                        COALESCE(SUM(seo_priority_fix_count), 0)
                 FROM crawled_pages
                 WHERE project_id = ?1 AND seo_score IS NOT NULL",
            params![project_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

        if audited_pages == 0 {
            return Ok(SeoOverview {
                audited_pages: 0,
                total_pages,
                link_checks,
                link_score,
                link_grade,
                ..Default::default()
            });
        }

        // Grade distribution from the score column.
        let mut grade_stmt = self.conn.prepare(
            "SELECT CASE
                        WHEN seo_score >= 90 THEN 'A'
                        WHEN seo_score >= 80 THEN 'B'
                        WHEN seo_score >= 70 THEN 'C'
                        WHEN seo_score >= 60 THEN 'D'
                        ELSE 'F'
                    END AS grade, COUNT(*)
             FROM crawled_pages
             WHERE project_id = ?1 AND seo_score IS NOT NULL
             GROUP BY grade",
        )?;
        let grade_counts: Vec<GradeCount> = grade_stmt
            .query_map(params![project_id], |row| {
                Ok(GradeCount {
                    grade: row.get(0)?,
                    count: row.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        // Per-category averages across pages. Skipped categories are stored
        // with a NULL score (see `save_seo_normalized`) and must not count
        // towards the average or the page count for the category.
        let mut cat_stmt = self.conn.prepare(
            "SELECT category, AVG(score), COUNT(DISTINCT page_id)
             FROM seo_category_scores
             WHERE project_id = ?1 AND score IS NOT NULL
             GROUP BY category",
        )?;
        let mut category_averages: Vec<SeoCategoryAvg> = cat_stmt
            .query_map(params![project_id], |row| {
                Ok(SeoCategoryAvg {
                    category: row.get(0)?,
                    avg_score: row.get(1)?,
                    pages: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        category_averages.sort_by(|a, b| a.category.cmp(&b.category));

        // Most common failing checks, aggregated across pages, ordered by
        // impact (T28): pages affected × severity weight (error 3, warning
        // 2, info 1). Frequency counts on purpose — a warning on 5 pages
        // outranks an error on 2. Ties break by occurrences.
        struct FailingCheck {
            category: String,
            severity: String,
            check_id: String,
            occurrences: i64,
            impact_score: i64,
            message: String,
            guidance: String,
            evidence: Option<String>,
        }

        let mut issue_stmt = self.conn.prepare(
            "SELECT category, severity, check_id, COUNT(*),
                    COUNT(*) * CASE severity WHEN 'error' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END,
                    MAX(message), MAX(guidance), MAX(evidence)
             FROM seo_check_issues
             WHERE project_id = ?1
             GROUP BY category, severity, check_id
             ORDER BY 5 DESC, 4 DESC
             LIMIT 15",
        )?;
        let top_checks: Vec<FailingCheck> = issue_stmt
            .query_map(params![project_id], |row| {
                Ok(FailingCheck {
                    category: row.get(0)?,
                    severity: row.get(1)?,
                    check_id: row.get(2)?,
                    occurrences: row.get(3)?,
                    impact_score: row.get(4)?,
                    message: row.get(5)?,
                    guidance: row.get(6)?,
                    evidence: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        // Sample up to 3 concrete offending elements per failing check.
        let mut top_issues: Vec<SeoIssueCount> = Vec::with_capacity(top_checks.len());
        for failing in top_checks {
            let mut examples = Vec::new();
            let mut ex_stmt = self.conn.prepare(
                "SELECT examples_json FROM seo_check_issues
                 WHERE project_id = ?1 AND check_id = ?2
                   AND examples_json IS NOT NULL
                 LIMIT 3",
            )?;
            let example_rows: Vec<String> = ex_stmt
                .query_map(params![project_id, failing.check_id], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for json in example_rows {
                if let Ok(items) =
                    serde_json::from_str::<Vec<crate::crawler::parser::SemanticIssue>>(&json)
                {
                    examples.extend(items);
                }
            }
            examples.truncate(3);

            top_issues.push(SeoIssueCount {
                id: failing.check_id,
                category: failing.category,
                severity: failing.severity,
                occurrences: failing.occurrences as u32,
                impact_score: failing.impact_score as u32,
                message: failing.message,
                guidance: failing.guidance,
                evidence: failing.evidence,
                examples,
            });
        }

        Ok(SeoOverview {
            audited_pages,
            total_pages,
            avg_score: Some(avg_score),
            avg_grade: Some(crate::seo::score::grade_for(avg_score)),
            grade_distribution: grade_counts,
            category_averages,
            top_issues,
            total_fixes: total_fixes as u32,
            link_checks,
            link_score,
            link_grade,
        })
    }

    /// Every failing check of the project (F2-T06 annex): the same
    /// aggregation as the overview's top issues, but without the `LIMIT 15`
    /// — the annex must list them all. Examples are omitted on purpose
    /// (the annex is a compact table; the work list carries the detail).
    pub fn get_all_issue_counts(&self, project_id: &str) -> Result<Vec<SeoIssueCount>, AppError> {
        self.get_issue_counts(project_id, None)
    }

    /// All opportunities in one category. Filtering happens before grouping so
    /// a category is never limited to the checks present in the global top 15.
    pub fn get_category_issue_counts(
        &self,
        project_id: &str,
        category: &str,
    ) -> Result<Vec<SeoIssueCount>, AppError> {
        self.get_issue_counts(project_id, Some(category))
    }

    fn get_issue_counts(
        &self,
        project_id: &str,
        category: Option<&str>,
    ) -> Result<Vec<SeoIssueCount>, AppError> {
        type IssueCountRow = (
            String,
            String,
            String,
            i64,
            i64,
            String,
            String,
            Option<String>,
        );
        let mut stmt = self.conn.prepare(
            "SELECT i.category, i.severity, i.check_id, COUNT(*),
                    COUNT(*) * CASE i.severity WHEN 'error' THEN 3 WHEN 'warning' THEN 2 ELSE 1 END,
                    MAX(i.message), MAX(i.guidance), MAX(i.evidence)
             FROM seo_check_issues i
             WHERE i.project_id = ?1 AND (?2 IS NULL OR i.category = ?2)
               AND EXISTS (SELECT 1 FROM crawled_pages p
                           WHERE p.id = i.page_id AND p.project_id = i.project_id)
             GROUP BY i.category, i.severity, i.check_id
             ORDER BY 5 DESC, 4 DESC",
        )?;
        let rows: Vec<IssueCountRow> = stmt
            .query_map(params![project_id, category], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .map(
                |(
                    category,
                    severity,
                    check_id,
                    occurrences,
                    impact_score,
                    message,
                    guidance,
                    evidence,
                )| {
                    SeoIssueCount {
                        id: check_id,
                        category,
                        severity,
                        occurrences: occurrences as u32,
                        impact_score: impact_score as u32,
                        message,
                        guidance,
                        evidence,
                        examples: Vec::new(),
                    }
                },
            )
            .collect())
    }

    /// Pages affected by one failing check, worst SEO score first. The site
    /// panel keeps this separate from the aggregate so large sites only load
    /// a small page of URLs and evidence at a time.
    pub fn get_issue_pages(
        &self,
        project_id: &str,
        check_id: &str,
        page: u32,
        page_size: u32,
    ) -> Result<crate::models::SeoIssuePageResult, AppError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let offset = (page - 1) * page_size;
        let total: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM seo_check_issues i
             JOIN crawled_pages p ON p.id = i.page_id AND p.project_id = i.project_id
             WHERE i.project_id = ?1 AND i.check_id = ?2",
            params![project_id, check_id],
            |row| row.get(0),
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.url, p.title, p.seo_score,
                    i.severity, i.message, i.guidance, i.evidence, i.examples_json
             FROM seo_check_issues i
             JOIN crawled_pages p ON p.id = i.page_id AND p.project_id = i.project_id
             WHERE i.project_id = ?1 AND i.check_id = ?2
             ORDER BY p.seo_score IS NULL, p.seo_score ASC, p.url ASC
             LIMIT ?3 OFFSET ?4",
        )?;
        let pages = stmt
            .query_map(params![project_id, check_id, page_size, offset], |row| {
                let examples_json: Option<String> = row.get(8)?;
                let examples = examples_json
                    .and_then(|json| serde_json::from_str(&json).ok())
                    .unwrap_or_default();
                Ok(crate::models::SeoIssuePage {
                    page_id: row.get(0)?,
                    url: row.get(1)?,
                    title: row.get(2)?,
                    seo_score: row.get(3)?,
                    severity: row.get(4)?,
                    message: row.get(5)?,
                    guidance: row.get(6)?,
                    evidence: row.get(7)?,
                    examples,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(crate::models::SeoIssuePageResult {
            pages,
            total,
            page,
            page_size,
        })
    }

    /// Failing-page counts for the given check ids (F2-T03/F2-T04): one
    /// row per id that has at least one failure; ids without failures are
    /// absent (0 failing pages). Only failed checks are stored in
    /// `seo_check_issues`, so absence means "passes everywhere" — never
    /// "never checked" (that is what `has_category_scores` is for).
    pub fn get_failing_check_counts(
        &self,
        project_id: &str,
        check_ids: &[&str],
    ) -> Result<Vec<(String, u32)>, AppError> {
        if check_ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = check_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT check_id, COUNT(*) FROM seo_check_issues
             WHERE project_id = ?1 AND check_id IN ({placeholders})
             GROUP BY check_id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut params_vec: Vec<&dyn rusqlite::types::ToSql> = vec![&project_id];
        for id in check_ids {
            params_vec.push(id);
        }
        let rows: Vec<(String, i64)> = stmt
            .query_map(&params_vec[..], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows.into_iter().map(|(id, n)| (id, n as u32)).collect())
    }

    /// True when the audit stored category scores for any of the given
    /// categories (F2-T03/F2-T04 "No configurado" gate): it tells "the
    /// checks ran" apart from "every check passed" (which leaves no rows
    /// in `seo_check_issues` at all).
    pub fn has_category_scores(
        &self,
        project_id: &str,
        categories: &[&str],
    ) -> Result<bool, AppError> {
        if categories.is_empty() {
            return Ok(false);
        }
        let placeholders = categories.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT COUNT(*) FROM seo_category_scores
             WHERE project_id = ?1 AND category IN ({placeholders})"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut params_vec: Vec<&dyn rusqlite::types::ToSql> = vec![&project_id];
        for cat in categories {
            params_vec.push(cat);
        }
        let count: i64 = stmt.query_row(&params_vec[..], |row| row.get(0))?;
        Ok(count > 0)
    }

    /// Site Health Score (E1.3 / M-06): the share of audited pages with no
    /// error-severity failed check, plus the per-snapshot history. Current
    /// counts come from the normalized `seo_check_issues` table (failed
    /// checks only); history is recomputed from `crawl_snapshot_data`'s
    /// stored `failed_checks_json`, so no new column or migration is needed.
    pub fn get_health_score(&self, project_id: &str) -> Result<HealthScore, AppError> {
        let total_pages: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM crawled_pages
             WHERE project_id = ?1 AND seo_score IS NOT NULL",
            params![project_id],
            |r| r.get(0),
        )?;
        let pages_with_errors: u32 = self.conn.query_row(
            "SELECT COUNT(DISTINCT i.page_id) FROM seo_check_issues i
             JOIN crawled_pages p ON p.id = i.page_id AND p.project_id = i.project_id
             WHERE i.project_id = ?1 AND i.severity = 'error' AND p.seo_score IS NOT NULL",
            params![project_id],
            |r| r.get(0),
        )?;
        let pages_with_issues: u32 = self.conn.query_row(
            "SELECT COUNT(DISTINCT i.page_id) FROM seo_check_issues i
             JOIN crawled_pages p ON p.id = i.page_id AND p.project_id = i.project_id
             WHERE i.project_id = ?1 AND p.seo_score IS NOT NULL",
            params![project_id],
            |r| r.get(0),
        )?;
        let pages_with_warnings_only = pages_with_issues.saturating_sub(pages_with_errors);
        let clean_pages = total_pages.saturating_sub(pages_with_issues);
        // Health is the share of audited pages with no error-severity failure.
        // Warnings/info are surfaced as their own count and must not drag the
        // score to zero on pages that only have minor findings.
        let healthy_pages = total_pages.saturating_sub(pages_with_errors);
        let score = crate::seo::score::health_score(healthy_pages, total_pages);
        let band = score.map(|s| crate::seo::score::health_band(s).to_string());

        // History: one point per snapshot, oldest first, at most the 12 most
        // recent (the default retention). A snapshot page has errors when
        // its stored failed_checks_json contains any "error" value; json_each
        // over NULL yields no rows, so issue-free pages (NULL json) never
        // count as errors.
        let mut snap_stmt = self.conn.prepare(
            "SELECT id, snapshot_time FROM (
                 SELECT id, snapshot_time, rowid AS r FROM crawl_snapshots
                 WHERE project_id = ?1
                 ORDER BY snapshot_time DESC, rowid DESC LIMIT 12
             ) ORDER BY snapshot_time ASC, r ASC",
        )?;
        let snapshots: Vec<(String, String)> = snap_stmt
            .query_map(params![project_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(snap_stmt);
        let mut history = Vec::with_capacity(snapshots.len());
        for (snapshot_id, snapshot_time) in snapshots {
            let (total, with_errors): (u32, u32) = self.conn.query_row(
                "SELECT COUNT(*),
                        COUNT(*) FILTER (WHERE EXISTS (
                            SELECT 1 FROM json_each(failed_checks_json)
                            WHERE value = 'error'))
                 FROM crawl_snapshot_data
                 WHERE snapshot_id = ?1 AND seo_score IS NOT NULL",
                params![snapshot_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let clean = total.saturating_sub(with_errors);
            history.push(HealthPoint {
                snapshot_time,
                score: crate::seo::score::health_score(clean, total),
            });
        }

        Ok(HealthScore {
            score,
            band,
            total_pages,
            clean_pages,
            pages_with_errors,
            pages_with_warnings_only,
            history,
        })
    }

    /// Worst audited pages by SEO score (T29, PDF report): lowest score
    /// first, with the error-severity failed-check count per page. Audited
    /// pages only; unaudited pages (no score yet) are excluded.
    pub fn get_worst_pages(
        &self,
        project_id: &str,
        limit: u32,
    ) -> Result<Vec<WorstPage>, AppError> {
        let mut stmt = self.conn.prepare(
            "SELECT p.url, p.seo_score,
                    (SELECT COUNT(*) FROM seo_check_issues i
                     WHERE i.page_id = p.id AND i.severity = 'error')
             FROM crawled_pages p
             WHERE p.project_id = ?1 AND p.seo_score IS NOT NULL
             ORDER BY p.seo_score ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![project_id, limit], |row| {
                Ok(WorstPage {
                    url: row.get(0)?,
                    score: row.get(1)?,
                    errors: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Groups pages that target the same topic (overlapping top keywords) into
    /// content clusters. Recomputes from scratch for the project: previous
    /// cluster rows are cleared first. Returns the number of clusters found.
    ///
    /// Candidate pairs are only generated between pages that share at least one
    /// keyword (via keyword bucketing), so this avoids an O(n²) scan on large
    /// sites. Pages in the same cluster share at least two keywords with Jaccard
    /// similarity >= 0.6. The canonical URL of each cluster is the page with the
    /// highest SEO score (shortest URL on ties).
    pub fn compute_seo_clusters(&self, project_id: &str) -> Result<u32, AppError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM seo_cluster_members WHERE cluster_id IN (SELECT id FROM seo_clusters WHERE project_id = ?1)", params![project_id])?;
        tx.execute(
            "DELETE FROM seo_clusters WHERE project_id = ?1",
            params![project_id],
        )?;

        let mut stmt = tx.prepare(
            "SELECT id, url, keywords_json, seo_score FROM crawled_pages
             WHERE project_id = ?1 AND keywords_json IS NOT NULL",
        )?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<f64>>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        if rows.len() < 2 {
            tx.commit()?;
            return Ok(0);
        }

        let mut keyword_sets: Vec<Vec<String>> = Vec::with_capacity(rows.len());
        for (_, _, keywords_json, _) in &rows {
            let keywords: Vec<String> =
                serde_json::from_str::<Vec<crate::crawler::parser::Keyword>>(keywords_json)
                    .map(|items| items.into_iter().map(|k| k.keyword).collect())
                    .unwrap_or_default();
            keyword_sets.push(keywords);
        }
        // Sorted + deduplicated: the pair loop and the canonical similarity
        // below both intersect with a two-pointer walk (T13).
        for keywords in keyword_sets.iter_mut() {
            keywords.sort();
            keywords.dedup();
        }

        let n = rows.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(parent: &mut Vec<usize>, x: usize) -> usize {
            if parent[x] != x {
                parent[x] = find(parent, parent[x]);
            }
            parent[x]
        }
        fn union(parent: &mut Vec<usize>, a: usize, b: usize) {
            let ra = find(parent, a);
            let rb = find(parent, b);
            if ra != rb {
                parent[rb] = ra;
            }
        }

        // Keyword -> page indices. Pages sharing a keyword become candidates.
        let mut buckets: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::new();
        for (i, keywords) in keyword_sets.iter().enumerate() {
            for keyword in keywords {
                buckets.entry(keyword.as_str()).or_default().push(i);
            }
        }
        let mut compared: std::collections::HashSet<(usize, usize)> =
            std::collections::HashSet::new();
        for indices in buckets.values() {
            // A keyword shared by more pages is generic noise with no
            // clustering signal; comparing all its pairs is what made this
            // function quadratic (T13: 247 s at 10k worst case).
            if indices.len() > MAX_CLUSTER_BUCKET_PAGES {
                continue;
            }
            for a in 0..indices.len() {
                for b in (a + 1)..indices.len() {
                    let (ia, ib) = (indices[a], indices[b]);
                    let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                    if !compared.insert((lo, hi)) {
                        continue;
                    }
                    let sa = &keyword_sets[ia];
                    let sb = &keyword_sets[ib];
                    // Upper bound on Jaccard: shared <= min(|a|, |b|) and
                    // union >= max(|a|, |b|). Skip pairs that cannot reach 0.6.
                    let (min_len, max_len) = if sa.len() < sb.len() {
                        (sa.len(), sb.len())
                    } else {
                        (sb.len(), sa.len())
                    };
                    if 5 * min_len < 3 * max_len {
                        continue;
                    }
                    // Minimum shared for Jaccard >= 0.6 (shared/(|a|+|b|-shared)
                    // >= 0.6  <=>  shared >= 3*(|a|+|b|)/8), keeping the
                    // shared >= 2 rule. Two-pointer intersection with early
                    // exit: once the remaining keywords cannot reach the
                    // minimum, the pair is settled.
                    let min_shared = (3 * (sa.len() + sb.len())).div_ceil(8).max(2);
                    let (mut i, mut j, mut shared) = (0, 0, 0);
                    let mut reaches = false;
                    while i < sa.len() && j < sb.len() {
                        match sa[i].cmp(&sb[j]) {
                            Ordering::Equal => {
                                shared += 1;
                                i += 1;
                                j += 1;
                                if shared >= min_shared {
                                    reaches = true;
                                    break;
                                }
                            }
                            Ordering::Less => i += 1,
                            Ordering::Greater => j += 1,
                        }
                        if shared + (sa.len() - i).min(sb.len() - j) < min_shared {
                            break;
                        }
                    }
                    if reaches {
                        union(&mut parent, ia, ib);
                    }
                }
            }
        }

        let mut roots: std::collections::HashMap<usize, Vec<usize>> =
            std::collections::HashMap::new();
        for i in 0..n {
            roots.entry(find(&mut parent, i)).or_default().push(i);
        }

        let mut cluster_count = 0u32;
        {
            let mut insert_cluster = tx.prepare(
                "INSERT INTO seo_clusters (project_id, cluster_key, canonical, member_count, similarity)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            let mut insert_member = tx.prepare(
                "INSERT INTO seo_cluster_members (cluster_id, page_id, url)
                 VALUES (?1, ?2, ?3)",
            )?;
            for members in roots.values() {
                if members.len() < 2 {
                    continue;
                }
                cluster_count += 1;
                // Canonical: highest seo_score, shortest URL on ties.
                let canonical_idx = *members
                    .iter()
                    .max_by(|&&a, &&b| {
                        let score_a = rows[a].3.unwrap_or(0.0);
                        let score_b = rows[b].3.unwrap_or(0.0);
                        score_a
                            .partial_cmp(&score_b)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| rows[b].1.len().cmp(&rows[a].1.len()))
                    })
                    .expect("non-empty cluster");
                let cluster_key = format!("k{}", cluster_count);
                // Average keyword-overlap (Jaccard) of each member vs canonical.
                let canonical_keywords = &keyword_sets[canonical_idx];
                let avg_sim: f64 = {
                    let mut sum = 0.0;
                    for &i in members {
                        let shared = count_shared_sorted(&keyword_sets[i], canonical_keywords);
                        let union_size = keyword_sets[i].len() + canonical_keywords.len() - shared;
                        if union_size > 0 {
                            sum += shared as f64 / union_size as f64;
                        }
                    }
                    sum / members.len() as f64
                };
                insert_cluster.execute(params![
                    project_id,
                    cluster_key,
                    rows[canonical_idx].1,
                    members.len() as i64,
                    avg_sim,
                ])?;
                let cluster_id: i64 = tx.last_insert_rowid();
                for &i in members {
                    insert_member.execute(params![cluster_id, rows[i].0, rows[i].1])?;
                }
            }
        }

        tx.commit()?;
        info!(
            "Computed {} SEO clusters for project {}",
            cluster_count, project_id
        );
        Ok(cluster_count)
    }
}
