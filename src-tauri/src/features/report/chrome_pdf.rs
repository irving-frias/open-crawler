//! PDF rendering through system Chrome headless (Fase 1 del rediseño,
//! ADR-0002: HTML → PDF con Chrome como renderer principal).
//!
//! Chrome prints the semantic HTML from `html.rs` with `--print-to-pdf`,
//! `--export-tagged-pdf` (tagged PDF, the accessibility tree becomes the
//! structure tree) and `--generate-pdf-document-outline` (bookmarks from
//! the `h1`/`h2` headings). `--no-pdf-header-footer` keeps Chrome's own
//! date/URL header out — the footer comes from the `@page` margin boxes
//! in the stylesheet instead. `--timeout` + `--virtual-time-budget` bound
//! the run so a hung renderer cannot block the export forever.
//!
//! The caller (`commands.rs`) falls back to the printpdf builder when
//! this fails (no Chrome installed, non-zero exit, empty output), so a
//! failure here never loses the export — it only loses tagging and the
//! new structure.

use std::io::Write;
use std::process::Command;

use tempfile::Builder as TempBuilder;
use tracing::warn;

use crate::error::AppError;

/// Renders `html` to PDF bytes with system Chrome headless. Finds Chrome
/// first (same `find_chrome()` as the screenshot feature), so a missing
/// browser fails fast without touching the filesystem.
pub fn render_pdf_via_chrome(html: &str) -> Result<Vec<u8>, AppError> {
    let chrome = crate::crawler::screenshot::find_chrome()?;

    let mut html_file = TempBuilder::new()
        .suffix(".html")
        .tempfile()
        .map_err(|e| AppError::Crawl(format!("Failed to create temp HTML: {e}")))?;
    html_file
        .write_all(html.as_bytes())
        .map_err(|e| AppError::Crawl(format!("Failed to write temp HTML: {e}")))?;
    html_file
        .flush()
        .map_err(|e| AppError::Crawl(format!("Failed to flush temp HTML: {e}")))?;
    let html_path = html_file
        .path()
        .to_str()
        .ok_or_else(|| AppError::Crawl("Temp HTML path is not UTF-8".to_string()))?
        .to_string();

    let pdf_file = TempBuilder::new()
        .suffix(".pdf")
        .tempfile()
        .map_err(|e| AppError::Crawl(format!("Failed to create temp PDF: {e}")))?;
    let pdf_path = pdf_file
        .path()
        .to_str()
        .ok_or_else(|| AppError::Crawl("Temp PDF path is not UTF-8".to_string()))?
        .to_string();

    let mut command = Command::new(&chrome);
    command.args([
        "--headless",
        "--disable-gpu",
        "--timeout=30000",
        "--virtual-time-budget=10000",
        &format!("--print-to-pdf={pdf_path}"),
        "--export-tagged-pdf",
        "--generate-pdf-document-outline",
        "--no-pdf-header-footer",
        &format!("file://{html_path}"),
    ]);
    if let Some(flag) = crate::crawler::screenshot::chrome_no_sandbox_arg() {
        command.arg(flag);
    }
    let output = command
        .output()
        .map_err(|e| AppError::Crawl(format!("Failed to run Chrome: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        warn!("Chrome PDF stderr: {}", stderr);
        return Err(AppError::Crawl(format!(
            "Chrome exited with {}",
            output.status
        )));
    }

    let bytes = std::fs::read(&pdf_path)
        .map_err(|e| AppError::Crawl(format!("Failed to read Chrome PDF: {e}")))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(AppError::Crawl(
            "Chrome output is not a PDF document".to_string(),
        ));
    }
    Ok(bytes)
}
