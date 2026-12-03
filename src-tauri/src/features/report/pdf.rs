//! PDF report builder (T29, T29b): white-label SEO report with printpdf 0.8.
//!
//! Pure function over gathered data — no DB, no Tauri state — so it is unit
//! testable without an `AppState`. Layout is deliberately simple: A4 pages,
//! one text section per visual line, word wrap from real font metrics.
//!
//! T29b notes:
//! - printpdf's built-in Helvetica writes raw UTF-8 bytes into a
//!   WinAnsi-encoded string, so every accented character came out as mojibake
//!   ("anÃ¡lisis"). The report therefore embeds DejaVu Sans (regular +
//!   bold, `src-tauri/assets/fonts/`, Bitstream Vera license) and writes text
//!   with `Op::WriteText`; embedded fonts carry a real ToUnicode CMap, so
//!   UTF-8 renders correctly. The fonts are stored as base64 text
//!   (`.ttf.b64`) because the push tooling only accepts UTF-8 files, and
//!   decoded at build time. If the embedded fonts ever fail to parse, the
//!   builder falls back to the built-in fonts (ASCII stays readable).
//! - printpdf 0.8 ships without the `png`/`jpeg` features, so `RawImage`
//!   could not decode any logo at all — the logo silently disappeared. The
//!   crate is now enabled with `features = ["png", "jpeg"]` (Cargo.toml).

use printpdf::{
    BuiltinFont, Color, FontId, Line, LinePoint, Mm, Op, ParsedFont, PdfDocument, PdfPage,
    PdfSaveOptions, Point, Polygon, Pt, RawImage, Rgb, TextItem, XObjectTransform,
};

use crate::crux::CruxRecord;
use crate::models::link_analysis::InternalLinking;
use crate::models::{HealthScore, SeoIssueCount, SeoOverview, WorstPage};

/// Everything the report needs, gathered by the command in one repo call.
pub struct ReportData {
    pub project_name: String,
    /// `YYYY-MM-DD` of the analysed crawl (latest snapshot, else project update).
    pub crawl_date: String,
    /// `"es"` or `"en"` — the language selected in the app; fixed labels and
    /// the work list follow it (the list itself is localized by the frontend,
    /// which owns the check translations).
    pub locale: String,
    pub agency_name: Option<String>,
    /// Hex `#RRGGBB`; `None` falls back to the app default blue.
    pub agency_color: Option<String>,
    /// Decoded logo bytes (PNG/JPG); `None` or undecodable means no logo.
    pub logo_bytes: Option<Vec<u8>>,
    pub health: HealthScore,
    pub overview: SeoOverview,
    pub worst_pages: Vec<WorstPage>,
    pub include_summary: bool,
    pub include_worklist: bool,
    pub include_top_urls: bool,
    /// Internal linking (F2-T01, T30): orphans, depth, PageRank, broken
    /// targets. `None` when the project has no crawled pages yet.
    pub internal_linking: Option<InternalLinking>,
    /// Core Web Vitals (F2-T02): cached CrUX field data per project origin
    /// plus the stored lab PageSpeed summary. `None` when neither exists —
    /// the export never calls the CrUX API, so without cached data the
    /// section reports "No configurado" instead of inventing numbers.
    pub cwv: Option<CwvSection>,
    /// Structured data (F2-T03) from the schema checks that exist in main.
    /// `None` when the audit never ran the `sxo` category.
    pub structured_data: Option<StructuredDataSection>,
    /// Security headers + compliance (F2-T04). `None` when the audit never
    /// ran the `security`/`compliance` categories.
    pub security: Option<SecuritySection>,
    /// Every failing check (F2-T06 annex), not just the top 15 of the
    /// work list. Empty when nothing fails (or the work list is off).
    pub all_issues: Vec<SeoIssueCount>,
    /// Comparison with the previous snapshot (F2-T07). `None` with fewer
    /// than two snapshots.
    pub snapshot_diff: Option<SnapshotDiffSection>,
}

/// Core Web Vitals section (F2-T02).
#[derive(Debug, Clone)]
pub struct CwvSection {
    /// One cached CrUX record per project origin that has fresh data
    /// (p75 LCP/INP/CLS, 28-day window, phones).
    pub origins: Vec<CruxRecord>,
    /// Pages with a stored lab PageSpeed score.
    pub pagespeed_pages: u32,
    /// Average stored lab score (0..100).
    pub pagespeed_avg: Option<f64>,
}

/// Structured data section (F2-T03): failing-page counts per schema check
/// that exists in main (`json_ld_valid`, `schema_completeness`,
/// `author_schema`, `freshness_dates`, `faq_accordion_without_schema`).
/// The finer T22 detail (broken blocks with line/column, unnamed
/// entities) is not in main yet and will enrich this section when T22
/// lands — the counts here never come from a fresh parse.
#[derive(Debug, Clone, Default)]
pub struct StructuredDataSection {
    pub audited_pages: u32,
    pub invalid_json_ld_pages: u32,
    pub incomplete_schema_pages: u32,
    pub missing_author_pages: u32,
    pub missing_freshness_pages: u32,
    pub faq_without_schema_pages: u32,
}

/// One check's failing-page count (F2-T04).
#[derive(Debug, Clone)]
pub struct CheckStatusRow {
    pub id: String,
    pub failing_pages: u32,
}

/// Security + compliance section (F2-T04): the 6 security header checks
/// and the 3 compliance checks, each with its failing-page count
/// (0 = the header/condition holds on every audited page).
#[derive(Debug, Clone, Default)]
pub struct SecuritySection {
    pub headers: Vec<CheckStatusRow>,
    pub compliance: Vec<CheckStatusRow>,
}

/// Snapshot comparison section (F2-T07): totals plus a 10-URL sample per
/// section (new / removed / changed) against the previous snapshot.
#[derive(Debug, Clone, Default)]
pub struct SnapshotDiffSection {
    pub before_time: String,
    pub after_time: String,
    pub new_count: u32,
    pub removed_count: u32,
    pub changed_count: u32,
    pub unchanged_count: u32,
    pub new_urls: Vec<String>,
    pub removed_urls: Vec<String>,
    pub changed_urls: Vec<String>,
}

const PAGE_W: f32 = 210.0;
const PAGE_H: f32 = 297.0;
const MARGIN: f32 = 18.0;
const BOTTOM: f32 = 16.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;
/// Millimetres per point.
const MM_PER_PT: f32 = 0.3528;

fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        icc_profile: None,
    }
}

