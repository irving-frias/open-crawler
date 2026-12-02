import { invoke } from '@tauri-apps/api/core';

export interface ReportOptions {
  include_summary: boolean;
  include_worklist: boolean;
  include_top_urls: boolean;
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
