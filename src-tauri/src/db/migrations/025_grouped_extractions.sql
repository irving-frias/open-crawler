-- Extraction v2: text/attribute rules keep every match in document order.
-- Count remains numeric. Wrap legacy scalar values; legacy null becomes an
-- empty array. json_each walks the outer object only, so nested JSON is left
-- untouched and readers remain compatible with old transfer packages.
UPDATE crawled_pages
SET custom_extractions_json = (
    SELECT json_group_object(
        entry.key,
        CASE
            WHEN entry.type IN ('array', 'object', 'true', 'false', 'integer', 'real') THEN entry.value
            WHEN entry.type = 'null' THEN json('[]')
            ELSE json_array(entry.value)
        END
    )
    FROM json_each(crawled_pages.custom_extractions_json) AS entry
)
WHERE custom_extractions_json IS NOT NULL
  AND json_valid(custom_extractions_json)
  AND json_type(custom_extractions_json) = 'object';

ALTER TABLE crawled_pages ADD COLUMN extraction_html_truncated INTEGER NOT NULL DEFAULT 0;