const DARK: Rgb = Rgb {
    r: 0.12,
    g: 0.16,
    b: 0.23,
    icc_profile: None,
};
const MUTED: Rgb = Rgb {
    r: 0.42,
    g: 0.45,
    b: 0.50,
    icc_profile: None,
};
const LINE: Rgb = Rgb {
    r: 0.82,
    g: 0.84,
    b: 0.86,
    icc_profile: None,
};
const RED: Rgb = Rgb {
    r: 0.86,
    g: 0.15,
    b: 0.15,
    icc_profile: None,
};
const AMBER: Rgb = Rgb {
    r: 0.85,
    g: 0.47,
    b: 0.02,
    icc_profile: None,
};
const GREEN: Rgb = Rgb {
    r: 0.09,
    g: 0.64,
    b: 0.29,
    icc_profile: None,
};
const DEFAULT_ACCENT: Rgb = Rgb {
    r: 0.15,
    g: 0.39,
    b: 0.92,
    icc_profile: None,
};

/// Parses `#RRGGBB` (with or without `#`); anything else is the default blue.
fn parse_hex_color(raw: &str) -> Rgb {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.len() == 6 {
        let v = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        if let (Some(r), Some(g), Some(b)) = (v(0), v(2), v(4)) {
            return rgb(r, g, b);
        }
    }
    DEFAULT_ACCENT
}

fn band_color(band: &str) -> Rgb {
    match band {
        "excellent" => GREEN,
        "good" => DEFAULT_ACCENT,
        "fair" => AMBER,
        _ => RED,
    }
}

/// Fixed labels of the report, in the app's selected language.
#[derive(Debug, Clone, Copy)]
struct Strings {
    title: &'static str,
    date_label: &'static str,
    health_score: &'static str,
    version_label: &'static str,
    no_pages: &'static str,
    generated_by: &'static str,
    summary: &'static str,
    audited_label: &'static str,
    of_word: &'static str,
    avg_label: &'static str,
    grade_word: &'static str,
    errors_label: &'static str,
    warnings_label: &'static str,
    distribution: &'static str,
    worklist: &'static str,
    worklist_note: &'static str,
    pages_label: &'static str,
    impact_label: &'static str,
    worst_urls: &'static str,
    errors_word: &'static str,
    page_word: &'static str,
    band_excellent: &'static str,
    band_good: &'static str,
    band_fair: &'static str,
    band_poor: &'static str,
    sev_error: &'static str,
    sev_warning: &'static str,
    sev_info: &'static str,
    clean_word: &'static str,
    warnings_only: &'static str,
    with_errors: &'static str,
    pages_audited: &'static str,
    avg_score_label: &'static str,
    // Fase 2 sections.
    not_configured: &'static str,
    internal_linking: &'static str,
    orphans_label: &'static str,
    depth_label: &'static str,
    pagerank_label: &'static str,
    broken_label: &'static str,
    cwv: &'static str,
    cwv_field: &'static str,
    cwv_lab: &'static str,
    structured: &'static str,
    security_title: &'static str,
    annex: &'static str,
    snapshot_diff: &'static str,
    new_label: &'static str,
    removed_label: &'static str,
    changed_label: &'static str,
    unchanged_label: &'static str,
    verdict_good: &'static str,
    verdict_needs_improvement: &'static str,
    verdict_poor: &'static str,
    unreachable_label: &'static str,
    links_label: &'static str,
}

fn strings(locale: &str) -> Strings {
    if locale == "en" {
        Strings {
            title: "SEO Report",
            date_label: "Analysis date",
            health_score: "Health Score",
            version_label: "Version",
            no_pages: "No pages audited yet.",
            generated_by: "Generated by OpenCrawler",
            summary: "Summary",
            audited_label: "Pages audited",
            of_word: "of",
            avg_label: "Average score",
            grade_word: "grade",
            errors_label: "Errors",
            warnings_label: "Warnings",
            distribution: "Score by category",
            worklist: "Prioritized work list",
            worklist_note:
                "Ordered by impact: affected pages × severity weight (error 3, warning 2, info 1).",
            pages_label: "Pages",
            impact_label: "Impact",
            worst_urls: "Worst URLs",
            errors_word: "errors",
            page_word: "Page",
            band_excellent: "Excellent",
            band_good: "Good",
            band_fair: "Fair",
            band_poor: "Poor",
            sev_error: "ERROR",
            sev_warning: "WARNING",
            sev_info: "INFO",
            clean_word: "clean",
            warnings_only: "warnings only",
            with_errors: "with errors",
            pages_audited: "pages audited",
            avg_score_label: "average score",
            not_configured: "Not configured",
            internal_linking: "Internal linking",
            orphans_label: "Orphan pages",
            depth_label: "Depth",
            pagerank_label: "Internal PageRank (top)",
            broken_label: "Broken internal links",
            cwv: "Core Web Vitals",
            cwv_field: "Field data (CrUX, 28 days)",
            cwv_lab: "Lab data (PageSpeed)",
            structured: "Structured data",
            security_title: "Security & compliance",
            annex: "Appendix: all issues",
            snapshot_diff: "Comparison with the previous snapshot",
            new_label: "New",
            removed_label: "Removed",
            changed_label: "Changed",
            unchanged_label: "Unchanged",
            verdict_good: "Good",
            verdict_needs_improvement: "Needs improvement",
            verdict_poor: "Poor",
            unreachable_label: "Unreachable",
            links_label: "links",
        }
    } else {
        Strings {
            title: "Informe SEO",
            date_label: "Fecha del análisis",
            health_score: "Health Score",
            version_label: "Versión",
            no_pages: "Sin páginas auditadas todavía.",
            generated_by: "Generado por OpenCrawler",
            summary: "Resumen",
            audited_label: "Páginas auditadas",
            of_word: "de",
            avg_label: "Puntuación media",
            grade_word: "nota",
            errors_label: "Errores",
            warnings_label: "Avisos",
            distribution: "Distribución por categoría",
            worklist: "Lista de trabajo priorizada",
            worklist_note: "Ordenada por impacto: páginas afectadas × peso de severidad (error 3, aviso 2, info 1).",
            pages_label: "Páginas",
            impact_label: "Impacto",
            worst_urls: "Peores URLs",
            errors_word: "errores",
            page_word: "Página",
            band_excellent: "Excelente",
            band_good: "Bueno",
            band_fair: "Aceptable",
            band_poor: "Débil",
            sev_error: "ERROR",
            sev_warning: "AVISO",
            sev_info: "INFO",
            clean_word: "limpias",
            warnings_only: "solo avisos",
            with_errors: "con errores",
            pages_audited: "páginas auditadas",
            avg_score_label: "puntuación media",
            not_configured: "No configurado",
            internal_linking: "Enlaces internos",
            orphans_label: "Páginas huérfanas",
            depth_label: "Profundidad",
            pagerank_label: "PageRank interno (top)",
            broken_label: "Enlaces internos rotos",
            cwv: "Core Web Vitals",
            cwv_field: "Datos de campo (CrUX, 28 días)",
            cwv_lab: "Datos de laboratorio (PageSpeed)",
            structured: "Datos estructurados",
            security_title: "Seguridad y cumplimiento",
            annex: "Anexo: todos los issues",
            snapshot_diff: "Comparativa con el snapshot anterior",
            new_label: "Nuevas",
            removed_label: "Eliminadas",
            changed_label: "Cambiadas",
            unchanged_label: "Sin cambios",
            verdict_good: "Bueno",
            verdict_needs_improvement: "Necesita mejora",
            verdict_poor: "Pobre",
            unreachable_label: "No alcanzables",
            links_label: "enlaces",
        }
    }
}

