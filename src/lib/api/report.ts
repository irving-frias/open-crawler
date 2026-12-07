import { invoke } from '@tauri-apps/api/core';
import { localizeSeoCheck } from '#lib/seo-checks.ts';
import type { SeoIssueCount } from './types';

export interface LocalizedReportIssue {
  id: string;
  message: string;
  guidance: string;
}

export interface ReportOptions {
  include_summary: boolean;
  include_worklist: boolean;
  include_top_urls: boolean;
  /** `"es"` or `"en"` — the language selected in the app. */
  locale: string;
  /** Work-list issues localized with the app's check translations (the DB
   * stores them in English). */
  localized_issues: LocalizedReportIssue[];
}

export interface ReportExportResult {
  path: string;
}

export function exportReportPdf(
  projectId: string,
  options: ReportOptions,
  filePath: string
): Promise<ReportExportResult> {
  return invoke<ReportExportResult>('export_report_pdf', { projectId, options, filePath });
}

/** Opens an exported report with the OS default handler. Done in the backend:
 * the `opener` plugin's `openPath` is limited by the capability scope, which
 * cannot cover the arbitrary folder picked in the save dialog. */
export function openReportPdf(path: string): Promise<void> {
  return invoke<void>('open_report_pdf', { path });
}

/** Localizes the work-list issues with the app's check translations, so the
 * PDF list follows the selected language instead of the stored English. */
export function localizeWorklistIssues(issues: SeoIssueCount[]): LocalizedReportIssue[] {
  return issues.map((issue) => {
    const localized = localizeSeoCheck(issue.id, issue.message, issue.guidance, issue.evidence);
    return { id: issue.id, message: localized.message, guidance: localized.guidance };
  });
}
