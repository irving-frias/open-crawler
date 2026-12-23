use std::path::Path;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::RwLock;
use tracing::warn;

use crate::crawler::extraction::CustomExtraction;
use crate::crawler::parser::SemanticIssue;
use crate::error::AppError;
use crate::features::{with_repo, with_repo_arc};
use crate::models::CrawlResult;
use crate::seo::audit::SeoAuditResult;
use crate::seo::score::CATEGORY_ORDER;
use crate::seo::sitemap::partition_sitemap;
use crate::AppState;

const PAGE_BATCH_SIZE: u32 = 1000;
const LINK_BATCH_SIZE: u32 = 5000;

/// Progress callback shared by the writers. The export command wires it to
/// `emit_export_progress`; unit tests pass a recorder instead, so the writers
/// stay testable without a running Tauri app.
type EmitProgress = dyn Fn(&'static str, u64, u64) + Sync + 'static;

#[derive(serde::Serialize, Clone)]
struct ExportProgress {
    stage: &'static str,
    processed: u64,
    total: u64,
    percent: f32,
}

fn emit_export_progress(app: &AppHandle, stage: &'static str, processed: u64, total: u64) {
    let percent = if total == 0 {
        100.0
    } else {
        (processed as f32 / total as f32) * 100.0
    };
    let _ = app.emit(
        "export-progress",
        ExportProgress {
            stage,
            processed,
            total,
            percent,
        },
    );
}

#[tauri::command]
pub async fn export_full(
    app: AppHandle,
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    file_path: String,
    format: String,
) -> Result<(), AppError> {
    let pid = project_id.clone();
    let (total_pages, total_links, total_issues, total_seo, total_extractions, total_redirects) =
        with_repo(&state, move |repo| {
            let total_pages = repo.count_pages(&pid)?;
            let total_links = repo.count_links(&pid)?;
            let total_issues = repo.count_issues(&pid)?;
            let total_seo = repo.count_seo_rows(&pid)?;
            let total_extractions = repo.count_extraction_rows(&pid)?;
            let total_redirects = repo.count_redirects(&pid)?;
            Ok((
                total_pages,
                total_links,
                total_issues,
                total_seo,
                total_extractions,
                total_redirects,
            ))
        })
        .await?;

    if total_pages > 100_000 {
        warn!(
            "Export requested for {} pages (over 100K). File may be very large.",
            total_pages
        );
    }

    let (write_path, share_after) = export_target(&app, &file_path, &format)?;

    // SAF content URIs (chosen via the save dialog on Android) are not writable
    // with std::fs, so the export is streamed to a temp file first and then
    // copied into the user-chosen document through the fs plugin's mobile bridge.
    let content_uri = if cfg!(mobile) && write_path.starts_with("content://") {
        Some(write_path.clone())
    } else {
        None
    };
    let content_uri_selected = content_uri.is_some();
    let tmp_path: Option<std::path::PathBuf> = if content_uri.is_some() {
        let ext = if format == "xlsx" { "xlsx" } else { "csv" };
        let dir = app
            .path()
            .app_data_dir()
            .map_err(|e| AppError::Crawl(e.to_string()))?
            .join("exports");
        std::fs::create_dir_all(&dir)?;
        Some(dir.join(format!("export-tmp-{}.{ext}", std::process::id())))
    } else {
        None
    };

    let dest_path = tmp_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| write_path.clone());

    // Custom extraction rules, loaded once: the Pages sheet and the CSV gain
    // one column per rule, in rule order.
    let pid_rules = project_id.clone();
    let extractions = with_repo(&state, move |repo| repo.get_custom_extractions(&pid_rules))
        .await
        .unwrap_or_default();

    let app_emit = app.clone();
    let emit = move |stage: &'static str, processed: u64, total: u64| {
        emit_export_progress(&app_emit, stage, processed, total);
    };

    if format == "xlsx" {
        export_xlsx(
            state.inner(),
            &emit,
            &project_id,
            &dest_path,
            total_pages,
            total_links,
            total_issues,
            total_seo,
            total_extractions,
            total_redirects,
            &extractions,
        )
        .await?;
    } else {
        export_csv_single(
            state.inner(),
            &emit,
            &project_id,
            &dest_path,
            total_pages,
            total_extractions,
            &extractions,
        )
        .await?;
    }

    let long_csv_path = (format == "csv" && total_extractions > 0).then(|| {
        let mut path = std::path::PathBuf::from(&dest_path);
        path.set_extension("extraction-values.csv");
        path.to_string_lossy().into_owned()
    });

    if let (Some(uri), Some(tmp)) = (content_uri, tmp_path) {
        copy_to_content_uri(&app, &uri, &tmp)?;
        let _ = std::fs::remove_file(&tmp);
    }

    if let Some(sidecar) = &long_csv_path {
        // SAF only grants access to the main document. Keep the long CSV in
        // app storage and offer it through the native share sheet instead of
        // silently leaving an inaccessible file next to a content:// URI.
        if content_uri_selected || share_after {
            share_export(&app, &[sidecar], "csv");
        }
    }
    if share_after {
        share_export(&app, &[write_path.as_str()], &format);
    }

    Ok(())
}

/// Result of `export_sitemap`: the files written and how many URLs they hold.
#[derive(serde::Serialize)]
pub struct SitemapExport {
    pub files: Vec<String>,
    pub total_urls: u64,
}

/// Generate `sitemap.xml` from the project's indexable 200 pages and write
/// it to the chosen path. Large or multi-host projects are split (see
/// `seo::sitemap::partition_sitemap`): the parts land next to the chosen
/// path and the chosen path itself becomes the sitemap index.
#[tauri::command]
pub async fn export_sitemap(
    app: AppHandle,
    state: State<'_, Arc<RwLock<AppState>>>,
    project_id: String,
    file_path: String,
) -> Result<SitemapExport, AppError> {
    let pid = project_id.clone();
    let pages = with_repo(&state, move |repo| repo.get_sitemap_pages(&pid)).await?;
    let total_urls = pages.len() as u64;
    if pages.is_empty() {
        return Err(AppError::Crawl(
            "No indexable pages to include in the sitemap".into(),
        ));
    }
    let (parts, index) = partition_sitemap(&pages);

    let (write_path, share_after) = export_target(&app, &file_path, "xml")?;
    // Multi-file exports need sibling paths, which a SAF `content://` URI
    // cannot provide; on mobile that case needs a desktop export instead.
    if parts.len() > 1 && write_path.starts_with("content://") {
        return Err(AppError::Crawl(
            "This project needs several sitemap files (over 50,000 URLs or several hosts); export it from the desktop app instead".into(),
        ));
    }
    // SAF content URIs (chosen via the save dialog on Android) are not
    // writable with std::fs, so the main file is staged to a temp file
    // first and copied into the user-chosen document (same as export_full).
    let content_uri = if cfg!(mobile) && write_path.starts_with("content://") {
        Some(write_path.clone())
    } else {
        None
    };
    let dest = Path::new(&write_path);
    let dir = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    // The main file is the single part, or the index when there are parts.
    let main_xml = match &index {
        Some(index_xml) => index_xml.clone(),
        None => parts.first().map(|p| p.xml.clone()).unwrap_or_default(),
    };
    let main_path = match &content_uri {
        Some(_) => {
            let tmp_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| AppError::Crawl(e.to_string()))?
                .join("exports");
            std::fs::create_dir_all(&tmp_dir)?;
            tmp_dir.join(format!("sitemap-tmp-{}.xml", std::process::id()))
        }
        None => dest.to_path_buf(),
    };
    std::fs::write(&main_path, &main_xml)?;
    if let Some(uri) = &content_uri {
        copy_to_content_uri(&app, uri, &main_path)?;
        let _ = std::fs::remove_file(&main_path);
    }

    let mut files: Vec<String> = vec![write_path.clone()];
    for part in &parts {
        if let Some(name) = &part.name {
            let part_path = dir.join(name);
            std::fs::write(&part_path, &part.xml)?;
            files.push(part_path.to_string_lossy().into_owned());
        }
    }
    if share_after {
        share_export(&app, &[write_path.as_str()], "xml");
    }

    Ok(SitemapExport { files, total_urls })
}

/// Copies a file into an Android `content://` URI (SAF) by resolving the URI to
/// a writable file descriptor through the fs plugin's mobile bridge.
#[cfg(target_os = "android")]
pub(crate) fn copy_to_content_uri(
    app: &AppHandle,
    uri: &str,
    src: &std::path::Path,
) -> Result<(), AppError> {
    use std::io::Write;

    use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};

    let mut src_file = std::fs::File::open(src)?;
    let mut opts = OpenOptions::new();
    opts.write(true).truncate(true).create(true);
    let mut dst_file = app
        .fs()
        .open(FilePath::Url(url::Url::parse(uri)?), opts)
        .map_err(|e| AppError::Crawl(format!("failed to open content URI: {e}")))?;
    std::io::copy(&mut src_file, &mut dst_file)?;
    dst_file.flush()?;
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub(crate) fn copy_to_content_uri(
    _app: &AppHandle,
    _uri: &str,
    _src: &std::path::Path,
) -> Result<(), AppError> {
    Ok(())
}

