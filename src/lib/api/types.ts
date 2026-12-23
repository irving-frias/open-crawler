export interface Project {
  id: string;
  name: string;
  created_at: string;
  updated_at: string;
}

export interface PageLink {
  from_url: string;
  to_url: string;
  config_id: string;
  project_id: string;
  link_type: string;
  anchor_text?: string | null;
  is_follow: boolean;
}

export interface SemanticIssue {
  issue_type: string;
  severity: string;
  element?: string | null;
  message?: string | null;
  selector?: string | null;
  css_selector?: string | null;
  xpath?: string | null;
  snippet?: string | null;
  line?: number | null;
  column?: number | null;
}

export interface CrawlResult {
  id: string;
  config_id: string;
  project_id: string;
  url: string;
  status_code?: number | null;
  /** True when the page responded with a security/challenge page (e.g. Cloudflare). */
  blocked?: boolean;
  title?: string | null;
  meta_description?: string | null;
  h1?: string | null;
  canonical?: string | null;
  size_bytes?: number | null;
  load_time_ms?: number | null;
  is_indexable?: boolean | null;
  depth: number;
  parent_url?: string | null;
  crawl_timestamp: string;
  links: PageLink[];
  html_lang?: string | null;
  hreflang_json?: string | null;
  semantic_issues_json?: string | null;
  html_body?: string | null;
  readability_score?: number | null;
  content_hash?: string | null;
  duplicate_group_id?: number | null;
  keywords_json?: string | null;
  og_json?: string | null;
  pagespeed_score?: number | null;
  pagespeed_json?: string | null;
  seo_score?: number | null;
  seo_audit_json?: string | null;
  /** Grouped values: `{rule name: string[]|number}`; readers accept legacy scalars. */
  custom_extractions_json?: string | null;
  extraction_html_truncated?: boolean;
}

export type SelectorType = 'css' | 'xpath' | 'regex';
export type ExtractionMode = 'text' | 'attribute' | 'count';

/** One user-defined custom extraction rule, scoped to a project. */
export interface CustomExtraction {
  id: string;
  name: string;
  selector_type: SelectorType;
  selector: string;
  mode: ExtractionMode;
  attribute?: string | null;
  position: number;
}

export type ExtractionValue = string[] | number | string | null;

export interface ExtractionRunResult {
  rule_name: string;
  value: ExtractionValue;
  total: number;
  source: 'stored_html' | 'network';
  html_truncated: boolean;
  applied: boolean;
}

export interface PageExtractionRun {
  page_id: string;
  url: string;
  results: ExtractionRunResult[];
}

export interface ExtractionPageResult {
  page_id: string;
  url: string;
  title?: string | null;
  status_code?: number | null;
  value: ExtractionValue;
  total: number;
  values_truncated: boolean;
  html_truncated: boolean;
}

export interface ExtractionResultsPage {
  rule: CustomExtraction | null;
  items: ExtractionPageResult[];
  total: number;
  total_matches: number;
  page: number;
  page_size: number;
}

export interface ExtractionProgress {
  project_id: string;
  running: boolean;
  processed: number;
  total: number;
  updated: number;
  skipped: number;
  errors: number;
  cancelled: boolean;
}

export interface CrawlProgress {
  project_id: string;
  urls_crawled: number;
  urls_queued: number;
  current_url: string;
  errors: number;
  elapsed_secs: number;
  /** Pages fetched with a 4xx status (T16, optional for older payloads). */
  errors_4xx?: number;
  /** Pages fetched with a 5xx status (T16, optional for older payloads). */
  errors_5xx?: number;
  /** Fetch attempts that failed with a timeout (T16). */
  errors_timeout?: number;
  /** Depth of the URL currently being dispatched (T16). */
  current_depth?: number;
  /** Last fetch that failed for good (T11). */
  last_error?: FetchErrorInfo;
  /** Retry currently in flight (T11). */
  retrying?: RetryInfo;
  /** Retry attempts spent since the crawl started (T11). */
  retries_total?: number;
}

