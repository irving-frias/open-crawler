import { invoke } from '@tauri-apps/api/core';
import type {
  CustomExtraction,
  ExtractionProgress,
  ExtractionResultsPage,
  ExtractionRunResult,
  ExtractionValue,
  PageExtractionRun,
} from './types';

export function getCustomExtractions(projectId: string): Promise<CustomExtraction[]> {
  return invoke<CustomExtraction[]>('get_custom_extractions', { projectId });
}

export function saveCustomExtractions(
  projectId: string,
  rules: CustomExtraction[]
): Promise<CustomExtraction[]> {
  return invoke<CustomExtraction[]>('save_custom_extractions', { projectId, rules });
}

export function testCustomExtraction(
  rule: CustomExtraction,
  url: string
): Promise<ExtractionRunResult> {
  return invoke<ExtractionRunResult>('test_custom_extraction', { rule, url });
}

export function runPageCustomExtraction(
  pageId: string,
  rules?: CustomExtraction[],
  refresh = false,
  apply = false
): Promise<PageExtractionRun> {
  return invoke<PageExtractionRun>('run_page_custom_extraction', {
    pageId,
    rules: rules ?? null,
    refresh,
    apply,
  });
}

export function getCustomExtractionResults(
  projectId: string,
  ruleId: string,
  options: { search?: string; includeEmpty?: boolean; page?: number; pageSize?: number } = {}
): Promise<ExtractionResultsPage> {
  return invoke<ExtractionResultsPage>('get_custom_extraction_results', {
    projectId,
    ruleId,
    search: options.search || null,
    includeEmpty: options.includeEmpty ?? true,
    page: options.page ?? 1,
    pageSize: options.pageSize ?? 50,
  });
}

export function recomputeCustomExtractions(projectId: string): Promise<ExtractionProgress> {
  return invoke<ExtractionProgress>('recompute_custom_extractions', { projectId });
}

export function getCustomExtractionStatus(projectId: string): Promise<ExtractionProgress | null> {
  return invoke<ExtractionProgress | null>('get_custom_extraction_status', { projectId });
}

export function stopCustomExtractionRecompute(projectId: string): Promise<void> {
  return invoke<void>('stop_custom_extraction_recompute', { projectId });
}

/** Normalizes old scalar/null values without changing count into a list. */
export function extractionValues(value: ExtractionValue | undefined): string[] {
  if (Array.isArray(value)) return value.map(String);
  if (value === null || value === undefined) return [];
  return [String(value)];
}

export function parseExtractionGroups(
  json: string | null | undefined
): { name: string; value: ExtractionValue; values: string[] }[] {
  if (!json) return [];
  try {
    const parsed: unknown = JSON.parse(json);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return [];
    return Object.entries(parsed).map(([name, value]) => ({
      name,
      value: value as ExtractionValue,
      values: extractionValues(value as ExtractionValue),
    }));
  } catch {
    return [];
  }
}