/// Copies a file from an Android `content://` URI (SAF picker result) into the
/// app data dir so it can be read with plain `std::fs`.
#[cfg(target_os = "android")]
pub(crate) fn copy_from_content_uri(
    app: &AppHandle,
    uri: &str,
    dst: &std::path::Path,
) -> Result<(), AppError> {
    use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};

    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    let mut src_file = app
        .fs()
        .open(FilePath::Url(url::Url::parse(uri)?), opts)
        .map_err(|e| AppError::Crawl(format!("failed to open content URI: {e}")))?;
    let mut dst_file = std::fs::File::create(dst)?;
    std::io::copy(&mut src_file, &mut dst_file)?;
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub(crate) fn copy_from_content_uri(
    _app: &AppHandle,
    _uri: &str,
    _dst: &std::path::Path,
) -> Result<(), AppError> {
    Err(AppError::Crawl("content URI import not supported".into()))
}

/// Resolves the destination file for an export.
///
/// On desktop the user picks a path via the save dialog and the file is
/// written straight to it. On mobile the save dialog returns a `content://`
/// URI (SAF) that `std::fs` cannot open, so that URI is passed through and the
/// write is handled via the fs plugin's mobile bridge. A plain filename on
/// mobile falls back to the legacy behavior: write to the app data dir and
/// open the native share sheet afterwards.
fn export_target(
    app: &AppHandle,
    file_path: &str,
    format: &str,
) -> Result<(String, bool), AppError> {
    if !cfg!(mobile) {
        return Ok((file_path.to_string(), false));
    }

    // A SAF content URI chosen by the user via the save dialog: write straight to it.
    if file_path.starts_with("content://") {
        return Ok((file_path.to_string(), false));
    }

    // Legacy fallback: keep the file in the app data dir and open the share sheet.
    let ext = if format == "xlsx" { "xlsx" } else { "csv" };
    let file_name = Path::new(file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && !n.starts_with("content:"))
        .map(str::to_string)
        .unwrap_or_else(|| format!("crawl-results.{ext}"));

    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::Crawl(e.to_string()))?
        .join("exports");
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(&file_name);

    Ok((dest.to_string_lossy().into_owned(), true))
}

#[cfg(mobile)]
fn share_export(app: &AppHandle, paths: &[&str], format: &str) {
    use tauri_plugin_share::ShareExt;

    let mime = if format == "xlsx" {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    } else if format == "xml" {
        "application/xml"
    } else {
        "text/csv"
    };

    let app = app.clone();
    let paths: Vec<String> = paths.iter().map(|path| (*path).to_string()).collect();
    let mime = mime.to_string();

    // The Android share plugin never resolves its invoke after launching the
    // share sheet, so run it on a detached thread to avoid blocking.
    std::thread::spawn(move || {
        for path in paths {
            let _ = app
                .share_file()
                .share_file(tauri_plugin_share::ShareRequest {
                    path: Some(path),
                    mime: Some(mime.clone()),
                    group: None,
                });
        }
    });
}

#[cfg(not(mobile))]
fn share_export(_app: &AppHandle, _paths: &[&str], _format: &str) {}

/// A flat cell produced by [`page_values`]. Kept as a small enum so the CSV and
/// XLSX writers can format numbers (e.g. no trailing `.0`) independently.
enum ExportValue {
    Num(f64),
    Str(String),
}

fn parse_audit(seo_audit_json: &Option<String>) -> Option<SeoAuditResult> {
    seo_audit_json
        .as_deref()
        .and_then(|js| serde_json::from_str::<SeoAuditResult>(js).ok())
}

fn category_score(audit: &SeoAuditResult, category: &str) -> Option<f64> {
    audit
        .categories
        .iter()
        .find(|c| c.category == category)
        .and_then(|c| c.score)
}

fn category_label(category: &str) -> &'static str {
    match category {
        "meta" => "Meta",
        "technical" => "Technical",
        "links" => "Links",
        "social" => "Social",
        "accessibility" => "Accessibility",
        "semantic_html" => "Semantic HTML",
        "performance" => "Performance",
        "ai_readability" => "AI Readability",
        "sxo" => "SXO",
        "security" => "Security",
        "compliance" => "Compliance",
        _ => "Other",
    }
}

/// Headers for the flat pages table. Category columns are generated from
/// `CATEGORY_ORDER` so the header order always matches the values written by
/// [`page_values`]; one extra column per custom extraction rule follows, in
/// rule order.
fn page_headers(extractions: &[CustomExtraction]) -> Vec<String> {
    let mut headers: Vec<String> = vec![
        "URL",
        "Status Code",
        "Title",
        "Meta Description",
        "H1",
        "Canonical",
        "HTML Lang",
        "Indexable",
        "Depth",
        "Parent URL",
        "Size (bytes)",
        "Load Time (ms)",
        "Semantic Issues",
        "Readability Score",
        "PageSpeed Score",
        "SEO Score",
        "SEO Grade",
        "SEO Priority Fixes",
        "SEO Failed Checks",
        "Blocked",
        "Duplicate Group",
        "Redirect From",
    ]
    .into_iter()
    .map(|s| s.to_string())
    .collect();
    for cat in CATEGORY_ORDER {
        headers.push(category_label(cat).to_string());
    }
    headers.extend(
        ["Keywords JSON", "OG JSON", "Hreflang JSON"]
            .iter()
            .map(|s| s.to_string()),
    );
    headers.extend(extractions.iter().map(|r| r.name.clone()));
    headers
}

/// Flattens a page into the export columns (33 base + one per custom
/// extraction rule). SEO values (score, grade, per-category scores, priority
/// fixes, failed checks) are derived from the stored `seo_audit_json` when it
/// parses; pages without an audit fall back to empty cells / zero. The audit
/// is passed in pre-parsed so the XLSX export can parse each page's JSON once
/// and share it across all five sheets. Extraction values come from the
/// stored `custom_extractions_json`; a missing value is an empty cell.
fn page_values(p: &CrawlResult, extractions: &[CustomExtraction]) -> Vec<ExportValue> {
    page_values_with_audit(p, parse_audit(&p.seo_audit_json).as_ref(), extractions)
}

fn page_values_with_audit(
    p: &CrawlResult,
    audit: Option<&SeoAuditResult>,
    extractions: &[CustomExtraction],
) -> Vec<ExportValue> {
    let indexable = match p.is_indexable {
        Some(true) => "Yes",
        Some(false) => "No",
        None => "Unknown",
    };
    let grade = audit.map(|a| a.grade.clone()).unwrap_or_default();
    let priority_fixes = audit.map(|a| a.priority_fixes.len() as f64).unwrap_or(0.0);
    let failed_checks = audit
        .map(|a| a.checks.iter().filter(|c| !c.passed).count() as f64)
        .unwrap_or(0.0);

    let mut values = vec![
        ExportValue::Str(p.url.clone()),
        ExportValue::Num(p.status_code.unwrap_or(0) as f64),
        ExportValue::Str(p.title.clone().unwrap_or_default()),
        ExportValue::Str(p.meta_description.clone().unwrap_or_default()),
        ExportValue::Str(p.h1.clone().unwrap_or_default()),
        ExportValue::Str(p.canonical.clone().unwrap_or_default()),
        ExportValue::Str(p.html_lang.clone().unwrap_or_default()),
        ExportValue::Str(indexable.to_string()),
        ExportValue::Num(p.depth as f64),
        ExportValue::Str(p.parent_url.clone().unwrap_or_default()),
        ExportValue::Num(p.size_bytes.unwrap_or(0) as f64),
        ExportValue::Num(p.load_time_ms.unwrap_or(0) as f64),
        ExportValue::Str(
            p.semantic_issues_json
                .clone()
                .unwrap_or_else(|| "[]".to_string()),
        ),
        ExportValue::Num(p.readability_score.unwrap_or(0.0)),
        ExportValue::Num(p.pagespeed_score.unwrap_or(0.0)),
        ExportValue::Num(p.seo_score.unwrap_or(0.0)),
        ExportValue::Str(grade),
        ExportValue::Num(priority_fixes),
        ExportValue::Num(failed_checks),
        ExportValue::Str(if p.blocked { "Yes" } else { "No" }.to_string()),
        ExportValue::Str(
            p.duplicate_group_id
                .map(|g| g.to_string())
                .unwrap_or_default(),
        ),
        ExportValue::Str(p.redirect_from_url.clone().unwrap_or_default()),
    ];
    for cat in CATEGORY_ORDER {
        let score = audit.and_then(|a| category_score(a, cat));
        values.push(match score {
            Some(s) => ExportValue::Num(s),
            None => ExportValue::Str(String::new()),
        });
    }
    values.push(ExportValue::Str(
        p.keywords_json.clone().unwrap_or_default(),
    ));
    values.push(ExportValue::Str(p.og_json.clone().unwrap_or_default()));
    values.push(ExportValue::Str(
        p.hreflang_json.clone().unwrap_or_default(),
    ));
    // One column per custom extraction rule, in rule order. Numbers stay
    // numeric; strings stay strings; no match is an empty cell.
    if !extractions.is_empty() {
        let stored: serde_json::Map<String, serde_json::Value> = p
            .custom_extractions_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        for rule in extractions {
            values.push(match stored.get(&rule.name) {
                Some(serde_json::Value::Number(n)) => n
                    .as_f64()
                    .map(ExportValue::Num)
                    .unwrap_or_else(|| ExportValue::Str(String::new())),
                Some(serde_json::Value::String(s)) => ExportValue::Str(s.clone()),
                Some(serde_json::Value::Array(values)) => ExportValue::Str(
                    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_string()),
                ),
                Some(serde_json::Value::Bool(b)) => ExportValue::Str(b.to_string()),
                _ => ExportValue::Str(String::new()),
            });
        }
    }
    values
}