export type FetchErrorKind = 'timeout' | 'connection' | 'server_5xx' | 'blocked' | 'other';

export interface FetchErrorInfo {
  url: string;
  kind: FetchErrorKind;
  cause: string;
}

export interface RetryInfo {
  url: string;
  attempt: number;
  max_attempts: number;
  kind: FetchErrorKind;
  cause: string;
}

export interface PaginatedResults {
  items: CrawlResult[];
  total: number;
  page: number;
  page_size: number;
}

/// Distinct filter values across the whole project (backend endpoint),
/// so the filter bar is not limited to the rows of the current page.
export interface FilterOptions {
  status_codes: number[];
  severities: string[];
  issue_types: string[];
}

export interface IssueCount {
  issue_type: string;
  severity: string;
  count: number;
}

export interface SiteTreeNode {
  url: string;
  title: string | null;
  status_code: number | null;
  depth: number;
  has_children: boolean;
  issue_count: number;
}

export interface SiteTreeFullNode {
  url: string;
  title: string | null;
  status_code: number | null;
  depth: number;
  issue_count: number;
  has_children: boolean;
  children: SiteTreeFullNode[];
}

export interface SiteTreeStreamNode {
  url: string;
  title: string | null;
  status_code: number | null;
  depth: number;
  issue_count: number;
}

export interface SiteTreeBatch {
  project_id: string;
  nodes: SiteTreeStreamNode[];
  total: number;
}

export interface StatusBucket {
  status: number;
  count: number;
}

export interface DashboardStats {
  total_pages: number;
  indexed_pages: number;
  broken_pages: number;
  blocked_pages: number;
  avg_load_ms: number;
  avg_size_bytes: number;
  avg_readability?: number | null;
  avg_seo_score?: number | null;
  duplicate_count: number;
  missing_title_count: number;
  missing_description_count: number;
  missing_h1_count: number;
  status_distribution: StatusBucket[];
  top_issues: IssueCount[];
}

export interface CrawlSnapshot {
  id: string;
  project_id: string;
  snapshot_time: string;
  total_pages: number;
  indexed_pages: number;
  broken_pages: number;
  avg_load_ms: number;
  avg_size_bytes: number;
  avg_readability?: number | null;
  avg_seo_score?: number | null;
}

export interface SnapshotStats {
  total_pages: number;
  indexed_pages: number;
  broken_pages: number;
  avg_load_ms: number;
  avg_size_bytes: number;
  avg_readability?: number | null;
  avg_seo_score?: number | null;
}

export interface UrlFieldDiff {
  field: string;
  before?: string | null;
  after?: string | null;
}
export interface ChangedUrl {
  url: string;
  diffs: UrlFieldDiff[];
}

export interface ComparePageResult {
  section: 'new' | 'removed' | 'changed';
  total: number;
  page: number;
  new_urls: string[];
  removed_urls: string[];
  changed_urls: ChangedUrl[];
  unchanged_count: number;
  before: SnapshotStats;
  after: SnapshotStats;
}

export interface DuplicateGroupUrl {
  url: string;
  title: string | null;
  status_code: number | null;
}

export interface DuplicateGroup {
  id: number;
  size: number;
  urls: DuplicateGroupUrl[];
}

export interface KeywordAggregate {
  keyword: string;
  count: number;
  pages: number;
}

export interface PageSpeedData {
  score?: number | null;
  fcp?: string | null;
  lcp?: string | null;
  cls?: string | null;
  tbt?: string | null;
  speed_index?: string | null;
  error?: string | null;
}

export interface CruxRecord {
  level: 'url' | 'origin';
  origin: string;
  url?: string | null;
  lcp_p75_ms?: number | null;
  inp_p75_ms?: number | null;
  cls_p75?: number | null;
  collection_start?: string | null;
  collection_end?: string | null;
  cached?: boolean;
}

export interface ProxyConfig {
  url: string;
  username?: string | null;
  password?: string | null;
}

export interface SiteAuth {
  username?: string;
  password?: string;
}

