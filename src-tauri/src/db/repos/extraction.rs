//! Per-project custom extraction rules (`custom_extractions`, migration 020)
//! and the batch write of the values computed for each page.

use rusqlite::params;
use serde::Serialize;

use crate::crawler::extraction::{validate, CustomExtraction, ExtractionMode, SelectorType};
use crate::error::AppError;

use super::{read_html_body_root, spool_root, store_html_body, CrawlRepo};

#[derive(Debug, Clone)]
pub struct StoredExtractionPage {
    pub page_id: String,
    pub project_id: String,
    pub url: String,
    pub html: Option<String>,
    pub values_json: Option<String>,
    pub html_truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractionPageResult {
    pub page_id: String,
    pub url: String,
    pub title: Option<String>,
    pub status_code: Option<u16>,
    pub value: serde_json::Value,
    pub total: u64,
    pub values_truncated: bool,
    pub html_truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractionResultsPage {
    pub rule: Option<CustomExtraction>,
    pub items: Vec<ExtractionPageResult>,
    pub total: u32,
    pub total_matches: u64,
    pub page: u32,
    pub page_size: u32,
}

impl<'a> CrawlRepo<'a> {
    /// The project's rules in display order (`position`, then name).
    pub fn get_custom_extractions(
        &self,
        project_id: &str,
    ) -> Result<Vec<CustomExtraction>, AppError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, selector_type, selector, mode, attribute, position
             FROM custom_extractions WHERE project_id = ?1
             ORDER BY position ASC, name ASC",
        )?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                let selector_type: String = row.get(2)?;
                let mode: String = row.get(4)?;
                Ok(CustomExtraction {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    selector_type: SelectorType::from_name(&selector_type)
                        .unwrap_or(SelectorType::Css),
                    selector: row.get(3)?,
                    mode: ExtractionMode::from_name(&mode).unwrap_or(ExtractionMode::Text),
                    attribute: row.get(5)?,
                    position: row.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Replaces the project's rules with the given list, in one transaction.
    /// Every rule is validated first, so a bad selector never wipes the
    /// stored rules. Rules without an id get a fresh one; `position` follows
    /// the list order. Returns the stored rules.
    pub fn save_custom_extractions(
        &self,
        project_id: &str,
        rules: &[CustomExtraction],
    ) -> Result<Vec<CustomExtraction>, AppError> {
        for rule in rules {
            validate(rule).map_err(AppError::InvalidConfig)?;
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM custom_extractions WHERE project_id = ?1",
            params![project_id],
        )?;
        let mut stored = Vec::with_capacity(rules.len());
        for (position, rule) in rules.iter().enumerate() {
            let id = if rule.id.trim().is_empty() {
                uuid::Uuid::new_v4().to_string()
            } else {
                rule.id.clone()
            };
            tx.execute(
                "INSERT INTO custom_extractions
                 (id, project_id, name, selector_type, selector, mode, attribute, position)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    project_id,
                    rule.name,
                    rule.selector_type.as_str(),
                    rule.selector,
                    rule.mode.as_str(),
                    rule.attribute,
                    position as i64,
                ],
            )?;
            stored.push(CustomExtraction {
                id,
                position: position as i64,
                ..rule.clone()
            });
        }
        tx.commit()?;
        Ok(stored)
    }

    /// Writes computed extraction values (`{name: value}` JSON, or `None`)
    /// for a batch of pages, in a single transaction. Used by the re-audit
    /// and the on-demand recompute; the crawl path persists the values with
    /// the page row itself.
    pub fn update_custom_extractions_batch(
        &self,
        rows: &[(String, Option<String>)],
    ) -> Result<(), AppError> {
        if rows.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt =
                tx.prepare("UPDATE crawled_pages SET custom_extractions_json = ?2 WHERE id = ?1")?;
            for (page_id, json) in rows {
                stmt.execute(params![page_id, json])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_page_for_extraction(
        &self,
        page_id: &str,
    ) -> Result<Option<StoredExtractionPage>, AppError> {
        let spool = spool_root(self.conn);
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, url, html_body, extraction_html_truncated, custom_extractions_json
             FROM crawled_pages WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![page_id], |row| {
            let stored: Option<String> = row.get(3)?;
            Ok(StoredExtractionPage {
                page_id: row.get(0)?,
                project_id: row.get(1)?,
                url: row.get(2)?,
                html: read_html_body_root(spool.as_deref(), &stored),
                html_truncated: row.get::<_, i64>(4)? != 0,
                values_json: row.get(5)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }

    /// Keyset-paginated HTML reads keep recompute memory bounded on large
    /// projects. HTML is decompressed one batch at a time, never project-wide.
    pub fn list_extraction_pages(
        &self,
        project_id: &str,
        after_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<StoredExtractionPage>, AppError> {
        let spool = spool_root(self.conn);
        let after = after_id.unwrap_or("");
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, url, html_body, extraction_html_truncated, custom_extractions_json
             FROM crawled_pages WHERE project_id = ?1 AND id > ?2
             ORDER BY id LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![project_id, after, limit], |row| {
                let stored: Option<String> = row.get(3)?;
                Ok(StoredExtractionPage {
                    page_id: row.get(0)?,
                    project_id: row.get(1)?,
                    url: row.get(2)?,
                    html: read_html_body_root(spool.as_deref(), &stored),
                    html_truncated: row.get::<_, i64>(4)? != 0,
                    values_json: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn count_extraction_pages(&self, project_id: &str) -> Result<u32, AppError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM crawled_pages WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?)
    }

    /// Applying a result is explicit. Supplying downloaded HTML also replaces
    /// the local copy so a later recompute sees the same complete document.
    pub fn apply_page_extraction(
        &self,
        page: &StoredExtractionPage,
        json: &str,
        downloaded_html: Option<&str>,
    ) -> Result<(), AppError> {
        let stored_html = downloaded_html.map(|html| {
            store_html_body(
                self.conn,
                &page.project_id,
                &page.page_id,
                &Some(html.to_owned()),
            )
        });
        let tx = self.conn.unchecked_transaction()?;
        if let Some(stored) = stored_html {
            tx.execute(
                "UPDATE crawled_pages SET custom_extractions_json = ?2,
                 html_body = ?3, extraction_html_truncated = 0 WHERE id = ?1",
                params![page.page_id, json, stored],
            )?;
        } else {
            tx.execute(
                "UPDATE crawled_pages SET custom_extractions_json = ?2 WHERE id = ?1",
                params![page.page_id, json],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Pages grouped under one rule. Text/attribute values remain arrays;
    /// legacy scalar values are normalized while reading transfer packages.
    pub fn get_extraction_results(
        &self,
        project_id: &str,
        rule_id: &str,
        search: Option<&str>,
        include_empty: bool,
        page: u32,
        page_size: u32,
    ) -> Result<ExtractionResultsPage, AppError> {
        let page_size = page_size.clamp(1, 200);
        let page = page.max(1);
        let rule = self
            .get_custom_extractions(project_id)?
            .into_iter()
            .find(|rule| rule.id == rule_id);
        let Some(rule) = rule else {
            return Ok(ExtractionResultsPage {
                rule: None,
                items: Vec::new(),
                total: 0,
                total_matches: 0,
                page,
                page_size,
            });
        };

        let search = search.unwrap_or("").trim();
        let escaped = search
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let search_sql = if search.is_empty() {
            ""
        } else {
            " AND (p.url LIKE ?3 ESCAPE '\\' OR EXISTS (
                 SELECT 1 FROM json_each(p.custom_extractions_json) s
                 WHERE s.key = r.name AND CAST(s.value AS TEXT) LIKE ?3 ESCAPE '\\'))"
        };
        let empty_sql = if include_empty {
            ""
        } else {
            " AND EXISTS (SELECT 1 FROM json_each(p.custom_extractions_json) m
                 WHERE m.key = r.name AND ((r.mode = 'count' AND CAST(m.value AS REAL) > 0)
                 OR (r.mode != 'count' AND ((m.type = 'array' AND json_array_length(m.value) > 0)
                 OR (m.type NOT IN ('array', 'null') AND CAST(m.value AS TEXT) != '')))))"
        };
        let base = format!(
            "FROM crawled_pages p JOIN custom_extractions r ON r.project_id = p.project_id
             WHERE p.project_id = ?1 AND r.id = ?2
             AND (p.custom_extractions_json IS NULL OR json_valid(p.custom_extractions_json))
             {search_sql} {empty_sql}"
        );
        let mut total_stmt = self.conn.prepare(&format!("SELECT COUNT(*) {base}"))?;
        let total: u32 = if search.is_empty() {
            total_stmt.query_row(params![project_id, rule_id], |row| row.get(0))?
        } else {
            total_stmt.query_row(params![project_id, rule_id, pattern], |row| row.get(0))?
        };
        let values_base = base.replacen(
            "FROM crawled_pages p JOIN custom_extractions r ON r.project_id = p.project_id",
            "FROM crawled_pages p JOIN custom_extractions r ON r.project_id = p.project_id
             LEFT JOIN json_each(p.custom_extractions_json) e ON e.key = r.name",
            1,
        );
        let mut matches_stmt = self.conn.prepare(&format!(
            "SELECT COALESCE(SUM(CASE WHEN r.mode = 'count' THEN CAST(e.value AS REAL)
                 WHEN e.type = 'array' THEN json_array_length(e.value)
                 WHEN e.type = 'null' THEN 0 ELSE 1 END), 0) {values_base}"
        ))?;
        let total_matches: i64 = if search.is_empty() {
            matches_stmt.query_row(params![project_id, rule_id], |row| row.get(0))?
        } else {
            matches_stmt.query_row(params![project_id, rule_id, pattern], |row| row.get(0))?
        };
        let total_matches = total_matches.max(0) as u64;
        let offset = (page - 1).saturating_mul(page_size);
        let limit_param = if search.is_empty() { 3 } else { 4 };
        let offset_param = limit_param + 1;
        let query = format!(
            "SELECT p.id, p.url, p.title, p.status_code, p.extraction_html_truncated,
             COALESCE((SELECT
                 CASE WHEN e.type = 'array' AND json_array_length(e.value) > 100
                     THEN (SELECT json_group_array(value) FROM (
                           SELECT item.value AS value FROM json_each(e.value) item LIMIT 100))
                     WHEN e.type IN ('array', 'object') THEN e.value
                     ELSE json_quote(e.value) END
                 FROM json_each(p.custom_extractions_json) e
                 WHERE e.key = r.name LIMIT 1), 'null'),
             COALESCE((SELECT CASE WHEN r.mode = 'count' THEN CAST(e.value AS INTEGER)
                 WHEN e.type = 'array' THEN json_array_length(e.value)
                 WHEN e.type = 'null' THEN 0 ELSE 1 END
                 FROM json_each(p.custom_extractions_json) e
                 WHERE e.key = r.name LIMIT 1), 0)
             {base} ORDER BY p.url LIMIT ?{limit_param} OFFSET ?{offset_param}"
        );
        let mut stmt = self.conn.prepare(&query)?;
        let map_row = |row: &rusqlite::Row<'_>| {
            let raw: String = row.get(5)?;
            let value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
            let total = row.get::<_, i64>(6)?.max(0) as u64;
            let values_truncated =
                matches!(&value, serde_json::Value::Array(values) if (values.len() as u64) < total);
            Ok(ExtractionPageResult {
                page_id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                status_code: row.get(3)?,
                html_truncated: row.get::<_, i64>(4)? != 0,
                value,
                total,
                values_truncated,
            })
        };
        let items = if search.is_empty() {
            stmt.query_map(params![project_id, rule_id, page_size, offset], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map(
                params![project_id, rule_id, pattern, page_size, offset],
                map_row,
            )?
            .collect::<Result<Vec<_>, _>>()?
        };
        Ok(ExtractionResultsPage {
            rule: Some(rule),
            items,
            total,
            total_matches,
            page,
            page_size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repos::CrawlRepo;
    use crate::db::schema::run_migrations;
    use rusqlite::Connection;

    fn test_repo() -> CrawlRepo<'static> {
        let conn = Box::leak(Box::new(Connection::open_in_memory().unwrap()));
        run_migrations(conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at)
             VALUES ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
        CrawlRepo::new(conn, None)
    }

    fn css_rule(name: &str, selector: &str) -> CustomExtraction {
        CustomExtraction {
            id: String::new(),
            name: name.into(),
            selector_type: SelectorType::Css,
            selector: selector.into(),
            mode: ExtractionMode::Text,
            attribute: None,
            position: 0,
        }
    }

    #[test]
    fn save_and_get_round_trip_in_order() {
        let repo = test_repo();
        let stored = repo
            .save_custom_extractions(
                "p1",
                &[css_rule("price", ".price"), css_rule("title", "h1")],
            )
            .unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].name, "price");
        assert_eq!(stored[0].position, 0);
        assert_eq!(stored[1].name, "title");
        assert!(!stored[0].id.is_empty());

        let back = repo.get_custom_extractions("p1").unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].name, "price");
        assert_eq!(back[1].selector, "h1");

        // Saving again replaces the whole list.
        repo.save_custom_extractions("p1", &[css_rule("only", "h2")])
            .unwrap();
        let back = repo.get_custom_extractions("p1").unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "only");
    }

    #[test]
    fn save_rejects_invalid_rule_without_wiping() {
        let repo = test_repo();
        repo.save_custom_extractions("p1", &[css_rule("ok", "h1")])
            .unwrap();
        let bad = css_rule("bad", "div >>");
        let err = repo.save_custom_extractions("p1", &[bad]).unwrap_err();
        assert!(matches!(err, AppError::InvalidConfig(_)));
        // The stored rules survive the failed save.
        assert_eq!(repo.get_custom_extractions("p1").unwrap().len(), 1);
    }

    #[test]
    fn batch_update_writes_page_values() {
        let repo = test_repo();
        repo.conn
            .execute_batch(
                "INSERT INTO crawled_pages (id, config_id, project_id, url, crawl_timestamp)
                 VALUES ('pg1', 'cfg', 'p1', 'https://x.com/a', datetime('now')),
                        ('pg2', 'cfg', 'p1', 'https://x.com/b', datetime('now'));",
            )
            .unwrap();
        repo.update_custom_extractions_batch(&[
            ("pg1".to_string(), Some(r#"{"price":"$9.99"}"#.to_string())),
            ("pg2".to_string(), None),
        ])
        .unwrap();
        let json: Option<String> = repo
            .conn
            .query_row(
                "SELECT custom_extractions_json FROM crawled_pages WHERE id = 'pg1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(json.as_deref(), Some(r#"{"price":"$9.99"}"#));
    }

    #[test]
    fn grouped_results_are_paginated_searchable_and_legacy_compatible() {
        let repo = test_repo();
        let rule = repo
            .save_custom_extractions("p1", &[css_rule("price", ".price")])
            .unwrap()
            .remove(0);
        repo.conn.execute_batch(
            "INSERT INTO crawled_pages (id, config_id, project_id, url, title, custom_extractions_json, crawl_timestamp)
             VALUES ('pg1', 'cfg', 'p1', 'https://x.com/a', 'A', '{\"price\":[\"9.99\",\"19.99\"]}', datetime('now')),
                    ('pg2', 'cfg', 'p1', 'https://x.com/b', 'B', '{\"price\":\"7.99\"}', datetime('now')),
                    ('pg3', 'cfg', 'p1', 'https://x.com/c', 'C', '{\"price\":[]}', datetime('now'));
             UPDATE crawled_pages SET extraction_html_truncated = 1 WHERE id = 'pg1';",
        ).unwrap();
        let first = repo
            .get_extraction_results("p1", &rule.id, None, true, 1, 2)
            .unwrap();
        assert_eq!(first.total, 3);
        assert_eq!(first.total_matches, 3);
        assert_eq!(first.items.len(), 2);
        assert_eq!(first.items[0].value, serde_json::json!(["9.99", "19.99"]));
        assert_eq!(first.items[0].total, 2);
        assert!(first.items[0].html_truncated);
        assert_eq!(first.items[1].value, serde_json::json!("7.99"));

        let second = repo
            .get_extraction_results("p1", &rule.id, None, true, 2, 2)
            .unwrap();
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].total, 0);
        let nonempty = repo
            .get_extraction_results("p1", &rule.id, None, false, 1, 20)
            .unwrap();
        assert_eq!(nonempty.total, 2);
        let found = repo
            .get_extraction_results("p1", &rule.id, Some("19.99"), true, 1, 20)
            .unwrap();
        assert_eq!(found.total, 1);
        assert_eq!(found.items[0].page_id, "pg1");

        // SQL wildcards in the search box are literals, not user-supplied patterns.
        repo.conn.execute(
            "UPDATE crawled_pages SET custom_extractions_json = '{\"price\":[\"100%_\\\\off\"]}' WHERE id = 'pg2'",
            [],
        ).unwrap();
        for literal in ["100%", "%_", "\\off"] {
            let found = repo
                .get_extraction_results("p1", &rule.id, Some(literal), true, 1, 20)
                .unwrap();
            assert_eq!(found.total, 1, "literal search: {literal}");
            assert_eq!(found.items[0].page_id, "pg2");
        }
        assert_eq!(
            repo.get_extraction_results("p1", &rule.id, Some("%"), true, 1, 20)
                .unwrap()
                .total,
            1
        );
    }

    #[test]
    fn grouped_results_limit_only_the_initial_value_preview() {
        let repo = test_repo();
        let rule = repo
            .save_custom_extractions("p1", &[css_rule("price", ".price")])
            .unwrap()
            .remove(0);
        let values = serde_json::Value::Array(
            (0..150)
                .map(|n| serde_json::Value::String(n.to_string()))
                .collect(),
        );
        repo.conn.execute(
            "INSERT INTO crawled_pages (id, config_id, project_id, url, custom_extractions_json, crawl_timestamp)
             VALUES ('pg1', 'cfg', 'p1', 'https://x.com/a', ?1, datetime('now'))",
            params![serde_json::json!({"price": values}).to_string()],
        ).unwrap();
        let result = repo
            .get_extraction_results("p1", &rule.id, None, true, 1, 50)
            .unwrap();
        assert_eq!(result.total_matches, 150);
        assert_eq!(result.items[0].total, 150);
        assert_eq!(result.items[0].value.as_array().unwrap().len(), 100);
        assert!(result.items[0].values_truncated);
    }

    #[test]
    fn extraction_html_batches_are_bounded_and_ordered() {
        let repo = test_repo();
        repo.conn.execute_batch(
            "INSERT INTO crawled_pages (id, config_id, project_id, url, html_body, crawl_timestamp)
             VALUES ('a', 'cfg', 'p1', 'https://x.com/a', '<h1>A</h1>', datetime('now')),
                    ('b', 'cfg', 'p1', 'https://x.com/b', '<h1>B</h1>', datetime('now')),
                    ('c', 'cfg', 'p1', 'https://x.com/c', NULL, datetime('now'));",
        ).unwrap();
        let first = repo.list_extraction_pages("p1", None, 2).unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].html.as_deref(), Some("<h1>A</h1>"));
        let second = repo
            .list_extraction_pages("p1", Some(&first[1].page_id), 2)
            .unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].html, None);
    }
}