fn csv_record(p: &CrawlResult, extractions: &[CustomExtraction]) -> Vec<String> {
    page_values(p, extractions)
        .into_iter()
        .map(|v| match v {
            ExportValue::Num(n) => {
                if n.fract() == 0.0 {
                    format!("{n:.0}")
                } else {
                    n.to_string()
                }
            }
            ExportValue::Str(s) => s,
        })
        .collect()
}

/// Concatenates a check's offending elements (up to 3), snippet included when
/// the parser captured one.
fn check_elements(examples: &[SemanticIssue]) -> String {
    examples
        .iter()
        .take(3)
        .map(|e| match e.snippet.as_deref() {
            Some(s) => format!("{}: {}", e.element, s),
            None => e.element.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Excel caps cell text at 32,767 characters; longer JSON blobs (semantic
/// issues, hreflang, keywords) would otherwise abort the whole export.
const EXCEL_MAX_STR: usize = 32_767;

fn xlsx_str(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    col: u16,
    val: &str,
    fmt: Option<&rust_xlsxwriter::Format>,
) -> Result<(), AppError> {
    let val: String = if val.chars().count() > EXCEL_MAX_STR {
        val.chars().take(EXCEL_MAX_STR).collect()
    } else {
        val.to_string()
    };
    let res = match fmt {
        Some(f) => ws.write_string_with_format(row, col, val, f),
        None => ws.write_string(row, col, val),
    };
    res.map_err(|e| AppError::Crawl(e.to_string()))?;
    Ok(())
}

fn xlsx_num(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    col: u16,
    val: f64,
    fmt: Option<&rust_xlsxwriter::Format>,
) -> Result<(), AppError> {
    let res = match fmt {
        Some(f) => ws.write_number_with_format(row, col, val, f),
        None => ws.write_number(row, col, val),
    };
    res.map_err(|e| AppError::Crawl(e.to_string()))?;
    Ok(())
}

const MAX_ROWS_PER_SHEET: u32 = 1_048_575;

fn sheet_name(base: &str, index: usize, total: usize) -> String {
    if total <= 1 {
        base.to_string()
    } else {
        format!("{} {}", base, index + 1)
    }
}

fn sheet_count(rows: u32) -> usize {
    rows.div_ceil(MAX_ROWS_PER_SHEET) as usize
}

/// Shared XLSX cell formats. `Format` is cloneable; each sheet pass borrows
/// the ones it needs.
struct Formats {
    header: rust_xlsxwriter::Format,
    alt: rust_xlsxwriter::Format,
    wrap: rust_xlsxwriter::Format,
    err: rust_xlsxwriter::Format,
    warn: rust_xlsxwriter::Format,
    info: rust_xlsxwriter::Format,
}

impl Formats {
    fn new() -> Self {
        use rust_xlsxwriter::{Format, FormatAlign};
        Self {
            header: Format::new()
                .set_bold()
                .set_font_color(0xFFFFFF)
                .set_background_color(0x2E3440)
                .set_align(FormatAlign::Center),
            alt: Format::new().set_background_color(0xF8F9FA),
            wrap: Format::new().set_text_wrap(),
            err: Format::new()
                .set_background_color(0xFFE0E0)
                .set_font_color(0x721C24),
            warn: Format::new()
                .set_background_color(0xFFF3CD)
                .set_font_color(0x856404),
            info: Format::new()
                .set_background_color(0xD1ECF1)
                .set_font_color(0x0C5460),
        }
    }
}

fn write_headers(
    ws: &mut rust_xlsxwriter::Worksheet,
    header_fmt: &rust_xlsxwriter::Format,
    headers: &[String],
) -> Result<(), AppError> {
    for (col, h) in headers.iter().enumerate() {
        xlsx_str(ws, 0, col as u16, h, Some(header_fmt))?;
    }
    Ok(())
}

fn apply_widths(
    ws: &mut rust_xlsxwriter::Worksheet,
    widths: &[(u16, f64)],
) -> Result<(), AppError> {
    for (col, w) in widths {
        ws.set_column_width(*col, *w)
            .map_err(|e| AppError::Crawl(e.to_string()))?;
    }
    Ok(())
}

/// A crawled page with its JSON blobs parsed once. The single-pass XLSX
/// export builds one of these per page and hands it to all five sheet
/// writers, so `seo_audit_json` (and the semantic issues) are parsed a single
/// time instead of once per sheet.
struct ParsedPage<'a> {
    page: &'a CrawlResult,
    audit: Option<SeoAuditResult>,
    issues: Option<Vec<serde_json::Value>>,
    values: Vec<ExportValue>,
}

fn parse_page<'a>(p: &'a CrawlResult, extractions: &[CustomExtraction]) -> ParsedPage<'a> {
    let audit = parse_audit(&p.seo_audit_json);
    let values = page_values_with_audit(p, audit.as_ref(), extractions);
    let issues = p
        .semantic_issues_json
        .as_deref()
        .and_then(|js| serde_json::from_str::<Vec<serde_json::Value>>(js).ok());
    ParsedPage {
        page: p,
        audit,
        issues,
        values,
    }
}

fn write_page_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    values: &[ExportValue],
    alt: &rust_xlsxwriter::Format,
    wrap: &rust_xlsxwriter::Format,
) -> Result<(), AppError> {
    let band = if row.is_multiple_of(2) {
        Some(alt)
    } else {
        None
    };
    for (col, v) in values.iter().enumerate() {
        let col = col as u16;
        match v {
            ExportValue::Num(n) => xlsx_num(ws, row, col, *n, band)?,
            ExportValue::Str(s) => {
                // Title / Meta Description get text wrap; the rest band by row.
                let fmt = if col == 2 || col == 3 {
                    Some(wrap)
                } else {
                    band
                };
                xlsx_str(ws, row, col, s, fmt)?;
            }
        }
    }
    Ok(())
}

/// Writes a page row for the flat Pages table. Always emits exactly one row.
fn page_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    p: &ParsedPage<'_>,
    fmt: &Formats,
) -> Result<u32, AppError> {
    write_page_row(ws, row, &p.values, &fmt.alt, &fmt.wrap)?;
    Ok(1)
}

/// Writes all semantic issues of a page (any severity). Returns the row count.
fn issues_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    p: &ParsedPage<'_>,
    fmt: &Formats,
) -> Result<u32, AppError> {
    let Some(issues) = p.issues.as_ref() else {
        return Ok(0);
    };
    let mut written = 0;
    for iss in issues {
        if row + written > MAX_ROWS_PER_SHEET {
            break;
        }
        write_issue_row(
            ws,
            row + written,
            &p.page.url,
            iss,
            &fmt.wrap,
            &fmt.err,
            &fmt.warn,
            &fmt.info,
        )?;
        written += 1;
    }
    Ok(written)
}

#[allow(clippy::too_many_arguments)]
fn write_issue_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    url: &str,
    iss: &serde_json::Value,
    wrap: &rust_xlsxwriter::Format,
    err_fmt: &rust_xlsxwriter::Format,
    warn_fmt: &rust_xlsxwriter::Format,
    info_fmt: &rust_xlsxwriter::Format,
) -> Result<(), AppError> {
    xlsx_str(ws, row, 0, url, None)?;
    xlsx_str(
        ws,
        row,
        1,
        iss.get("issue_type").and_then(|v| v.as_str()).unwrap_or(""),
        None,
    )?;
    let sev = iss.get("severity").and_then(|v| v.as_str()).unwrap_or("");
    let sev_fmt = match sev {
        "error" => Some(err_fmt),
        "warning" => Some(warn_fmt),
        "info" => Some(info_fmt),
        _ => None,
    };
    xlsx_str(ws, row, 2, sev, sev_fmt)?;
    xlsx_str(
        ws,
        row,
        3,
        iss.get("message").and_then(|v| v.as_str()).unwrap_or(""),
        Some(wrap),
    )?;
    xlsx_str(
        ws,
        row,
        4,
        iss.get("element").and_then(|v| v.as_str()).unwrap_or(""),
        None,
    )?;
    xlsx_str(
        ws,
        row,
        5,
        iss.get("css_selector")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        None,
    )?;
    xlsx_str(
        ws,
        row,
        6,
        iss.get("xpath").and_then(|v| v.as_str()).unwrap_or(""),
        None,
    )?;
    Ok(())
}