export interface CrawlConfig {
  id?: string | null;
  project_id?: string | null;
  seed_urls: string[];
  /** Explicit URL list (list mode): audit exactly these URLs. */
  url_list?: string[];
  /** Origin of `url_list` when it came from a sitemap (T54). Recorded only. */
  sitemap_url?: string | null;
  max_depth?: number;
  respect_robots?: boolean;
  concurrency?: number;
  delay_ms?: number;
  max_body_size?: number;
  same_origin_only?: boolean;
  check_sitemap?: boolean;
  max_crawl_time_secs?: number;
  check_semantics?: boolean;
  render_js?: boolean;
  render_wait_ms?: number;
  include_patterns?: string[];
  exclude_patterns?: string[];
  custom_headers?: [string, string][];
  cookies?: string[];
  site_auth?: SiteAuth | null;
  request_timeout_ms?: number;
  proxy?: ProxyConfig | null;
}

export interface ResumableCrawlInfo {
  session_id: string;
  pages_crawled: number;
  errors: number;
  elapsed_secs: number;
  queue_remaining: number;
}

/** Result of resolving a sitemap URL into its URL list (T54). */
export interface SitemapResolveResult {
  urls: string[];
  /** Sitemap documents actually fetched (root + children). */
  sitemaps: number;
  /** True when the sitemap held more than 50,000 URLs. */
  truncated: boolean;
}

export interface JsAvailability {
  available: boolean;
  chrome_path: string | null;
  message: string;
}

export type ProjectStats = Record<string, number | string>;
export type SettingsMap = Record<string, string>;

export interface ExportProgress {
  stage: string;
  processed: number;
  total: number;
  percent: number;
}

export interface PageDetail {
  page: CrawlResult;
  links: PageLink[];
}

export interface ScheduledJob {
  id: string;
  project_id: string;
  cron_expression: string;
  config_json: string;
  enabled: boolean;
  last_run?: string | null;
  next_run?: string | null;
  created_at: string;
}

export interface CreateScheduledJobRequest {
  project_id: string;
  cron_expression: string;
  config_json: string;
}

export interface UpdateScheduledJobRequest {
  id: string;
  cron_expression?: string | null;
  enabled?: boolean | null;
}

export interface AlertSettings {
  project_id: string;
  enabled: boolean;
  channels: string[];
  min_severity: string;
  quiet_start?: string | null;
  quiet_end?: string | null;
  last_alerted_snapshot_id?: string | null;
}

export interface TestAlertResult {
  desktop_sent: boolean;
  telegram_sent: boolean;
  telegram_configured: boolean;
}

export interface SeoCheckResult {
  id: string;
  category: string;
  severity: string;
  passed: boolean;
  weight: number;
  message: string;
  guidance: string;
  evidence?: string | null;
  examples?: SemanticIssue[];
}

export interface SeoCategoryResult {
  category: string;
  /** 0..100, or null when the category is skipped (no applicable checks). */
  score: number | null;
  weight: number;
  passed_weight: number;
  total_weight: number;
  passed_checks: number;
  total_checks: number;
}

export interface SeoPriorityFix {
  id: string;
  priority: string;
  message: string;
  guidance: string;
  category: string;
  evidence?: string | null;
  examples?: SemanticIssue[];
}

export interface SeoAuditResult {
  score: number;
  grade: string;
  categories: SeoCategoryResult[];
  checks: SeoCheckResult[];
  priority_fixes: SeoPriorityFix[];
}

export interface SeoGradeCount {
  grade: string;
  count: number;
}

export interface SeoCategoryAvg {
  category: string;
  avg_score: number;
  pages: number;
}

export interface SeoIssueCount {
  id: string;
  category: string;
  severity: string;
  occurrences: number;
  /** Impact score: occurrences × severity weight (error 3, warning 2, info 1). */
  impact_score: number;
  message: string;
  guidance: string;
  evidence?: string | null;
  examples?: SemanticIssue[];
}

export interface SeoIssuePage {
  page_id: string;
  url: string;
  title?: string | null;
  seo_score?: number | null;
  severity: string;
  message: string;
  guidance: string;
  evidence?: string | null;
  examples?: SemanticIssue[];
}

