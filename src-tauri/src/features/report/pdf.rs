//! PDF report builder (T29): white-label SEO report with printpdf 0.8.
//!
//! Pure function over gathered data — no DB, no Tauri state — so it is unit
//! testable without an `AppState`. Layout is deliberately simple: A4 pages,
//! one text section per visual line, word wrap estimated from Helvetica
//! metrics (slightly conservative, so text never overflows the margin).

use printpdf::{
    BuiltinFont, Color, Line, LinePoint, Mm, Op, PdfDocument, PdfPage, PdfSaveOptions, Point,
    Polygon, Pt, RawImage, Rgb, TextItem, XObjectTransform,
};

use crate::models::{HealthScore, SeoOverview, WorstPage};

/// Everything the report needs, gathered by the command in one repo call.
pub struct ReportData {
    pub project_name: String,
    /// `YYYY-MM-DD` of the analysed crawl (latest snapshot, else project update).
    pub crawl_date: String,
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

fn band_label_es(band: &str) -> &'static str {
    match band {
        "excellent" => "Excelente",
        "good" => "Bueno",
        "fair" => "Aceptable",
        _ => "Débil",
    }
}

fn severity_label_es(severity: &str) -> &'static str {
    match severity {
        "error" => "ERROR",
        "warning" => "AVISO",
        _ => "INFO",
    }
}

fn severity_color(severity: &str) -> Rgb {
    match severity {
        "error" => RED,
        "warning" => AMBER,
        _ => DEFAULT_ACCENT,
    }
}

/// Estimated width of `text` in points for Helvetica at `size`.
/// Narrow glyphs count less, wide glyphs more; the estimate is conservative.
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