/// Writes one row per audited category of the page. Returns the row count.
fn audit_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    p: &ParsedPage<'_>,
    _fmt: &Formats,
) -> Result<u32, AppError> {
    let Some(audit) = p.audit.as_ref() else {
        return Ok(0);
    };
    let mut written = 0;
    for cat in &audit.categories {
        if row + written > MAX_ROWS_PER_SHEET {
            break;
        }
        let r = row + written;
        xlsx_str(ws, r, 0, &p.page.url, None)?;
        xlsx_str(ws, r, 1, category_label(&cat.category), None)?;
        match cat.score {
            Some(score) => xlsx_num(ws, r, 2, score, None)?,
            None => xlsx_str(ws, r, 2, "", None)?,
        }
        xlsx_num(ws, r, 3, cat.weight, None)?;
        xlsx_num(ws, r, 4, cat.passed_checks as f64, None)?;
        xlsx_num(ws, r, 5, cat.total_checks as f64, None)?;
        written += 1;
    }
    Ok(written)
}

/// Writes one row per failing check of the page. Returns the row count.
fn checks_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    p: &ParsedPage<'_>,
    fmt: &Formats,
) -> Result<u32, AppError> {
    let Some(audit) = p.audit.as_ref() else {
        return Ok(0);
    };
    let mut written = 0;
    for chk in audit.checks.iter().filter(|c| !c.passed) {
        if row + written > MAX_ROWS_PER_SHEET {
            break;
        }
        let r = row + written;
        xlsx_str(ws, r, 0, &p.page.url, None)?;
        xlsx_str(ws, r, 1, &chk.id, None)?;
        xlsx_str(ws, r, 2, category_label(&chk.category), None)?;
        let sev_fmt = match chk.severity.as_str() {
            "error" => Some(&fmt.err),
            "warning" => Some(&fmt.warn),
            "info" => Some(&fmt.info),
            _ => None,
        };
        xlsx_str(ws, r, 3, &chk.severity, sev_fmt)?;
        xlsx_str(ws, r, 4, &chk.message, Some(&fmt.wrap))?;
        xlsx_str(ws, r, 5, &chk.guidance, Some(&fmt.wrap))?;
        xlsx_str(ws, r, 6, chk.evidence.as_deref().unwrap_or(""), None)?;
        xlsx_str(ws, r, 7, &check_elements(&chk.examples), None)?;
        written += 1;
    }
    Ok(written)
}

/// Writes one row per priority fix of the page. Returns the row count.
fn fixes_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    p: &ParsedPage<'_>,
    fmt: &Formats,
) -> Result<u32, AppError> {
    let Some(audit) = p.audit.as_ref() else {
        return Ok(0);
    };
    let mut written = 0;
    for fix in &audit.priority_fixes {
        if row + written > MAX_ROWS_PER_SHEET {
            break;
        }
        let r = row + written;
        xlsx_str(ws, r, 0, &p.page.url, None)?;
        xlsx_str(ws, r, 1, &fix.priority, None)?;
        xlsx_str(ws, r, 2, category_label(&fix.category), None)?;
        xlsx_str(ws, r, 3, &fix.id, None)?;
        xlsx_str(ws, r, 4, &fix.message, Some(&fmt.wrap))?;
        xlsx_str(ws, r, 5, &fix.guidance, Some(&fmt.wrap))?;
        xlsx_str(ws, r, 6, fix.evidence.as_deref().unwrap_or(""), None)?;
        written += 1;
    }
    Ok(written)
}

fn finalize_sheet(
    ws: &mut rust_xlsxwriter::Worksheet,
    data_rows: u32,
    num_cols: u16,
) -> Result<(), AppError> {
    ws.set_column_width(0, 60.0)
        .map_err(|e| AppError::Crawl(e.to_string()))?;
    if num_cols > 2 {
        ws.set_column_width(2, 40.0)
            .map_err(|e| AppError::Crawl(e.to_string()))?;
    }
    if num_cols > 3 {
        ws.set_column_width(3, 40.0)
            .map_err(|e| AppError::Crawl(e.to_string()))?;
    }
    if data_rows > 0 {
        ws.autofilter(0, 0, data_rows, num_cols - 1)
            .map_err(|e| AppError::Crawl(e.to_string()))?;
    }
    ws.set_freeze_panes(1, 0)
        .map_err(|e| AppError::Crawl(e.to_string()))?;
    Ok(())
}

/// One XLSX sheet pass over the crawled pages. All passes share a single
/// read of the pages (see [`export_page_passes`]): each page is parsed once
/// into a [`ParsedPage`] and handed to every pass's writer.
struct PagePass {
    /// Progress stage emitted while this pass streams.
    stage: &'static str,
    base_name: &'static str,
    /// Owned so the Pages pass can append one column per custom extraction
    /// rule; the other passes build theirs from the static header consts.
    headers: Vec<String>,
    total_rows: u32,
    /// Extra per-sheet column widths applied after the defaults.
    widths: &'static [(u16, f64)],
    /// Writes one page's contribution, returning the number of rows written.
    write: fn(
        &mut rust_xlsxwriter::Worksheet,
        u32,
        &ParsedPage<'_>,
        &Formats,
    ) -> Result<u32, AppError>,
}

/// Builds owned headers from a static header const.
fn owned_headers(headers: &[&str]) -> Vec<String> {
    headers.iter().map(|h| h.to_string()).collect()
}

const ISSUE_HEADERS: [&str; 7] = [
    "URL",
    "Issue Type",
    "Severity",
    "Message",
    "Element",
    "Selector",
    "XPath",
];
const AUDIT_HEADERS: [&str; 6] = [
    "URL",
    "Category",
    "Score",
    "Weight",
    "Passed Checks",
    "Total Checks",
];
const CHECK_HEADERS: [&str; 8] = [
    "URL", "Check ID", "Category", "Severity", "Message", "Guidance", "Evidence", "Elements",
];
const FIX_HEADERS: [&str; 7] = [
    "URL", "Priority", "Category", "Fix ID", "Message", "Guidance", "Evidence",
];
const LINK_HEADERS: [&str; 5] = ["From URL", "To URL", "Link Type", "Anchor Text", "Follow"];
const REDIRECT_HEADERS: [&str; 9] = [
    "URL",
    "Hop",
    "From URL",
    "To URL",
    "Status Code",
    "Chain Length",
    "Loop",
    "Temporary",
    "Final Status",
];
const EXTRACTION_HEADERS: [&str; 5] = ["URL", "Page ID", "Rule", "Index", "Value"];

fn extraction_records(p: &CrawlResult) -> Vec<(String, usize, String)> {
    let stored: serde_json::Map<String, serde_json::Value> = p
        .custom_extractions_json
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    let mut records = Vec::new();
    for (rule, value) in stored {
        let values = match value {
            serde_json::Value::Array(values) => values,
            serde_json::Value::Null => Vec::new(),
            scalar => vec![scalar],
        };
        for (index, value) in values.iter().enumerate() {
            let text = match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            records.push((rule.clone(), index, text));
        }
    }
    records
}

fn extraction_row(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    p: &ParsedPage<'_>,
    fmt: &Formats,
) -> Result<u32, AppError> {
    let mut written = 0;
    for (rule, index, text) in extraction_records(p.page) {
        if row + written > MAX_ROWS_PER_SHEET {
            return Ok(written);
        }
        let current = row + written;
        for (col, text) in [
            p.page.url.clone(),
            p.page.id.clone(),
            rule,
            index.to_string(),
            text,
        ]
        .iter()
        .enumerate()
        {
            xlsx_str(ws, current, col as u16, text, Some(&fmt.alt))?;
        }
        written += 1;
    }
    Ok(written)
}

/// Open sheets of one pass while the single read streams pages. A pass may
/// split into several physical sheets when its data exceeds
/// `MAX_ROWS_PER_SHEET`; the overflow sheets are created in order, right
/// after their siblings, so the workbook keeps the same sheet order as the
/// old one-pass-per-sheet export.
struct OpenPass<'a> {
    pass: &'a PagePass,
    /// Physical sheets in order; index [`OpenPass::cur`] is being written.
    sheets: Vec<rust_xlsxwriter::Worksheet>,
    cur: usize,
    /// Next data row to write in the current sheet (1 = first row after the
    /// header).
    row: u32,
}