export interface SeoIssuePageResult {
  pages: SeoIssuePage[];
  total: number;
  page: number;
  page_size: number;
}

export interface SeoOverview {
  audited_pages: number;
  total_pages: number;
  avg_score?: number | null;
  avg_grade?: string | null;
  grade_distribution: SeoGradeCount[];
  category_averages: SeoCategoryAvg[];
  top_issues: SeoIssueCount[];
  total_fixes: number;
  link_checks?: SeoCheckResult[];
  link_score?: number | null;
  link_grade?: string | null;
}

export interface HealthPoint {
  snapshot_time: string;
  score?: number | null;
}

export interface HealthScore {
  score?: number | null;
  band?: string | null;
  total_pages: number;
  clean_pages: number;
  pages_with_errors: number;
  pages_with_warnings_only: number;
  history: HealthPoint[];
}

export interface AnchorAgg {
  anchor: string;
  count: number;
}

export interface DomainAgg {
  domain: string;
  count: number;
  nofollow: number;
  sponsored: number;
  ugc: number;
}

export interface AnchorQuality {
  descriptive: number;
  generic: number;
  url_anchors: number;
  empty: number;
}

export interface LinkAnalysis {
  total_links: number;
  internal_links: number;
  external_links: number;
  self_links: number;
  followed_links: number;
  nofollow_links: number;
  sponsored_links: number;
  ugc_links: number;
  unique_internal_targets: number;
  internal_pages: number;
  orphan_count: number;
  orphan_pages: string[];
  dead_end_count: number;
  dead_end_pages: string[];
  top_anchors: AnchorAgg[];
  anchor_quality: AnchorQuality;
  external_domains: DomainAgg[];
}

export interface OrphanPage {
  url: string;
  score: number | null;
  status_code: number | null;
}

export interface RankedUrl {
  url: string;
  rank: number;
  inlinks: number;
}

export interface DepthBucket {
  depth: number;
  pages: number;
}

export interface BrokenInternalLink {
  url: string;
  status_code: number;
  links: number;
}

export interface InternalLinking {
  total_internal_links: number;
  urls_with_inlinks: number;
  orphan_count: number;
  orphans: OrphanPage[];
  avg_depth: number | null;
  max_depth: number;
  unreachable_pages: number;
  depth_distribution: DepthBucket[];
  pagerank_top: RankedUrl[];
  pagerank_bottom: RankedUrl[];
  generic_anchors: AnchorAgg[];
  broken_links: BrokenInternalLink[];
  links_to_redirects: number;
  links_to_404: number;
}

export interface SeoAuditProgress {
  project_id: string;
  processed: number;
  total: number;
  errors: number;
  percent: number;
}

export interface RecrawlProgress {
  project_id: string;
  processed: number;
  total: number;
  succeeded: number;
  failed: number;
  percent: number;
}

export interface RecrawlComplete {
  project_id: string;
  cancelled: boolean;
  processed: number;
  succeeded: number;
  failed: number;
  total: number;
}

export interface FixSuggestion {
  suggestion: string;
  corrected_html?: string | null;
}

export interface RedirectHopRow {
  from_url: string;
  to_url: string;
  status_code: number;
  hop_index: number;
}

export interface RedirectChain {
  page_id: string;
  page_url: string;
  final_status: number | null;
  title: string | null;
  hops: RedirectHopRow[];
  is_chain: boolean;
  is_loop: boolean;
  is_temporary: boolean;
  has_broken_target: boolean;
}

export interface RedirectSummary {
  total_redirected: number;
  total_hops: number;
  permanent: number;
  temporary: number;
  chains: number;
  loops: number;
  broken_targets: number;
}

export interface StorageUsage {
  db_bytes: number;
  wal_bytes: number;
  html_spool_bytes: number;
  screenshots_bytes: number;
  screenshots_count: number;
  pages: number;
  snapshots: number;
  pagespeed_cached: number;
  crux_cached: number;
}

export interface CacheClearReport {
  results_cache_entries: number;
  pagespeed_entries: number;
  crux_entries: number;
}