/// Splits `text` into lines that fit `width_mm` at `size`. Long unbroken
/// tokens (URLs) are hard-split by character count.
fn wrap_text(text: &str, width_mm: f32, size: f32, bold: bool) -> Vec<String> {
    let max_pt = width_mm / MM_PER_PT;
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if est_width_pt(&candidate, size, bold) <= max_pt {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        // The word alone may still be too long: hard-split it.
        let mut rest = word.to_string();
        while est_width_pt(&rest, size, bold) > max_pt && !rest.is_empty() {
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

/// Line height in mm for a font size in pt.
fn lh(size: f32) -> f32 {
    size * 1.3 * MM_PER_PT
}

struct Builder {
    pages: Vec<PdfPage>,
    ops: Vec<Op>,
    /// Baseline of the next line, in mm from the bottom of the page.
    y: f32,
    page_no: usize,
}

impl Builder {
    fn new() -> Self {
        Self {
            pages: Vec::new(),
            ops: Vec::new(),
            y: PAGE_H - MARGIN,
            page_no: 1,
        }
    }

    /// Finishes the current page (footer included) and starts a fresh one.
    fn close_page(&mut self) {
        let footer_y = 10.0;
        self.text_at(
            MARGIN,
            footer_y,
            8.0,
            false,
            MUTED,
            "OpenCrawler · Informe SEO",
        );
        let num = format!("Página {}", self.page_no);
        let x = PAGE_W - MARGIN - est_width_pt(&num, 8.0, false) * MM_PER_PT;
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
        let font = if bold {
            BuiltinFont::HelveticaBold
        } else {
            BuiltinFont::Helvetica
        };
        self.ops.push(Op::StartTextSection);
        self.ops.push(Op::SetTextCursor {
            pos: Point::new(Mm(x), Mm(y)),
        });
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
        self.ops.push(Op::EndTextSection);
    }

    /// Writes one line at the cursor and advances it.
    fn line(&mut self, size: f32, bold: bool, color: Rgb, s: &str) {
        self.text_at(MARGIN, self.y, size, bold, color, s);
        self.y -= lh(size);
    }

    /// Writes a wrapped paragraph at the cursor and advances past it.
    fn para(&mut self, width: f32, size: f32, bold: bool, color: Rgb, text: &str) {
        for l in wrap_text(text, width, size, bold) {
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
    let mut doc = PdfDocument::new("Informe SEO");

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

    let mut b = Builder::new();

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
    b.line(26.0, true, DARK, "Informe SEO");
    b.gap(2.0);
    b.line(13.0, false, DARK, &data.project_name);
    b.line(
        10.0,
        false,
        MUTED,
        &format!("Fecha del análisis: {}", data.crawl_date),
    );
    b.gap(4.0);
    b.rule();

    match data.health.score {
        Some(score) => {
            let band = data.health.band.clone().unwrap_or_default();
            let color = band_color(&band);
            b.gap(6.0);
            b.line(11.0, false, MUTED, "Health Score");
            b.text_at(
                MARGIN,
                b.y,
                40.0,
                true,
                color.clone(),
                &format!("{score:.1}"),
            );
            let label = band_label_es(&band);
            let x = MARGIN + est_width_pt(&format!("{score:.1}"), 40.0, true) * MM_PER_PT + 4.0;
            b.text_at(x, b.y + 4.0, 14.0, true, color, label);
            b.y -= lh(40.0) + 2.0;
            b.line(
                10.5,
                false,
                DARK,
                &format!(
                    "{} limpias · {} solo avisos · {} con errores",
                    data.health.clean_pages,
                    data.health.pages_with_warnings_only,
                    data.health.pages_with_errors
                ),
            );
            if let Some(avg) = data.overview.avg_score {
                b.line(
                    10.5,
                    false,
                    MUTED,
                    &format!(
                        "{} páginas auditadas · puntuación media {:.1}",
                        data.overview.audited_pages, avg
                    ),
                );
            }
        }
        None => {
            b.gap(6.0);
            b.line(12.0, false, MUTED, "Sin páginas auditadas todavía.");
        }
    }
    b.gap(8.0);
    b.line(9.0, false, MUTED, "Generado por OpenCrawler");

    // ---- Summary ----
    if data.include_summary && data.overview.audited_pages > 0 {
        b.heading("Resumen");
        b.line(
            10.5,
            false,
            DARK,
            &format!(
                "Páginas auditadas: {} de {}",
                data.overview.audited_pages, data.overview.total_pages
            ),
        );
        if let (Some(avg), Some(grade)) = (data.overview.avg_score, &data.overview.avg_grade) {
            b.line(
                10.5,
                false,
                DARK,
                &format!("Puntuación media: {avg:.1} (nota {grade})"),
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
            &format!("Errores: {errors} · Avisos: {warnings}"),
        );
        b.gap(4.0);
        if !data.overview.category_averages.is_empty() {
            b.line(12.0, true, DARK, "Distribución por categoría");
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
        b.heading("Lista de trabajo priorizada");
        b.para(
            CONTENT_W,
            10.0,
            false,
            MUTED,
            "Ordenada por impacto: páginas afectadas × peso de severidad (error 3, aviso 2, info 1).",
        );
        b.gap(3.0);
        for issue in data.overview.top_issues.iter().take(15) {
            b.ensure(26.0);
            let tag = severity_label_es(&issue.severity);
            let color = severity_color(&issue.severity);
            b.text_at(MARGIN, b.y, 10.5, true, color, &format!("[{tag}]"));
            let tag_w = est_width_pt(&format!("[{tag}]"), 10.5, true) * MM_PER_PT + 3.0;
            b.text_at(MARGIN + tag_w, b.y, 10.5, true, DARK, &issue.id);
            b.y -= lh(10.5);
            b.para(CONTENT_W, 10.5, false, DARK, &issue.message);
            b.line(
                10.0,
                false,
                MUTED,
                &format!(
                    "Páginas: {} · Impacto: {}",
                    issue.occurrences, issue.impact_score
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
        b.heading("Peores URLs");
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
            let err = format!("{} errores", page.errors);
            let err_x = PAGE_W - MARGIN - est_width_pt(&err, 10.0, false) * MM_PER_PT;
            b.text_at(err_x, b.y, 10.0, false, MUTED, &err);
            for l in wrap_text(&page.url, 128.0, 10.0, false) {
                b.text_at(MARGIN + 14.0, b.y, 10.0, false, DARK, &l);
                b.y -= lh(10.0);
            }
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
        let url =
            "https://example.com/una/ruta/muy/larga/que/no/cabe/en/una/sola/linea/del/informe";
        let lines = wrap_text(url, 60.0, 10.0, false);
        assert!(lines.len() > 1);
        for l in lines {
            assert!(est_width_pt(&l, 10.0, false) <= 60.0 / MM_PER_PT + 1.0);
        }
    }
}