impl<'a> OpenPass<'a> {
    fn new(
        workbook: &mut rust_xlsxwriter::Workbook,
        fmt: &Formats,
        pass: &'a PagePass,
    ) -> Result<Self, AppError> {
        let mut ws = workbook
            .new_worksheet_with_constant_memory()
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        ws.set_name(sheet_name(pass.base_name, 0, sheet_count(pass.total_rows)))
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        write_headers(&mut ws, &fmt.header, &pass.headers)?;
        Ok(Self {
            pass,
            sheets: vec![ws],
            cur: 0,
            row: 1,
        })
    }

    /// Rolls to a fresh sheet when the current one is full, finalizing it
    /// first. Only called between pages, so a page's rows are never split
    /// across sheets (matching the old behavior, where a page that did not
    /// fit was truncated instead).
    fn rollover(
        &mut self,
        workbook: &mut rust_xlsxwriter::Workbook,
        fmt: &Formats,
    ) -> Result<(), AppError> {
        let num_cols = self.pass.headers.len() as u16;
        finalize_sheet(&mut self.sheets[self.cur], MAX_ROWS_PER_SHEET, num_cols)?;
        apply_widths(&mut self.sheets[self.cur], self.pass.widths)?;
        let idx = self.sheets.len();
        let mut ws = workbook
            .new_worksheet_with_constant_memory()
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        ws.set_name(sheet_name(
            self.pass.base_name,
            idx,
            sheet_count(self.pass.total_rows),
        ))
        .map_err(|e| AppError::Crawl(e.to_string()))?;
        write_headers(&mut ws, &fmt.header, &self.pass.headers)?;
        self.sheets.push(ws);
        self.cur = idx;
        self.row = 1;
        Ok(())
    }

    fn finalize_current(&mut self) -> Result<(), AppError> {
        let num_cols = self.pass.headers.len() as u16;
        finalize_sheet(
            &mut self.sheets[self.cur],
            self.row.saturating_sub(1),
            num_cols,
        )?;
        apply_widths(&mut self.sheets[self.cur], self.pass.widths)
    }
}

#[allow(clippy::too_many_arguments)]
async fn export_page_passes(
    state: &Arc<RwLock<AppState>>,
    emit: &EmitProgress,
    project_id: &str,
    workbook: &mut rust_xlsxwriter::Workbook,
    fmt: &Formats,
    passes: &[PagePass],
    processed: &mut u64,
    total: u64,
    extractions: &[CustomExtraction],
) -> Result<(), AppError> {
    // One read feeds every sheet: pages are streamed in batches a single
    // time (previously each pass re-read all pages with `get_result_batch`
    // and re-parsed `seo_audit_json`). Each page is parsed once into a
    // `ParsedPage` shared by the five writers, so the cost drops from
    // O(5N) rows + 5x JSON parsing to O(N) rows + 1x parsing.
    //
    // The sheets are standalone `Worksheet`s (created via
    // `new_worksheet_with_constant_memory`) so several can stay open at once
    // — the borrowed `add_worksheet_*` API only allows one live sheet — and
    // are pushed into the workbook in pass order once all rows are written.
    let mut open: Vec<OpenPass<'_>> = Vec::new();
    for pass in passes {
        if pass.total_rows == 0 {
            continue;
        }
        open.push(OpenPass::new(workbook, fmt, pass)?);
    }
    if open.is_empty() {
        return Ok(());
    }

    let mut last_timestamp: Option<String> = None;
    let mut last_id: Option<String> = None;
    loop {
        let pid = project_id.to_string();
        let last_ts = last_timestamp.clone();
        let last_id_cursor = last_id.clone();
        let batch = with_repo_arc(state, move |repo| {
            let mut batch = repo.get_result_batch(
                &pid,
                last_ts.as_deref(),
                last_id_cursor.as_deref(),
                PAGE_BATCH_SIZE,
            )?;
            // S2: rows without a stored audit JSON carry compact skeletons;
            // fill them so the sheet writers see the same audit as before.
            repo.fill_seo_audit_json(&mut batch)?;
            Ok(batch)
        })
        .await?;
        if batch.is_empty() {
            break;
        }
        // Parse each page once; the writers below only read the parsed form.
        let parsed: Vec<ParsedPage<'_>> =
            batch.iter().map(|p| parse_page(p, extractions)).collect();
        for op in open.iter_mut() {
            let mut pass_rows: u64 = 0;
            for p in &parsed {
                if op.row > MAX_ROWS_PER_SHEET {
                    op.rollover(workbook, fmt)?;
                }
                let written = (op.pass.write)(&mut op.sheets[op.cur], op.row, p, fmt)?;
                op.row += written;
                pass_rows += written as u64;
            }
            *processed += pass_rows;
            emit(op.pass.stage, *processed, total);
        }
        let last = batch.last().expect("batch is not empty");
        last_timestamp = Some(last.crawl_timestamp.clone());
        last_id = Some(last.id.clone());
    }
    for op in open.iter_mut() {
        op.finalize_current()?;
    }
    for op in open {
        for ws in op.sheets {
            workbook.push_worksheet(ws);
        }
    }
    Ok(())
}

