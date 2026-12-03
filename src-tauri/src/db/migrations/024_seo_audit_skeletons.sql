-- S2: compact check skeletons for new audit rows. The full audit JSON
-- (`seo_audit_json`, ~30 KB/page) is no longer stored for new rows:
-- failed checks already live in `seo_check_issues`, categories in
-- `seo_category_scores`, the score in `seo_score`, and priority fixes are
-- derived from the failed checks. `seo_audit_skeletons` keeps one compact
-- skeleton per check `[{"i","c","s","w","p"}]` (~5 KB/page); readers
-- reconstruct the full `SeoAuditResult` from these tables (dual-read:
-- legacy rows keep their JSON and are read as before).
ALTER TABLE crawled_pages ADD COLUMN seo_audit_skeletons TEXT;
