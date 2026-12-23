import { invoke } from '@tauri-apps/api/core';
import type {
  CrawlResult,
  FilterOptions,
  IssueCount,
  PageDetail,
  PaginatedResults,
  RecrawlProgress,
  SiteTreeFullNode,
  SiteTreeNode,
} from './types';

export interface GetResultsArgs {
  projectId: string;
  page: number;
  pageSize: number;
  semanticIssueType?: string | null;
  search?: string | null;
  statusFilter?: number[] | null;
  severityFilter?: string[] | null;
  domainFilter?: string | null;
  depthFilter?: number | null;
  missingTitle?: boolean | null;
  duplicateTitle?: boolean | null;
  noindexOnly?: boolean | null;
  is404?: boolean | null;
}

export function getResults(args: GetResultsArgs): Promise<PaginatedResults> {
  return invoke<PaginatedResults>('get_results', {
    projectId: args.projectId,
    page: args.page,
    pageSize: args.pageSize,
    semanticIssueType: args.semanticIssueType ?? null,
    search: args.search ?? null,
    statusFilter: args.statusFilter ?? null,
    severityFilter: args.severityFilter ?? null,
    domainFilter: args.domainFilter ?? null,
    depthFilter: args.depthFilter ?? null,
    missingTitle: args.missingTitle ?? null,
    duplicateTitle: args.duplicateTitle ?? null,
    noindexOnly: args.noindexOnly ?? null,
    is404: args.is404 ?? null,
  });
}

export function getFilterOptions(projectId: string): Promise<FilterOptions> {
  return invoke<FilterOptions>('get_filter_options', { projectId });
}

export function getPageDetail(pageId: string): Promise<PageDetail> {
  return invoke<PageDetail>('get_page_detail', { pageId });
}

export function getPageIdByUrl(projectId: string, url: string): Promise<string | null> {
  return invoke<string | null>('get_page_id_by_url', { projectId, url });
}

export function recrawlPage(pageId: string): Promise<CrawlResult> {
  return invoke<CrawlResult>('recrawl_page', { pageId });
}

export function countFailedPages(projectId: string): Promise<number> {
  return invoke<number>('count_failed_pages', { projectId });
}

export function startBulkRecrawl(
  projectId: string,
  scope: 'failed' | 'selected',
  pageIds?: string[] | null
): Promise<RecrawlProgress> {
  return invoke<RecrawlProgress>('start_bulk_recrawl', {
    projectId,
    scope,
    pageIds: pageIds ?? null,
  });
}

export function getRecrawlStatus(projectId: string): Promise<RecrawlProgress | null> {
  return invoke<RecrawlProgress | null>('get_recrawl_status', { projectId });
}

export function stopRecrawl(projectId: string): Promise<void> {
  return invoke<void>('stop_recrawl', { projectId });
}

export function getSemanticIssueCounts(projectId: string): Promise<IssueCount[]> {
  return invoke<IssueCount[]>('get_semantic_issue_counts', { projectId });
}

export function getSiteTree(
  projectId: string,
  url?: string | null,
  limit?: number | null
): Promise<SiteTreeNode[]> {
  return invoke<SiteTreeNode[]>('get_site_tree', {
    projectId,
    url: url ?? null,
    limit: limit ?? null,
  });
}

export function getSiteTreeFull(projectId: string): Promise<SiteTreeFullNode[]> {
  return invoke<SiteTreeFullNode[]>('get_site_tree_full', { projectId });
}

export function getSiteTreeStream(projectId: string, batchSize?: number | null): Promise<number> {
  return invoke<number>('get_site_tree_stream', {
    projectId,
    batchSize: batchSize ?? null,
  });
}