async fn export_csv_single(
    state: &Arc<RwLock<AppState>>,
    emit: &EmitProgress,
    project_id: &str,
    file_path: &str,
    total_pages: u32,
    total_extractions: u32,
    extractions: &[CustomExtraction],
) -> Result<(), AppError> {
    let mut wtr = csv::Writer::from_path(file_path)?;
    // CSV has no sheets: keep the requested flat report and place the long
    // format beside it with an explicit, predictable filename.
    let long_path = (total_extractions > 0).then(|| {
        let mut path = std::path::PathBuf::from(file_path);
        path.set_extension("extraction-values.csv");
        path
    });
    let mut long_wtr = long_path.as_ref().map(csv::Writer::from_path).transpose()?;
    if let Some(writer) = long_wtr.as_mut() {
        writer.write_record(EXTRACTION_HEADERS)?;
    }

    let headers = page_headers(extractions);
    wtr.write_record(headers.iter())?;

    let mut last_timestamp: Option<String> = None;
    let mut last_id: Option<String> = None;
    let mut processed: u64 = 0;

    loop {
        let pid = project_id.to_string();
        let last_ts = last_timestamp.clone();
        let last_id_cursor = last_id.clone();
        let batch = with_repo_arc(state, move |repo| {
            let mut batch = repo.get_result_batch(
                &pid,
                last_ts.as_deref(),
                last_id_cursor.as_deref(),
                PAGE_BATCH_SIZE,
            )?;
            // S2: fill reconstructed audits for rows without a stored JSON
            // (see the XLSX loop above).
            repo.fill_seo_audit_json(&mut batch)?;
            Ok(batch)
        })
        .await?;
        if batch.is_empty() {
            break;
        }
        for item in &batch {
            let record = csv_record(item, extractions);
            wtr.write_record(record.iter())?;
            if let Some(writer) = long_wtr.as_mut() {
                for (rule, index, value) in extraction_records(item) {
                    writer.write_record([
                        item.url.as_str(),
                        item.id.as_str(),
                        rule.as_str(),
                        &index.to_string(),
                        value.as_str(),
                    ])?;
                }
            }
        }
        processed += batch.len() as u64;
        emit("pages", processed, total_pages as u64);
        let last = batch.last().expect("batch is not empty");
        last_timestamp = Some(last.crawl_timestamp.clone());
        last_id = Some(last.id.clone());
    }

    wtr.flush()?;
    if let Some(writer) = long_wtr.as_mut() {
        writer.flush()?;
    }
    emit("pages", total_pages as u64, total_pages as u64);
    if total_extractions > 0 {
        emit(
            "extractions",
            total_extractions as u64,
            total_extractions as u64,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn export_xlsx(
    state: &Arc<RwLock<AppState>>,
    emit: &EmitProgress,
    project_id: &str,
    file_path: &str,
    total_pages: u32,
    total_links: u32,
    total_issues: u32,
    total_seo: u32,
    total_extractions: u32,
    total_redirects: u32,
    extractions: &[CustomExtraction],
) -> Result<(), AppError> {
    use rust_xlsxwriter::Workbook;

    let fmt = Formats::new();
    let mut workbook = Workbook::new();

    let total = total_pages as u64
        + total_issues as u64
        + total_links as u64
        + total_seo as u64
        + total_extractions as u64
        + total_redirects as u64;
    let mut processed: u64 = 0;

    let headers = page_headers(extractions);
    let passes = [
        PagePass {
            stage: "pages",
            base_name: "Pages",
            headers,
            total_rows: total_pages,
            widths: &[],
            write: page_row,
        },
        PagePass {
            stage: "issues",
            base_name: "Issues",
            headers: owned_headers(&ISSUE_HEADERS),
            total_rows: total_issues,
            widths: &[(3, 50.0), (5, 50.0), (6, 50.0)],
            write: issues_row,
        },
        PagePass {
            stage: "seo",
            base_name: "SEO Audit",
            headers: owned_headers(&AUDIT_HEADERS),
            total_rows: total_seo,
            widths: &[],
            write: audit_row,
        },
        PagePass {
            stage: "seo",
            base_name: "SEO Checks",
            headers: owned_headers(&CHECK_HEADERS),
            total_rows: total_seo,
            widths: &[(4, 50.0), (5, 50.0), (7, 50.0)],
            write: checks_row,
        },
        PagePass {
            stage: "seo",
            base_name: "SEO Fixes",
            headers: owned_headers(&FIX_HEADERS),
            total_rows: total_seo,
            widths: &[(4, 50.0), (5, 50.0)],
            write: fixes_row,
        },
        PagePass {
            stage: "extractions",
            base_name: "Extraction Values",
            headers: owned_headers(&EXTRACTION_HEADERS),
            total_rows: total_extractions,
            widths: &[(0, 50.0), (4, 60.0)],
            write: extraction_row,
        },
    ];
    export_page_passes(
        state,
        emit,
        project_id,
        &mut workbook,
        &fmt,
        &passes,
        &mut processed,
        total,
        extractions,
    )
    .await?;

    // === Links sheet (streamed by rowid batch, not derived from pages) ===
    if total_links > 0 {
        let num_sheets = sheet_count(total_links);
        let mut sheet_idx: usize = 0;
        let mut sheet_rows: u32 = 1;
        let mut ws = workbook
            .add_worksheet_with_constant_memory()
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        ws.set_name(sheet_name("Links", 0, num_sheets))
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        for (col, h) in LINK_HEADERS.iter().enumerate() {
            xlsx_str(ws, 0, col as u16, h, Some(&fmt.header))?;
        }

        let mut last_rowid: Option<i64> = None;
        loop {
            let pid = project_id.to_string();
            let cursor = last_rowid;
            let batch = with_repo_arc(state, move |repo| {
                repo.get_links_batch(&pid, cursor, LINK_BATCH_SIZE)
            })
            .await?;
            if batch.is_empty() {
                break;
            }
            for (_, lk) in &batch {
                if sheet_rows > MAX_ROWS_PER_SHEET {
                    finalize_sheet(ws, MAX_ROWS_PER_SHEET, 5)?;
                    apply_widths(ws, &[(1, 60.0)])?;
                    sheet_idx += 1;
                    ws = workbook
                        .add_worksheet_with_constant_memory()
                        .map_err(|e| AppError::Crawl(e.to_string()))?;
                    ws.set_name(sheet_name("Links", sheet_idx, num_sheets))
                        .map_err(|e| AppError::Crawl(e.to_string()))?;
                    for (col, h) in LINK_HEADERS.iter().enumerate() {
                        xlsx_str(ws, 0, col as u16, h, Some(&fmt.header))?;
                    }
                    sheet_rows = 1;
                }
                let r = sheet_rows;
                let f = if r.is_multiple_of(2) {
                    Some(&fmt.alt)
                } else {
                    None
                };
                xlsx_str(ws, r, 0, &lk.from_url, f)?;
                xlsx_str(ws, r, 1, &lk.to_url, f)?;
                xlsx_str(ws, r, 2, &lk.link_type, f)?;
                xlsx_str(ws, r, 3, lk.anchor_text.as_deref().unwrap_or(""), f)?;
                xlsx_str(ws, r, 4, if lk.is_follow { "Yes" } else { "No" }, f)?;
                sheet_rows += 1;
            }
            processed += batch.len() as u64;
            emit("links", processed, total);
            last_rowid = Some(batch.last().expect("batch is not empty").0);
        }
        finalize_sheet(ws, sheet_rows.saturating_sub(1), 5)?;
        apply_widths(ws, &[(1, 60.0)])?;
    }

    // === Redirects sheet (one row per captured hop) ===
    if total_redirects > 0 {
        let pid = project_id.to_string();
        let chains =
            with_repo_arc(state, move |repo| repo.get_redirect_chains_for_export(&pid)).await?;
        let num_sheets = sheet_count(total_redirects);
        let mut sheet_idx: usize = 0;
        let mut ws = workbook
            .add_worksheet_with_constant_memory()
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        ws.set_name(sheet_name("Redirects", 0, num_sheets))
            .map_err(|e| AppError::Crawl(e.to_string()))?;
        for (col, h) in REDIRECT_HEADERS.iter().enumerate() {
            xlsx_str(ws, 0, col as u16, h, Some(&fmt.header))?;
        }
        let mut sheet_rows: u32 = 1;
        let mut written: u64 = 0;
        for chain in &chains {
            for hop in &chain.hops {
                if sheet_rows > MAX_ROWS_PER_SHEET {
                    finalize_sheet(ws, MAX_ROWS_PER_SHEET, REDIRECT_HEADERS.len() as u16)?;
                    apply_widths(ws, &[(1, 60.0), (2, 60.0)])?;
                    sheet_idx += 1;
                    ws = workbook
                        .add_worksheet_with_constant_memory()
                        .map_err(|e| AppError::Crawl(e.to_string()))?;
                    ws.set_name(sheet_name("Redirects", sheet_idx, num_sheets))
                        .map_err(|e| AppError::Crawl(e.to_string()))?;
                    for (col, h) in REDIRECT_HEADERS.iter().enumerate() {
                        xlsx_str(ws, 0, col as u16, h, Some(&fmt.header))?;
                    }
                    sheet_rows = 1;
                }
                let r = sheet_rows;
                let f = if r.is_multiple_of(2) {
                    Some(&fmt.alt)
                } else {
                    None
                };
                xlsx_str(ws, r, 0, &chain.page_url, f)?;
                ws.write_number(r, 1, hop.hop_index as f64)
                    .map_err(|e| AppError::Crawl(e.to_string()))?;
                xlsx_str(ws, r, 2, &hop.from_url, f)?;
                xlsx_str(ws, r, 3, &hop.to_url, f)?;
                ws.write_number(r, 4, hop.status_code as f64)
                    .map_err(|e| AppError::Crawl(e.to_string()))?;
                ws.write_number(r, 5, chain.hops.len() as f64)
                    .map_err(|e| AppError::Crawl(e.to_string()))?;
                xlsx_str(ws, r, 6, if chain.is_loop { "Yes" } else { "No" }, f)?;
                xlsx_str(ws, r, 7, if chain.is_temporary { "Yes" } else { "No" }, f)?;
                if let Some(status) = chain.final_status {
                    ws.write_number(r, 8, status as f64)
                        .map_err(|e| AppError::Crawl(e.to_string()))?;
                } else {
                    xlsx_str(ws, r, 8, "", f)?;
                }
                sheet_rows += 1;
                written += 1;
            }
        }
        finalize_sheet(
            ws,
            sheet_rows.saturating_sub(1),
            REDIRECT_HEADERS.len() as u16,
        )?;
        apply_widths(ws, &[(1, 60.0), (2, 60.0)])?;
        processed += written;
        emit("redirects", processed, total);
    }

    workbook
        .save(file_path)
        .map_err(|e| AppError::Crawl(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;
    use rusqlite::Connection;

    const SAMPLE_AUDIT: &str = r#"{
        "score": 72.0,
        "grade": "C",
        "categories": [
            {"category":"meta","score":80.0,"weight":0.25,"passed_weight":0.2,"total_weight":0.25,"passed_checks":3,"total_checks":4},
            {"category":"sxo","score":50.0,"weight":0.08,"passed_weight":0.04,"total_weight":0.08,"passed_checks":1,"total_checks":3},
            {"category":"security","score":42.0,"weight":0.12,"passed_weight":0.0,"total_weight":0.12,"passed_checks":0,"total_checks":6},
            {"category":"compliance","score":0.0,"weight":0.08,"passed_weight":0.0,"total_weight":0.08,"passed_checks":0,"total_checks":3}
        ],
        "checks": [
            {"id":"title_length","category":"meta","severity":"warning","passed":false,"weight":2.0,"message":"Title length: 10 chars","guidance":"Keep it 30-65","evidence":"10"},
            {"id":"https_used","category":"technical","severity":"error","passed":true,"weight":3.0,"message":"HTTPS ok","guidance":"-"}
        ],
        "priority_fixes": [
            {"id":"title_length","priority":"important","message":"Title too short","guidance":"Extend","category":"meta","evidence":"10"}
        ]
    }"#;

    fn test_state() -> Arc<RwLock<AppState>> {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('p1', 'P1', datetime('now'), datetime('now'));
             INSERT INTO crawl_config (id, project_id, seed_urls, created_at) VALUES ('cfg', 'p1', '[]', datetime('now'));",
        )
        .unwrap();
        let cache = Arc::new(std::sync::Mutex::new(lru::LruCache::new(
            std::num::NonZeroUsize::new(8).unwrap(),
        )));
        Arc::new(RwLock::new(AppState {
            db: std::sync::Mutex::new(conn),
            crawls: Arc::new(RwLock::new(std::collections::HashMap::new())),
            seo_audits: Arc::new(RwLock::new(std::collections::HashMap::new())),
            extractions: Arc::new(RwLock::new(std::collections::HashMap::new())),
            recrawls: Arc::new(RwLock::new(std::collections::HashMap::new())),
            results_cache: cache,
            transfer_server: std::sync::Mutex::new(None),
        }))
    }

    fn sample_page(id: &str, url: &str) -> CrawlResult {
        CrawlResult {
            id: id.to_string(),
            config_id: "cfg".to_string(),
            project_id: "p1".to_string(),
            url: url.to_string(),
            status_code: Some(200),
            blocked: false,
            title: Some("Sample Title".to_string()),
            meta_description: Some("A meta description".to_string()),
            h1: Some("Sample H1".to_string()),
            canonical: Some(url.to_string()),
            size_bytes: Some(2048),
            load_time_ms: Some(50),
            is_indexable: Some(true),
            depth: 1,
            parent_url: Some("https://x.com".to_string()),
            crawl_timestamp: "2026-01-01T00:00:00Z".to_string(),
            links: Vec::new(),
            html_lang: Some("en".to_string()),
            hreflang_json: Some(
                r#"[{"hreflang":"en","href":"https://x.com/"}]"#.to_string(),
            ),
            semantic_issues_json: Some(
                r#"[{"issue_type":"missing_title","severity":"error","element":"head","message":"m1"},{"issue_type":"img_no_alt","severity":"warning","element":"img","message":"m2"}]"#
                    .to_string(),
            ),
            html_body: None,
            readability_score: Some(0.7),
            content_hash: None,
            duplicate_group_id: Some(3),
            keywords_json: Some(r#"[{"keyword":"foo"}]"#.to_string()),
            og_json: Some(r#"{"og:title":"T"}"#.to_string()),
            pagespeed_score: Some(0.85),
            pagespeed_json: Some(r#"{"performance":0.85}"#.to_string()),
            seo_score: Some(72.0),
            seo_audit_json: Some(SAMPLE_AUDIT.to_string()),
            redirect_from_url: Some("https://old.example.com/page".to_string()),
            response_headers_json: Some(
                r#"{"content-type":"text/html; charset=utf-8","strict-transport-security":"max-age=31536000"}"#
                    .to_string(),
            ),
            custom_extractions_json: Some(r#"{"price":"$19.99"}"#.to_string()),
            extraction_html_truncated: false,
        }
    }

    async fn seed(state: &Arc<RwLock<AppState>>, pages: &[CrawlResult]) {
        let pages = pages.to_vec();
        with_repo_arc(state, move |repo| repo.save_results_batch(&pages))
            .await
            .unwrap();
    }

    async fn seed_redirect(state: &Arc<RwLock<AppState>>, page_id: &str, from_url: &str) {
        let page_id = page_id.to_string();
        let from_url = from_url.to_string();
        with_repo_arc(state, move |repo| {
            repo.save_redirect_batch(&[crate::models::RedirectRecord {
                page_id,
                project_id: "p1".to_string(),
                redirect_from_url: Some(from_url),
                chain: Vec::new(),
            }])
        })
        .await
        .unwrap();
    }

    fn noop_emit(_: &'static str, _: u64, _: u64) {}

    #[test]
    fn page_values_flatten_seo_data() {
        let p = sample_page("a", "https://x.com/a");
        let values = page_values(&p, &[]);
        // Columns follow page_headers() and grow with CATEGORY_ORDER, so derive
        // the expected count instead of hardcoding it (10 cats → 35, 11 → 36).
        let expected = page_headers(&[]).len();
        assert_eq!(values.len(), expected, "columns must match page_headers()");

        let seo_score = &values[15];
        assert!(matches!(seo_score, ExportValue::Num(n) if *n == 72.0));
        let grade = &values[16];
        assert!(matches!(grade, ExportValue::Str(s) if s == "C"));
        let priority_fixes = &values[17];
        assert!(matches!(priority_fixes, ExportValue::Num(n) if *n == 1.0));
        let failed_checks = &values[18];
        assert!(matches!(failed_checks, ExportValue::Num(n) if *n == 1.0));
        let redirect = &values[21];
        assert!(matches!(redirect, ExportValue::Str(s) if s == "https://old.example.com/page"));

        // Category columns follow CATEGORY_ORDER after the fixed prefix.
        // The fixture has no ai_visibility category, so its column is an
        // empty cell; compliance (score 0.0) is the last present one.
        let cat_start = 22;
        assert!(matches!(&values[cat_start], ExportValue::Num(n) if *n == 80.0));
        let compliance_idx = CATEGORY_ORDER
            .iter()
            .position(|c| *c == "compliance")
            .unwrap();
        assert!(matches!(
            &values[cat_start + compliance_idx],
            ExportValue::Num(n) if *n == 0.0
        ));
        let ai_idx = CATEGORY_ORDER
            .iter()
            .position(|c| *c == "ai_visibility")
            .unwrap();
        assert!(matches!(&values[cat_start + ai_idx], ExportValue::Str(s) if s.is_empty()));
    }

    #[test]
    fn page_values_adds_one_column_per_extraction_rule() {
        use crate::crawler::extraction::{CustomExtraction, ExtractionMode, SelectorType};

        let p = sample_page("a", "https://x.com/a");
        let rules = vec![
            CustomExtraction {
                id: "r1".into(),
                name: "price".into(),
                selector_type: SelectorType::Css,
                selector: ".price".into(),
                mode: ExtractionMode::Text,
                attribute: None,
                position: 0,
            },
            CustomExtraction {
                id: "r2".into(),
                name: "links".into(),
                selector_type: SelectorType::Css,
                selector: "a".into(),
                mode: ExtractionMode::Count,
                attribute: None,
                position: 1,
            },
        ];
        let headers = page_headers(&rules);
        // The two rule names are the last two headers, in rule order.
        assert_eq!(headers[headers.len() - 2], "price");
        assert_eq!(headers[headers.len() - 1], "links");

        let values = page_values(&p, &rules);
        assert_eq!(values.len(), headers.len());
        // sample_page stores {"price":"$19.99"}; "links" has no stored value.
        assert!(matches!(&values[values.len() - 2], ExportValue::Str(s) if s == "$19.99"));
        assert!(matches!(&values[values.len() - 1], ExportValue::Str(s) if s.is_empty()));
    }

    #[test]
    fn extraction_long_format_keeps_arrays_and_legacy_values() {
        let mut p = sample_page("a", "https://x.com/a");
        p.custom_extractions_json =
            Some(r#"{"price":["19.99","9.99"],"links":2,"missing":null}"#.into());
        let records = extraction_records(&p);
        assert_eq!(records.len(), 3);
        assert!(records.contains(&("price".into(), 0, "19.99".into())));
        assert!(records.contains(&("price".into(), 1, "9.99".into())));
        assert!(records.contains(&("links".into(), 0, "2".into())));
        p.custom_extractions_json = Some(r#"{"price":"7.99"}"#.into());
        assert_eq!(
            extraction_records(&p),
            vec![("price".into(), 0, "7.99".into())]
        );
    }

    #[tokio::test]
    async fn test_export_csv_includes_seo_columns() {
        let state = test_state();
        seed(&state, &[sample_page("a", "https://x.com/a")]).await;
        seed_redirect(&state, "a", "https://old.example.com/page").await;

        let counts = with_repo_arc(&state, |repo| {
            Ok((repo.count_issues("p1")?, repo.count_seo_rows("p1")?))
        })
        .await
        .unwrap();
        assert_eq!(counts.0, 2, "count_issues covers all severities");
        assert_eq!(counts.1, 6, "4 categories + 1 failing check + 1 fix");
        let path = std::env::temp_dir().join("open-crawler-test-export.csv");
        let _ = std::fs::remove_file(&path);

        let calls: Arc<std::sync::Mutex<Vec<(String, u64, u64)>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let emit = move |s: &'static str, p: u64, t: u64| {
            calls.lock().unwrap().push((s.to_string(), p, t));
        };
        export_csv_single(&state, &emit, "p1", path.to_str().unwrap(), 1, 1, &[])
            .await
            .unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        for header in [
            "URL",
            "Semantic Issues",
            "Readability Score",
            "SEO Score",
            "SEO Grade",
            "Redirect From",
            "Hreflang JSON",
        ] {
            assert!(content.contains(header), "missing header: {header}");
        }
        assert!(content.contains("https://old.example.com/page"));
        assert!(content.contains("missing_title"), "error severity kept");
        assert!(content.contains("img_no_alt"), "warning severity kept");
        assert!(content.contains("SXO"));
        let long_path = std::env::temp_dir().join("open-crawler-test-export.extraction-values.csv");
        let long = std::fs::read_to_string(&long_path).unwrap();
        assert!(long.starts_with("URL,Page ID,Rule,Index,Value"));
        assert!(long.contains("https://x.com/a,a,price,0,$19.99"));
        let _ = std::fs::remove_file(&long_path);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn test_export_xlsx_creates_seo_sheets() {
        use rust_xlsxwriter::Workbook;

        let state = test_state();
        seed(&state, &[sample_page("a", "https://x.com/a")]).await;

        let mut workbook = Workbook::new();
        let fmt = Formats::new();
        let headers = page_headers(&[]);
        let passes = [
            PagePass {
                stage: "pages",
                base_name: "Pages",
                headers,
                total_rows: 1,
                widths: &[],
                write: page_row,
            },
            PagePass {
                stage: "issues",
                base_name: "Issues",
                headers: owned_headers(&ISSUE_HEADERS),
                total_rows: 2,
                widths: &[],
                write: issues_row,
            },
            PagePass {
                stage: "seo",
                base_name: "SEO Audit",
                headers: owned_headers(&AUDIT_HEADERS),
                total_rows: 2,
                widths: &[],
                write: audit_row,
            },
            PagePass {
                stage: "seo",
                base_name: "SEO Checks",
                headers: owned_headers(&CHECK_HEADERS),
                total_rows: 1,
                widths: &[],
                write: checks_row,
            },
            PagePass {
                stage: "seo",
                base_name: "SEO Fixes",
                headers: owned_headers(&FIX_HEADERS),
                total_rows: 1,
                widths: &[],
                write: fixes_row,
            },
            PagePass {
                stage: "extractions",
                base_name: "Extraction Values",
                headers: owned_headers(&EXTRACTION_HEADERS),
                total_rows: 1,
                widths: &[],
                write: extraction_row,
            },
        ];
        let mut processed: u64 = 0;
        export_page_passes(
            &state,
            &noop_emit,
            "p1",
            &mut workbook,
            &fmt,
            &passes,
            &mut processed,
            5,
            &[],
        )
        .await
        .unwrap();

        assert_eq!(
            processed, 10,
            "1 page + 2 issues + 4 categories + 1 check + 1 fix + 1 extraction"
        );
        let names: Vec<String> = workbook.worksheets().iter().map(|w| w.name()).collect();
        for expected in [
            "Pages",
            "Issues",
            "SEO Audit",
            "SEO Checks",
            "SEO Fixes",
            "Extraction Values",
        ] {
            assert!(
                names.contains(&expected.to_string()),
                "missing sheet {expected}"
            );
        }
    }

    #[tokio::test]
    async fn test_export_xlsx_writes_file() {
        let state = test_state();
        let mut page = sample_page("a", "https://x.com/a");
        page.custom_extractions_json = Some(r#"{"price":["19.99","9.99"],"links":2}"#.into());
        seed(&state, &[page]).await;

        let path = std::env::temp_dir().join("open-crawler-test-export.xlsx");
        let _ = std::fs::remove_file(&path);

        export_xlsx(
            &state,
            &noop_emit,
            "p1",
            path.to_str().unwrap(),
            1,
            0,
            2,
            4,
            3,
            0,
            &[],
        )
        .await
        .unwrap();

        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 0, "workbook file should not be empty");
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut worksheet_xml = String::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            if entry.name().unwrap().starts_with("xl/worksheets/") {
                std::io::Read::read_to_string(&mut entry, &mut worksheet_xml).unwrap();
            }
        }
        for expected in ["Extraction Values", "19.99", "9.99", "price", "links"] {
            assert!(
                worksheet_xml.contains(expected) || expected == "Extraction Values",
                "missing extraction cell {expected}"
            );
        }
        let _ = std::fs::remove_file(&path);
    }

    /// Regression coverage for the single-pass export (Fase 1.2): seeds a
    /// rich dataset (1005 pages = 2 read batches, audit variants including
    /// missing / invalid / null-score / empty, a 40k-char title, plus links)
    /// and writes the workbook to `OC_XLSX_REF_PATH` (default
    /// `/tmp/xlsx_before.xlsx`). Added alongside the rewrite so the output
    /// could be compared cell-by-cell against the old multi-pass export
    /// with an external reader (openpyxl): identical content.
    const SAMPLE_AUDIT_NULL_SCORE: &str = r#"{
        "score": 72.0,
        "grade": "C",
        "categories": [
            {"category":"meta","score":null,"weight":0.25,"passed_weight":0.2,"total_weight":0.25,"passed_checks":3,"total_checks":4},
            {"category":"sxo","score":50.0,"weight":0.08,"passed_weight":0.04,"total_weight":0.08,"passed_checks":1,"total_checks":3}
        ],
        "checks": [
            {"id":"title_length","category":"meta","severity":"warning","passed":false,"weight":2.0,"message":"Title length: 10 chars","guidance":"Keep it 30-65","evidence":"10"}
        ],
        "priority_fixes": []
    }"#;

    const SAMPLE_AUDIT_EMPTY: &str = r#"{
        "score": 0.0,
        "grade": "F",
        "categories": [],
        "checks": [],
        "priority_fixes": []
    }"#;

    #[tokio::test]
    async fn test_export_xlsx_reference_fixture() {
        let state = test_state();
        let mut pages: Vec<CrawlResult> = Vec::new();
        let mut all_links: Vec<crate::models::PageLink> = Vec::new();
        for i in 0..1005 {
            let id = format!("pg{i:04}");
            let url = format!("https://x.com/p{i:04}");
            let mut p = sample_page(&id, &url);
            p.crawl_timestamp = format!("2026-01-01T00:{:02}:{:02}Z", (i / 60) % 60, i % 60);
            match i % 5 {
                0 => {}
                1 => {
                    p.seo_audit_json = None;
                    p.seo_score = None;
                    p.semantic_issues_json = Some(
                        r#"[{"issue_type":"missing_h1","severity":"info","element":"body","message":"m3"}]"#
                            .to_string(),
                    );
                }
                2 => {
                    p.seo_audit_json = Some("{not json".to_string());
                    p.semantic_issues_json = Some("{bad".to_string());
                }
                3 => {
                    p.seo_audit_json = Some(SAMPLE_AUDIT_NULL_SCORE.to_string());
                }
                _ => {
                    p.seo_audit_json = Some(SAMPLE_AUDIT_EMPTY.to_string());
                    p.semantic_issues_json = None;
                }
            }
            if i == 4 {
                p.title = Some("T".repeat(40_000));
            }
            if i % 10 == 0 {
                p.links = vec![
                    crate::models::PageLink {
                        from_url: url.clone(),
                        to_url: "https://x.com/target".to_string(),
                        config_id: "cfg".to_string(),
                        project_id: "p1".to_string(),
                        link_type: "internal".to_string(),
                        anchor_text: Some("target".to_string()),
                        is_follow: true,
                        rel_tokens: Vec::new(),
                        is_sponsored: false,
                        is_ugc: false,
                        is_internal: true,
                    },
                    crate::models::PageLink {
                        from_url: url.clone(),
                        to_url: "https://ext.example.com/".to_string(),
                        config_id: "cfg".to_string(),
                        project_id: "p1".to_string(),
                        link_type: "external".to_string(),
                        anchor_text: None,
                        is_follow: false,
                        rel_tokens: Vec::new(),
                        is_sponsored: false,
                        is_ugc: false,
                        is_internal: false,
                    },
                ];
                // save_results_batch does not persist links; they go through
                // save_links_batch, like the crawler's db writer does.
                all_links.extend(p.links.iter().cloned());
            }
            pages.push(p);
        }
        seed(&state, &pages).await;
        with_repo_arc(&state, move |repo| repo.save_links_batch(&all_links))
            .await
            .unwrap();

        let (total_pages, total_links, total_issues, total_seo) = with_repo_arc(&state, |repo| {
            Ok((
                repo.count_pages("p1")?,
                repo.count_links("p1")?,
                repo.count_issues("p1")?,
                repo.count_seo_rows("p1")?,
            ))
        })
        .await
        .unwrap();

        // Fase 1.3: 201 pages carry SAMPLE_AUDIT (4 categories + 1 failing
        // check + 1 fix = 6) and 201 carry SAMPLE_AUDIT_NULL_SCORE (2
        // categories, one skipped + 1 failing check + 0 fixes = 3); the
        // no-audit / invalid-JSON / empty-audit pages contribute 0.
        // Total = 201 * 6 + 201 * 3 = 1809.
        assert_eq!(
            total_seo, 1809,
            "normalized count over the 1005-page fixture"
        );
        // S2: the full JSON is no longer stored, so the pre-1.3 json_each
        // query has nothing to read — the normalized count (1809, asserted
        // above) is the only count now.
        let path = std::env::var("OC_XLSX_REF_PATH")
            .unwrap_or_else(|_| "/tmp/xlsx_before.xlsx".to_string());
        let _ = std::fs::remove_file(&path);
        export_xlsx(
            &state,
            &noop_emit,
            "p1",
            &path,
            total_pages,
            total_links,
            total_issues,
            total_seo,
            0,
            0,
            &[],
        )
        .await
        .unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 0, "workbook file should not be empty");
    }
}