fn band_label<'a>(band: &str, s: &'a Strings) -> &'a str {
    match band {
        "excellent" => s.band_excellent,
        "good" => s.band_good,
        "fair" => s.band_fair,
        _ => s.band_poor,
    }
}

fn severity_label<'a>(severity: &str, s: &'a Strings) -> &'a str {
    match severity {
        "error" => s.sev_error,
        "warning" => s.sev_warning,
        _ => s.sev_info,
    }
}

fn severity_color(severity: &str) -> Rgb {
    match severity {
        "error" => RED,
        "warning" => AMBER,
        _ => DEFAULT_ACCENT,
    }
}

/// CrUX field-data verdicts (F2-T02, umbrales T31): LCP < 2500 ms,
/// INP < 200 ms, CLS < 0.1 = bueno; LCP < 4000, INP < 500, CLS < 0.25 =
/// necesita mejora; el resto, pobre.
fn cwv_verdict_lcp(ms: u32, s: &Strings) -> &str {
    if ms < 2500 {
        s.verdict_good
    } else if ms < 4000 {
        s.verdict_needs_improvement
    } else {
        s.verdict_poor
    }
}

fn cwv_verdict_inp(ms: u32, s: &Strings) -> &str {
    if ms < 200 {
        s.verdict_good
    } else if ms < 500 {
        s.verdict_needs_improvement
    } else {
        s.verdict_poor
    }
}

fn cwv_verdict_cls(cls: f64, s: &Strings) -> &str {
    if cls < 0.1 {
        s.verdict_good
    } else if cls < 0.25 {
        s.verdict_needs_improvement
    } else {
        s.verdict_poor
    }
}

/// DejaVu Sans, embedded so accented text renders on every platform.
/// The TTFs live in the repo as base64 text (`.ttf.b64`): the push tooling
/// only handles UTF-8 files, so raw binaries cannot be committed through
/// it. Decoded at report-build time; a bad payload falls back to the
/// built-in Helvetica faces (which mojibake, but never crash the report).
/// License: Bitstream Vera — see `src-tauri/assets/fonts/LICENSE`.
const FONT_REGULAR_B64: &str = include_str!("../../../assets/fonts/DejaVuSans.ttf.b64");
const FONT_BOLD_B64: &str = include_str!("../../../assets/fonts/DejaVuSans-Bold.ttf.b64");

fn decode_font(b64: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .ok()
}

/// One report typeface: embedded when the TTF parsed, built-in otherwise.
/// `Copy` is impossible here: printpdf's `FontId` wraps a `String`.
#[derive(Clone)]
enum Face<'a> {
    Embedded { parsed: &'a ParsedFont, id: FontId },
    Builtin(BuiltinFont),
}

#[derive(Clone)]
struct Fonts<'a> {
    regular: Face<'a>,
    bold: Face<'a>,
}

impl<'a> Fonts<'a> {
    fn builtin() -> Self {
        Self {
            regular: Face::Builtin(BuiltinFont::Helvetica),
            bold: Face::Builtin(BuiltinFont::HelveticaBold),
        }
    }
}

impl Face<'_> {
    /// Exact advance width of `text` in points at `size`, from the font's
    /// own glyph metrics (embedded faces). The built-in fallback reuses the
    /// old Helvetica heuristic.
    fn width_pt(&self, text: &str, size: f32, bold: bool) -> f32 {
        match self {
            Face::Embedded { parsed, .. } => {
                let upm = parsed.font_metrics.units_per_em as f32;
                let mut w = 0.0;
                for ch in text.chars() {
                    match parsed
                        .lookup_glyph_index(ch as u32)
                        .and_then(|g| parsed.get_glyph_size(g))
                    {
                        Some((advance, _)) => w += advance as f32 / upm * size,
                        // No glyph record for this char. Glyphs without
                        // outlines — notably the space — have no record in
                        // `glyph_records_decoded` even though they have a
                        // real advance; printpdf knows the space width
                        // separately. Anything else truly missing (e.g. an
                        // emoji) gets a wide slot so wrapping stays
                        // conservative.
                        None => {
                            if ch == ' ' {
                                match parsed.get_space_width() {
                                    Some(sw) => w += sw as f32 / upm * size,
                                    None => w += 0.3 * size,
                                }
                            } else {
                                w += 0.6 * size;
                            }
                        }
                    }
                }
                w
            }
            Face::Builtin(_) => est_width_pt(text, size, bold),
        }
    }
}

/// Estimated width of `text` in points for Helvetica at `size`.
/// Narrow glyphs count less, wide glyphs more; the estimate is conservative.
/// Only used when the embedded fonts are unavailable.
fn est_width_pt(text: &str, size: f32, bold: bool) -> f32 {
    let base = if bold { 0.55 } else { 0.50 };
    let mut w = 0.0;
    for ch in text.chars() {
        let f = match ch {
            'i' | 'l' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | ' ' => 0.28,
            'm' | 'w' | 'M' | 'W' | '%' => 0.80,
            _ => base,
        };
        w += f * size;
    }
    w
}

/// Line height in mm for a font size in pt.
fn lh(size: f32) -> f32 {
    size * 1.3 * MM_PER_PT
}

struct Builder<'a> {
    pages: Vec<PdfPage>,
    ops: Vec<Op>,
    /// Baseline of the next line, in mm from the bottom of the page.
    y: f32,
    page_no: usize,
    fonts: Fonts<'a>,
    strings: Strings,
    /// Project name, printed in every footer (F1-T06).
    project: String,
}

impl<'a> Builder<'a> {
    fn new(fonts: Fonts<'a>, strings: Strings, project: &str) -> Self {
        Self {
            pages: Vec::new(),
            ops: Vec::new(),
            y: PAGE_H - MARGIN,
            page_no: 1,
            fonts,
            strings,
            project: project.to_string(),
        }
    }

    fn face(&self, bold: bool) -> Face<'a> {
        if bold {
            self.fonts.bold.clone()
        } else {
            self.fonts.regular.clone()
        }
    }

    fn width_pt(&self, text: &str, size: f32, bold: bool) -> f32 {
        self.face(bold).width_pt(text, size, bold)
    }

    /// Splits `text` into lines that fit `width_mm` at `size`. Long unbroken
    /// tokens (URLs) are hard-split by character count.
    fn wrap(&self, text: &str, width_mm: f32, size: f32, bold: bool) -> Vec<String> {
        let max_pt = width_mm / MM_PER_PT;
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        for word in text.split(' ') {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if self.width_pt(&candidate, size, bold) <= max_pt {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            // The word alone may still be too long: hard-split it.
            let mut rest = word.to_string();
            while self.width_pt(&rest, size, bold) > max_pt && !rest.is_empty() {
                let approx = (max_pt / (0.50 * size)) as usize;
                let take = approx.max(1).min(rest.chars().count());
                let cut: String = rest.chars().take(take).collect();
                lines.push(cut.clone());
                rest = rest.chars().skip(take).collect();
            }
            current = rest;
        }
        if !current.is_empty() {
            lines.push(current);
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    /// Finishes the current page (footer included) and starts a fresh one.
    fn close_page(&mut self) {
        let footer_y = 10.0;
        // F1-T06: every page carries the project name and its number.
        self.text_at(
            MARGIN,
            footer_y,
            8.0,
            false,
            MUTED,
            &format!("OpenCrawler · {}", self.project),
        );
        let num = format!("{} {}", self.strings.page_word, self.page_no);
        let x = PAGE_W - MARGIN - self.width_pt(&num, 8.0, false) * MM_PER_PT;
        self.text_at(MARGIN.max(x), footer_y, 8.0, false, MUTED, &num);
        let ops = std::mem::take(&mut self.ops);
        self.pages.push(PdfPage::new(Mm(PAGE_W), Mm(PAGE_H), ops));
        self.y = PAGE_H - MARGIN;
        self.page_no += 1;
    }

    fn finish(mut self) -> Vec<PdfPage> {
        self.close_page();
        self.pages
    }

    /// Starts a new page unless `need` mm fit below the cursor.
    fn ensure(&mut self, need: f32) {
        if self.y - need < BOTTOM {
            self.close_page();
        }
    }

    fn text_at(&mut self, x: f32, y: f32, size: f32, bold: bool, color: Rgb, s: &str) {
        self.ops.push(Op::StartTextSection);
        self.ops.push(Op::SetTextCursor {
            pos: Point::new(Mm(x), Mm(y)),
        });
        match self.face(bold) {
            Face::Embedded { id, .. } => {
                self.ops.push(Op::SetFontSize {
                    size: Pt(size),
                    font: id.clone(),
                });
                self.ops.push(Op::SetLineHeight {
                    lh: Pt(size * 1.25),
                });
                self.ops.push(Op::SetFillColor {
                    col: Color::Rgb(color),
                });
                self.ops.push(Op::WriteText {
                    items: vec![TextItem::Text(s.to_string())],
                    font: id,
                });
            }
            Face::Builtin(font) => {
                self.ops.push(Op::SetFontSizeBuiltinFont {
                    size: Pt(size),
                    font,
                });
                self.ops.push(Op::SetLineHeight {
                    lh: Pt(size * 1.25),
                });
                self.ops.push(Op::SetFillColor {
                    col: Color::Rgb(color),
                });
                self.ops.push(Op::WriteTextBuiltinFont {
                    items: vec![TextItem::Text(s.to_string())],
                    font,
                });
            }
        }
        self.ops.push(Op::EndTextSection);
    }

    /// Writes one line at the cursor and advances it.
    fn line(&mut self, size: f32, bold: bool, color: Rgb, s: &str) {
        self.text_at(MARGIN, self.y, size, bold, color, s);
        self.y -= lh(size);
    }

    /// Writes a wrapped paragraph at the cursor and advances past it.
    fn para(&mut self, width: f32, size: f32, bold: bool, color: Rgb, text: &str) {
        for l in self.wrap(text, width, size, bold) {
            self.text_at(MARGIN, self.y, size, bold, color.clone(), &l);
            self.y -= lh(size);
        }
    }

    /// Horizontal rule at the cursor, then a small gap.
    fn rule(&mut self) {
        self.ops.push(Op::SetOutlineColor {
            col: Color::Rgb(LINE),
        });
        self.ops.push(Op::SetOutlineThickness { pt: Pt(0.6) });
        self.ops.push(Op::DrawLine {
            line: Line {
                points: vec![
                    LinePoint {
                        p: Point::new(Mm(MARGIN), Mm(self.y)),
                        bezier: false,
                    },
                    LinePoint {
                        p: Point::new(Mm(MARGIN + CONTENT_W), Mm(self.y)),
                        bezier: false,
                    },
                ],
                is_closed: false,
            },
        });
        self.y -= 4.0;
    }

    /// Filled rectangle; `y_top` is the top edge, in mm from the bottom.
    fn rect(&mut self, x: f32, y_top: f32, w: f32, h: f32, color: Rgb) {
        self.ops.push(Op::SetFillColor {
            col: Color::Rgb(color),
        });
        let poly: Polygon = [
            (Point::new(Mm(x), Mm(y_top - h)), false),
            (Point::new(Mm(x + w), Mm(y_top - h)), false),
            (Point::new(Mm(x + w), Mm(y_top)), false),
            (Point::new(Mm(x), Mm(y_top)), false),
        ]
        .into_iter()
        .collect();
        self.ops.push(Op::DrawPolygon { polygon: poly });
    }

    fn gap(&mut self, mm: f32) {
        self.y -= mm;
    }

    fn heading(&mut self, title: &str) {
        self.ensure(22.0);
        self.gap(4.0);
        self.text_at(MARGIN, self.y, 15.0, true, DARK, title);
        self.y -= lh(15.0) + 1.0;
        self.rule();
        self.gap(2.0);
    }
}

/// Builds the full report PDF and returns its bytes.
pub fn build_report_pdf(data: &ReportData) -> Vec<u8> {
    let s = strings(&data.locale);
    let mut doc = PdfDocument::new(s.title);

    // Fonts first: the ids must exist before any page op references them.
    let mut warnings = Vec::new();
    let regular_bytes = decode_font(FONT_REGULAR_B64);
    let bold_bytes = decode_font(FONT_BOLD_B64);
    let regular_parsed = regular_bytes
        .as_ref()
        .and_then(|b| ParsedFont::from_bytes(b, 0, &mut warnings));
    let bold_parsed = bold_bytes
        .as_ref()
        .and_then(|b| ParsedFont::from_bytes(b, 0, &mut warnings));
    let fonts = match (&regular_parsed, &bold_parsed) {
        (Some(regular), Some(bold)) => Fonts {
            regular: Face::Embedded {
                parsed: regular,
                id: doc.add_font(regular),
            },
            bold: Face::Embedded {
                parsed: bold,
                id: doc.add_font(bold),
            },
        },
        _ => Fonts::builtin(),
    };

    // Logo first: the image id must exist before the page ops reference it.
    let logo_id = data.logo_bytes.as_ref().and_then(|bytes| {
        let mut warnings = Vec::new();
        RawImage::decode_from_bytes(bytes, &mut warnings)
            .ok()
            .map(|image| (doc.add_image(&image), image.width, image.height))
    });

    let accent = data
        .agency_color
        .as_ref()
        .map(|c| parse_hex_color(c))
        .unwrap_or(DEFAULT_ACCENT);

    let mut b = Builder::new(fonts, s, &data.project_name);

    // ---- Cover ----
    if let Some((id, w_px, h_px)) = logo_id {
        let target_w_mm = 45.0;
        let dpi = w_px as f32 * 25.4 / target_w_mm;
        let h_mm = h_px as f32 * 25.4 / dpi;
        b.ops.push(Op::UseXobject {
            id,
            transform: XObjectTransform {
                translate_x: Some(Pt(MARGIN / MM_PER_PT)),
                translate_y: Some(Pt((b.y - h_mm) / MM_PER_PT)),
                rotate: None,
                scale_x: None,
                scale_y: None,
                dpi: Some(dpi),
            },
        });
        b.y -= h_mm + 8.0;
    }
    if let Some(name) = &data.agency_name {
        b.line(11.0, true, accent.clone(), name);
        b.gap(2.0);
    }
    b.line(26.0, true, DARK, s.title);
    b.gap(2.0);
    b.line(13.0, false, DARK, &data.project_name);
    b.line(
        10.0,
        false,
        MUTED,
        &format!("{}: {}", s.date_label, data.crawl_date),
    );
    b.gap(4.0);
    b.rule();

    match data.health.score {
        Some(score) => {
            let band = data.health.band.clone().unwrap_or_default();
            let color = band_color(&band);
            b.gap(6.0);
            b.line(11.0, false, MUTED, s.health_score);
            // The 40pt figure ascends ~13mm above its baseline; without this
            // gap it overlaps the "Health Score" label above it.
            b.gap(9.0);
            b.text_at(
                MARGIN,
                b.y,
                40.0,
                true,
                color.clone(),
                &format!("{score:.1}"),
            );
            let label = band_label(&band, &s);
            let x = MARGIN + b.width_pt(&format!("{score:.1}"), 40.0, true) * MM_PER_PT + 4.0;
            b.text_at(x, b.y + 4.0, 14.0, true, color, label);
            b.y -= lh(40.0) + 2.0;
            b.line(
                10.5,
                false,
                DARK,
                &format!(
                    "{} {} · {} {} · {} {}",
                    data.health.clean_pages,
                    s.clean_word,
                    data.health.pages_with_warnings_only,
                    s.warnings_only,
                    data.health.pages_with_errors,
                    s.with_errors
                ),
            );
            if let Some(avg) = data.overview.avg_score {
                b.line(
                    10.5,
                    false,
                    MUTED,
                    &format!(
                        "{} {} · {} {:.1}",
                        data.overview.audited_pages, s.pages_audited, s.avg_score_label, avg
                    ),
                );
            }
        }
        None => {
            b.gap(6.0);
            b.line(12.0, false, MUTED, s.no_pages);
        }
    }
    b.gap(8.0);
    b.line(9.0, false, MUTED, s.generated_by);
    // F1-T01: app version on the cover (same line as the HTML renderer).
    b.line(
        9.0,
        false,
        MUTED,
        &format!("{} {}", s.version_label, env!("CARGO_PKG_VERSION")),
    );

    // ---- Summary ----
    if data.include_summary && data.overview.audited_pages > 0 {
        b.heading(s.summary);
        b.line(
            10.5,
            false,
            DARK,
            &format!(
                "{}: {} {} {}",
                s.audited_label, data.overview.audited_pages, s.of_word, data.overview.total_pages
            ),
        );
        if let (Some(avg), Some(grade)) = (data.overview.avg_score, &data.overview.avg_grade) {
            b.line(
                10.5,
                false,
                DARK,
                &format!("{}: {avg:.1} ({} {grade})", s.avg_label, s.grade_word),
            );
        }
        let errors: u32 = data
            .overview
            .top_issues
            .iter()
            .filter(|i| i.severity == "error")
            .map(|i| i.occurrences)
            .sum();
        let warnings: u32 = data
            .overview
            .top_issues
            .iter()
            .filter(|i| i.severity == "warning")
            .map(|i| i.occurrences)
            .sum();
        b.line(
            10.5,
            false,
            DARK,
            &format!(
                "{}: {errors} · {}: {warnings}",
                s.errors_label, s.warnings_label
            ),
        );
        b.gap(4.0);
        if !data.overview.category_averages.is_empty() {
            b.line(12.0, true, DARK, s.distribution);
            b.gap(2.0);
            let mut cats = data.overview.category_averages.clone();
            cats.sort_by(|a, c| {
                c.avg_score
                    .partial_cmp(&a.avg_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for cat in cats {
                b.ensure(8.0);
                b.text_at(MARGIN, b.y, 10.0, false, DARK, &cat.category);
                let bar_x = MARGIN + 48.0;
                let bar_w = (105.0 * (cat.avg_score / 100.0).clamp(0.0, 1.0)) as f32;
                b.rect(bar_x, b.y + 3.5, bar_w.max(1.0), 4.0, accent.clone());
                let val = format!("{:.0}", cat.avg_score);
                b.text_at(bar_x + 108.0, b.y, 10.0, false, DARK, &val);
                b.y -= lh(10.0) + 1.0;
            }
        }
    }

    // ---- Work list (T28 impact order) ----
    if data.include_worklist && !data.overview.top_issues.is_empty() {
        b.heading(s.worklist);
        b.para(CONTENT_W, 10.0, false, MUTED, s.worklist_note);
        b.gap(3.0);
        for issue in data.overview.top_issues.iter().take(15) {
            b.ensure(26.0);
            let tag = severity_label(&issue.severity, &s);
            let color = severity_color(&issue.severity);
            b.text_at(MARGIN, b.y, 10.5, true, color, &format!("[{tag}]"));
            let tag_w = b.width_pt(&format!("[{tag}]"), 10.5, true) * MM_PER_PT + 3.0;
            b.text_at(MARGIN + tag_w, b.y, 10.5, true, DARK, &issue.id);
            b.y -= lh(10.5);
            b.para(CONTENT_W, 10.5, false, DARK, &issue.message);
            b.line(
                10.0,
                false,
                MUTED,
                &format!(
                    "{}: {} · {}: {}",
                    s.pages_label, issue.occurrences, s.impact_label, issue.impact_score
                ),
            );
            if !issue.guidance.is_empty() {
                b.para(CONTENT_W, 10.0, false, MUTED, &issue.guidance);
            }
            b.gap(3.0);
        }
    }

    // ---- Worst URLs ----
    if data.include_top_urls && !data.worst_pages.is_empty() {
        b.heading(s.worst_urls);
        for page in data.worst_pages.iter().take(10) {
            b.ensure(13.0);
            let color = if page.score < 50.0 {
                RED
            } else if page.score < 70.0 {
                AMBER
            } else {
                GREEN
            };
            b.text_at(
                MARGIN,
                b.y,
                11.0,
                true,
                color,
                &format!("{:.0}", page.score),
            );
            let err = format!("{} {}", page.errors, s.errors_word);
            let err_x = PAGE_W - MARGIN - b.width_pt(&err, 10.0, false) * MM_PER_PT;
            b.text_at(err_x, b.y, 10.0, false, MUTED, &err);
            for l in b.wrap(&page.url, 128.0, 10.0, false) {
                b.text_at(MARGIN + 14.0, b.y, 10.0, false, DARK, &l);
                b.y -= lh(10.0);
            }
            b.gap(1.5);
        }
    }

    // ---- Internal linking (F2-T01) ----
    if let Some(links) = &data.internal_linking {
        b.heading(s.internal_linking);
        b.line(
            10.5,
            false,
            DARK,
            &format!(
                "{}: {} · {}: {:.1} / {} · {}: {}",
                s.orphans_label,
                links.orphan_count,
                s.depth_label,
                links.avg_depth.unwrap_or(0.0),
                links.max_depth,
                s.unreachable_label,
                links.unreachable_pages
            ),
        );
        if !links.pagerank_top.is_empty() {
            b.gap(2.0);
            b.line(12.0, true, DARK, s.pagerank_label);
            for ranked in links.pagerank_top.iter().take(5) {
                b.ensure(8.0);
                b.line(
                    10.0,
                    false,
                    DARK,
                    &format!("{:.0} · {}", ranked.rank, ranked.url),
                );
            }
        }
        if !links.broken_links.is_empty() {
            b.gap(2.0);
            b.line(12.0, true, DARK, s.broken_label);
            for broken in links.broken_links.iter().take(10) {
                b.ensure(8.0);
                b.line(
                    10.0,
                    false,
                    DARK,
                    &format!(
                        "{} · {} {} · {}",
                        broken.status_code, broken.links, s.links_label, broken.url
                    ),
                );
            }
        }
        b.line(
            10.0,
            false,
            MUTED,
            &format!(
                "3xx: {} · 404: {}",
                links.links_to_redirects, links.links_to_404
            ),
        );
    }

    // ---- Core Web Vitals (F2-T02) ----
    b.heading(s.cwv);
    match &data.cwv {
        Some(cwv) => {
            if !cwv.origins.is_empty() {
                b.line(12.0, true, DARK, s.cwv_field);
            }
            for record in &cwv.origins {
                b.line(11.0, true, DARK, &record.origin);
                if let Some(lcp) = record.lcp_p75_ms {
                    b.line(
                        10.5,
                        false,
                        DARK,
                        &format!("LCP p75: {lcp} ms · {}", cwv_verdict_lcp(lcp, &s)),
                    );
                }
                if let Some(inp) = record.inp_p75_ms {
                    b.line(
                        10.5,
                        false,
                        DARK,
                        &format!("INP p75: {inp} ms · {}", cwv_verdict_inp(inp, &s)),
                    );
                }
                if let Some(cls) = record.cls_p75 {
                    b.line(
                        10.5,
                        false,
                        DARK,
                        &format!("CLS p75: {cls:.2} · {}", cwv_verdict_cls(cls, &s)),
                    );
                }
                b.gap(2.0);
            }
            if cwv.pagespeed_pages > 0 {
                b.line(
                    10.5,
                    false,
                    DARK,
                    &format!(
                        "{}: {} · {}",
                        s.cwv_lab,
                        cwv.pagespeed_pages,
                        cwv.pagespeed_avg
                            .map(|a| format!("{a:.0}"))
                            .unwrap_or_else(|| "—".to_string())
                    ),
                );
            }
        }
        None => {
            b.line(10.5, false, MUTED, s.not_configured);
        }
    }

    // ---- Structured data (F2-T03) ----
    b.heading(s.structured);
    match &data.structured_data {
        Some(sd) => {
            for (label, count) in [
                ("JSON-LD inválido", sd.invalid_json_ld_pages),
                ("Schema incompleto", sd.incomplete_schema_pages),
                ("Sin autor", sd.missing_author_pages),
                ("Sin fechas", sd.missing_freshness_pages),
                ("FAQ sin schema", sd.faq_without_schema_pages),
            ] {
                b.line(
                    10.5,
                    false,
                    DARK,
                    &format!(
                        "{label}: {count} {} {} {}",
                        s.of_word, sd.audited_pages, s.pages_label
                    ),
                );
            }
        }
        None => {
            b.line(10.5, false, MUTED, s.not_configured);
        }
    }

    // ---- Security & compliance (F2-T04) ----
    b.heading(s.security_title);
    match &data.security {
        Some(sec) => {
            for row in sec.headers.iter().chain(sec.compliance.iter()) {
                b.line(
                    10.5,
                    false,
                    DARK,
                    &format!("{}: {} {}", row.id, row.failing_pages, s.pages_label),
                );
            }
        }
        None => {
            b.line(10.5, false, MUTED, s.not_configured);
        }
    }

    // ---- Snapshot comparison (F2-T07) ----
    if let Some(diff) = &data.snapshot_diff {
        b.heading(s.snapshot_diff);
        b.line(
            10.5,
            false,
            DARK,
            &format!("{} → {}", diff.before_time, diff.after_time),
        );
        b.line(
            10.5,
            false,
            DARK,
            &format!(
                "{}: {} · {}: {} · {}: {} · {}: {}",
                s.new_label,
                diff.new_count,
                s.removed_label,
                diff.removed_count,
                s.changed_label,
                diff.changed_count,
                s.unchanged_label,
                diff.unchanged_count
            ),
        );
    }

    // ---- Appendix: all issues (F2-T06) ----
    if data.include_worklist && !data.all_issues.is_empty() {
        b.heading(s.annex);
        for issue in &data.all_issues {
            b.ensure(13.0);
            let tag = severity_label(&issue.severity, &s);
            let color = severity_color(&issue.severity);
            b.text_at(MARGIN, b.y, 10.5, true, color, &format!("[{tag}]"));
            let tag_w = b.width_pt(&format!("[{tag}]"), 10.5, true) * MM_PER_PT + 3.0;
            b.text_at(MARGIN + tag_w, b.y, 10.5, true, DARK, &issue.id);
            b.y -= lh(10.5);
            b.line(
                10.0,
                false,
                MUTED,
                &format!(
                    "{}: {} · {}: {}",
                    s.pages_label, issue.occurrences, s.impact_label, issue.impact_score
                ),
            );
            b.gap(1.5);
        }
    }

    let pages = b.finish();
    let mut warnings = Vec::new();
    doc.with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GradeCount, HealthPoint, SeoCategoryAvg, SeoIssueCount, SeoOverview};

    fn fixture() -> ReportData {
        ReportData {
            project_name: "Mi Sitio".to_string(),
            crawl_date: "2026-12-01".to_string(),
            locale: "es".to_string(),
            agency_name: Some("Agencia Demo".to_string()),
            agency_color: Some("#2563eb".to_string()),
            logo_bytes: None,
            health: HealthScore {
                score: Some(82.5),
                band: Some("good".to_string()),
                total_pages: 10,
                clean_pages: 7,
                pages_with_errors: 2,
                pages_with_warnings_only: 1,
                history: vec![HealthPoint {
                    snapshot_time: "2026-12-01T00:00:00Z".to_string(),
                    score: Some(80.0),
                }],
            },
            overview: SeoOverview {
                audited_pages: 10,
                total_pages: 12,
                avg_score: Some(74.2),
                avg_grade: Some("C".to_string()),
                grade_distribution: vec![GradeCount {
                    grade: "A".to_string(),
                    count: 3,
                }],
                category_averages: vec![
                    SeoCategoryAvg {
                        category: "meta".to_string(),
                        avg_score: 80.0,
                        pages: 10,
                    },
                    SeoCategoryAvg {
                        category: "technical".to_string(),
                        avg_score: 60.0,
                        pages: 10,
                    },
                ],
                top_issues: vec![SeoIssueCount {
                    id: "missing_title".to_string(),
                    category: "meta".to_string(),
                    severity: "error".to_string(),
                    occurrences: 2,
                    impact_score: 6,
                    message: "Falta el título".to_string(),
                    guidance: "Añade un <title> único de 30-65 caracteres.".to_string(),
                    evidence: None,
                    examples: Vec::new(),
                }],
                total_fixes: 2,
                link_checks: Vec::new(),
                link_score: None,
                link_grade: None,
            },
            worst_pages: vec![WorstPage {
                url: "https://example.com/mala".to_string(),
                score: 42.0,
                errors: 3,
            }],
            include_summary: true,
            include_worklist: true,
            include_top_urls: true,
            internal_linking: Some(crate::models::link_analysis::InternalLinking {
                total_internal_links: 42,
                urls_with_inlinks: 9,
                orphan_count: 1,
                orphans: vec![crate::models::link_analysis::OrphanPage {
                    url: "https://example.com/huerfana".to_string(),
                    score: Some(55.0),
                    status_code: Some(200),
                }],
                avg_depth: Some(1.8),
                max_depth: 3,
                unreachable_pages: 1,
                depth_distribution: vec![crate::models::link_analysis::DepthBucket {
                    depth: 0,
                    pages: 1,
                }],
                pagerank_top: vec![crate::models::link_analysis::RankedUrl {
                    url: "https://example.com/".to_string(),
                    rank: 100.0,
                    inlinks: 8,
                }],
                pagerank_bottom: vec![],
                generic_anchors: vec![],
                broken_links: vec![crate::models::link_analysis::BrokenInternalLink {
                    url: "https://example.com/rota".to_string(),
                    status_code: 404,
                    links: 2,
                }],
                links_to_redirects: 1,
                links_to_404: 2,
            }),
            cwv: Some(CwvSection {
                origins: vec![crate::crux::CruxRecord {
                    level: "origin".to_string(),
                    origin: "https://example.com".to_string(),
                    url: None,
                    lcp_p75_ms: Some(2200),
                    inp_p75_ms: Some(180),
                    cls_p75: Some(0.05),
                    collection_start: Some("2026-11-04".to_string()),
                    collection_end: Some("2026-12-01".to_string()),
                    cached: true,
                }],
                pagespeed_pages: 8,
                pagespeed_avg: Some(82.0),
            }),
            structured_data: Some(StructuredDataSection {
                audited_pages: 10,
                invalid_json_ld_pages: 1,
                incomplete_schema_pages: 2,
                missing_author_pages: 1,
                missing_freshness_pages: 3,
                faq_without_schema_pages: 0,
            }),
            security: Some(SecuritySection {
                headers: vec![CheckStatusRow {
                    id: "hsts_header".to_string(),
                    failing_pages: 2,
                }],
                compliance: vec![CheckStatusRow {
                    id: "privacy_policy_available".to_string(),
                    failing_pages: 0,
                }],
            }),
            all_issues: vec![
                SeoIssueCount {
                    id: "missing_title".to_string(),
                    category: "meta".to_string(),
                    severity: "error".to_string(),
                    occurrences: 2,
                    impact_score: 6,
                    message: "Falta el título".to_string(),
                    guidance: "Añade un <title> único de 30-65 caracteres.".to_string(),
                    evidence: None,
                    examples: Vec::new(),
                },
                SeoIssueCount {
                    id: "img_no_alt".to_string(),
                    category: "accessibility".to_string(),
                    severity: "warning".to_string(),
                    occurrences: 5,
                    impact_score: 10,
                    message: "Imágenes sin alt".to_string(),
                    guidance: "Añade alt descriptivo.".to_string(),
                    evidence: None,
                    examples: Vec::new(),
                },
            ],
            snapshot_diff: Some(SnapshotDiffSection {
                before_time: "2026-11-25".to_string(),
                after_time: "2026-12-01".to_string(),
                new_count: 2,
                removed_count: 1,
                changed_count: 3,
                unchanged_count: 4,
                new_urls: vec!["https://example.com/nueva".to_string()],
                removed_urls: vec!["https://example.com/vieja".to_string()],
                changed_urls: vec!["https://example.com/cambiada".to_string()],
            }),
        }
    }

    #[test]
    fn test_build_report_pdf_starts_with_pdf_header() {
        let bytes = build_report_pdf(&fixture());
        assert!(bytes.starts_with(b"%PDF-"), "not a PDF document");
        assert!(
            bytes.len() > 2000,
            "suspiciously small PDF: {}",
            bytes.len()
        );
    }

    #[test]
    fn test_build_report_pdf_without_data() {
        let mut data = fixture();
        data.health = HealthScore {
            score: None,
            band: None,
            total_pages: 0,
            clean_pages: 0,
            pages_with_errors: 0,
            pages_with_warnings_only: 0,
            history: Vec::new(),
        };
        data.overview = SeoOverview::default();
        data.worst_pages = Vec::new();
        data.agency_name = None;
        let bytes = build_report_pdf(&data);
        assert!(bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn test_build_report_pdf_ignores_bad_logo_bytes() {
        let mut data = fixture();
        data.logo_bytes = Some(vec![0, 1, 2, 3, 4, 5]);
        let bytes = build_report_pdf(&data);
        assert!(bytes.starts_with(b"%PDF-"));
    }

    /// A real PNG logo must land in the PDF as an image XObject (T29b: the
    /// `png` feature was off, so every logo silently disappeared).
    #[test]
    fn test_build_report_pdf_embeds_png_logo() {
        use base64::Engine;
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAFElEQVR4nGNUTX7NAANMDEgANwcASLQBe/ODbzkAAAAASUVORK5CYII=")
            .unwrap();
        let mut data = fixture();
        data.logo_bytes = Some(png);
        let bytes = build_report_pdf(&data);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(
            bytes.windows(6).any(|w| w == b"/Image"),
            "no image XObject in the PDF — the PNG logo was dropped"
        );
    }

    /// Same for a real JPEG logo (T29b: the `jpeg` feature was off too).
    #[test]
    fn test_build_report_pdf_embeds_jpeg_logo() {
        use base64::Engine;
        let jpg = base64::engine::general_purpose::STANDARD
            .decode("/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAMCAgMCAgMDAwMEAwMEBQgFBQQEBQoHBwYIDAoMDAsKCwsNDhIQDQ4RDgsLEBYQERMUFRUVDA8XGBYUGBIUFRT/2wBDAQMEBAUEBQkFBQkUDQsNFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBT/wAARCAAIAAgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDx+iiivyw/vM//2Q==")
            .unwrap();
        let mut data = fixture();
        data.logo_bytes = Some(jpg);
        let bytes = build_report_pdf(&data);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(
            bytes.windows(6).any(|w| w == b"/Image"),
            "no image XObject in the PDF — the JPEG logo was dropped"
        );
    }

    /// Exact advance widths from the embedded DejaVu font (T29b): the string
    /// the user saw as mojibake must measure like real text, not garbage.
    /// Reference: raw advance sum from the font's hmtx table, verified with
    /// fontTools (153.5pt at 10pt). PIL reports ~153.0pt — the small gap is
    /// kerning, which printpdf does not apply when writing text, so the raw
    /// sum is the right reference for wrapping.
    #[test]
    fn test_embedded_font_measures_accented_text() {
        let mut warnings = Vec::new();
        let bytes = decode_font(FONT_REGULAR_B64).expect("embedded font base64 must decode");
        let parsed = ParsedFont::from_bytes(&bytes, 0, &mut warnings)
            .expect("embedded DejaVuSans must parse");
        let face = Face::Embedded {
            parsed: &parsed,
            id: FontId("test".to_string()),
        };
        let w = face.width_pt("Fecha del análisis: 2026-12-02", 10.0, false);
        assert!(
            (w - 153.5).abs() < 2.0,
            "unexpected width for accented text: {w:.1}pt (expected ~153.5pt)"
        );
        // The accented glyph exists in the font (no fallback slot): 'á'
        // shares 'a' advance in DejaVu, so width alone cannot prove it.
        assert!(
            parsed.lookup_glyph_index('á' as u32).is_some(),
            "the font must contain the accented glyph"
        );
    }

    #[test]
    fn test_report_strings_follow_locale() {
        assert_eq!(strings("en").summary, "Summary");
        assert_eq!(strings("en").worklist, "Prioritized work list");
        assert_eq!(strings("en").worst_urls, "Worst URLs");
        assert_eq!(strings("es").summary, "Resumen");
        assert_eq!(strings("es").worklist, "Lista de trabajo priorizada");
        assert_eq!(
            strings("fr").summary,
            "Resumen",
            "unknown locale falls back to es"
        );
    }

    #[test]
    fn test_cwv_verdicts_follow_t31_thresholds() {
        let s = strings("es");
        assert_eq!(cwv_verdict_lcp(2400, &s), "Bueno");
        assert_eq!(cwv_verdict_lcp(3000, &s), "Necesita mejora");
        assert_eq!(cwv_verdict_lcp(4500, &s), "Pobre");
        assert_eq!(cwv_verdict_inp(150, &s), "Bueno");
        assert_eq!(cwv_verdict_inp(300, &s), "Necesita mejora");
        assert_eq!(cwv_verdict_inp(600, &s), "Pobre");
        assert_eq!(cwv_verdict_cls(0.05, &s), "Bueno");
        assert_eq!(cwv_verdict_cls(0.15, &s), "Necesita mejora");
        assert_eq!(cwv_verdict_cls(0.3, &s), "Pobre");
    }

    #[test]
    fn test_parse_hex_color() {
        let c = parse_hex_color("#2563eb");
        assert!((c.r - 0.145).abs() < 0.01);
        assert!((c.b - 0.918).abs() < 0.01);
        let fallback = parse_hex_color("nope");
        assert!((fallback.r - DEFAULT_ACCENT.r).abs() < f32::EPSILON);
    }

    #[test]
    fn test_wrap_text_breaks_long_urls() {
        let b = Builder::new(Fonts::builtin(), strings("es"), "Mi Sitio");
        let url =
            "https://example.com/una/ruta/muy/larga/que/no/cabe/en/una/sola/linea/del/informe";
        let lines = b.wrap(url, 60.0, 10.0, false);
        assert!(lines.len() > 1);
        for l in lines {
            assert!(b.width_pt(&l, 10.0, false) <= 60.0 / MM_PER_PT + 1.0);
        }
    }
}
