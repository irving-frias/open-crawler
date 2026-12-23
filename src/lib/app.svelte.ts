import { listen } from '@tauri-apps/api/event';
import { toast } from 'svelte-sonner';
import * as api from '#lib/api/index.ts';
import type {
  ExportPackageInfo,
  ImportConflictMode,
  ImportSummary,
  TransferInfo,
  TransferProgress,
} from '#lib/api/transfer.ts';
import type { FilterOptions, Project } from '#lib/api/types.ts';
import { TAB_IDS } from '#lib/tabs.ts';
import { applyTheme } from '#lib/theme.js';
import { useOptimistic, type OptimisticAction } from '#lib/use-optimistic.svelte.js';
import { m } from '#lib/paraglide/messages.js';
import { notify } from '#lib/utils.ts';
import { checkForUpdates } from '#lib/updater.ts';
import { getContext, setContext } from 'svelte';
import type { FilterState } from '#lib/features/results/FilterBar.svelte';

const APP_SHELL_KEY = Symbol('open-crawler-app-shell');

/** Parse a pasted/imported URL list: one URL per line, scheme defaulted to
 * https://, blanks dropped, duplicates removed preserving order. */
export function parseUrlList(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    const url = line.includes('://') ? line : `https://${line}`;
    try {
      const parsed = new URL(url);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') continue;
    } catch {
      continue;
    }
    if (seen.has(url)) continue;
    seen.add(url);
    out.push(url);
  }
  return out;
}

export type CrawlStatus = 'idle' | 'running' | 'paused' | 'completed' | 'error';
export type TabValue =
  | 'results'
  | 'overview'
  | 'dashboard'
  | 'site_tree'
  | 'comparator'
  | 'duplicates'
  | 'keywords'
  | 'redirects'
  | 'schedule'
  | 'seo'
  | 'links'
  | 'extraction';

export interface CrawlProgressState {
  crawled: number;
  queued: number;
  current: string;
  errors: number;
}

export interface ResultsState {
  items: any[];
  total: number;
  page: number;
  page_size: number;
}

export interface ResumableInfo {
  pages_crawled: number;
  queue_remaining: number;
  elapsed_secs: number;
}

export interface ExportProgress {
  running: boolean;
  percent: number;
  stage: string;
}

export interface CrawlFormConfig {
  seedUrl: string;
  listMode: boolean;
  urlList: string;
  sitemapUrl: string;
  maxDepth: number;
  maxCrawlTime: number;
  respectRobots: boolean;
  checkSitemap: boolean;
  checkSemantics: boolean;
  renderJs: boolean;
  renderWaitMs: number;
  proxyUrl: string;
  proxyUser: string;
  proxyPass: string;
  cookies: string;
  siteUser: string;
  sitePass: string;
}

export interface AppFields {
  selectedProjectId: string;
  newProjectName: string;
  renamingProjectId: string;
  renamingName: string;
  seedUrl: string;
  listMode: boolean;
  urlList: string;
  sitemapUrl: string;
  maxDepth: number;
  respectRobots: boolean;
  checkSitemap: boolean;
  checkSemantics: boolean;
  renderJs: boolean;
  renderWaitMs: number;
  maxCrawlTime: number;
  proxyUrl: string;
  proxyUser: string;
  proxyPass: string;
  cookies: string;
  siteUser: string;
  sitePass: string;
  seedUrlsByProject: Record<string, string>;
  urlListByProject: Record<string, string>;
  configByProject: Record<string, CrawlFormConfig>;
  status: CrawlStatus;
  progress: CrawlProgressState;
  results: ResultsState;
  filterOptions: FilterOptions | null;
  error: string;
  sitemapInfo: string;
  activeFilters: FilterState;
  currentPage: number;
  pageSize: number;
  pageSizeSelect: string;
  resumableInfo: ResumableInfo | null;
  showResumeDialog: boolean;
  streamedCount: number;
  siteFavicon: string;
  exportProgress: ExportProgress;
  transferDialogOpen: boolean;
  transferBusy: boolean;
  transferProgress: TransferProgress;
  lastPackage: ExportPackageInfo | null;
  activeTransfer: TransferInfo | null;
  shareImporting: boolean;
  shareChecked: boolean;
  btBusy: boolean;
  btStatus: string;
  btError: string;
  expandedIssueUrl: string;
  activeTab: TabValue;
  detailPageId: string;
  searchQuery: string;
  debouncedSearch: string;
  resultsLoading: boolean;
  settingsModalOpen: boolean;
  notificationsEnabled: boolean;
  deletePendingId: string | null;
  deleteDialogOpen: boolean;
  initialized: boolean;
}

export type ProjectsStore = ReturnType<typeof useOptimistic<Project, OptimisticAction<Project>>>;

export interface AppShell extends AppFields {
  projects: ProjectsStore;
  getSelectedProject(): Project | undefined;
  totalPages(): number;
  formatDuration(secs: number): string;
  selectProject(id: string): void;
  createProject(): Promise<void>;
  startRename(id: string, currentName: string): Promise<void>;
  confirmRename(): Promise<void>;
  cancelRename(): Promise<void>;
  requestDelete(id: string): void;
  closeDelete(): void;
  deleteProject(id: string): Promise<void>;
  handleStartCrawl(): void;
  startCrawl(resume?: boolean): Promise<void>;
  stopCrawl(): Promise<void>;
  loadResults(page?: number): Promise<void>;
  handleFilterChange(filters: FilterState): void;
  goToPage(page: number): void;
  changePageSize(newSize: number): void;
  handleFilterIssueType(issueType: string | null): void;
  openDetail(pageId: string): void;
  onSearchInput(query: string): void;
  exportFull(format: 'xlsx' | 'csv' | 'sitemap'): Promise<void>;
  exportPackage(
    includeCredentials: boolean,
    lightweight: boolean,
    shareAfter: boolean
  ): Promise<ExportPackageInfo | null>;
  exportAndStartWifi(
    includeCredentials: boolean,
    lightweight: boolean,
    minutes?: number
  ): Promise<void>;
  exportAndShare(includeCredentials: boolean, lightweight: boolean): Promise<void>;
  sendViaObex(addr: string, includeCredentials: boolean, lightweight: boolean): Promise<void>;
  importPackage(filePath: string, mode: ImportConflictMode): Promise<ImportSummary>;
  importSharedIntent(mode: ImportConflictMode): Promise<ImportSummary | null>;
  startTransferServer(filePath: string, minutes?: number): Promise<TransferInfo | null>;
  stopTransferServer(): Promise<void>;
  downloadTransfer(url: string, dest: string): Promise<void>;
}

export function formatDuration(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function createAppShell(projectId: string | null = null, isLauncher = false): AppShell {
  let projectsBase = $state<Project[]>([]);
  const projects = useOptimistic<Project, OptimisticAction<Project>>(
    () => projectsBase,
    (list, action) => (action.type === 'delete' ? list.filter((p) => p.id !== action.id) : list)
  );

  const state = $state({
    selectedProjectId: '',
    newProjectName: '',
    renamingProjectId: '',
    renamingName: '',
    seedUrl: '',
    maxDepth: 10,
    respectRobots: true,
    checkSitemap: true,
    checkSemantics: true,
    renderJs: false,
    renderWaitMs: 5000,
    maxCrawlTime: 3600,
    proxyUrl: '',
    proxyUser: '',
    proxyPass: '',
    cookies: '',
    siteUser: '',
    sitePass: '',
    listMode: false,
    urlList: '',
    sitemapUrl: '',
    seedUrlsByProject: {} as Record<string, string>,
    urlListByProject: {} as Record<string, string>,
    configByProject: {} as Record<string, CrawlFormConfig>,
    status: 'idle' as CrawlStatus,
    progress: { crawled: 0, queued: 0, current: '', errors: 0 } as CrawlProgressState,
    results: { items: [], total: 0, page: 1, page_size: 50 } as ResultsState,
    filterOptions: null as FilterOptions | null,
    error: '',
    sitemapInfo: '',
    activeFilters: {
      statusCodes: [],
      severities: [],
      depth: undefined,
      missingTitle: false,
      duplicateTitle: false,
      noindexOnly: false,
      is404: false,
      issueType: '',
    } as FilterState,
    currentPage: 1,
    pageSize: 50,
    pageSizeSelect: '50',
    resumableInfo: null as ResumableInfo | null,
    showResumeDialog: false,
    streamedCount: 0,
    siteFavicon: '',
    exportProgress: { running: false, percent: 0, stage: '' } as ExportProgress,
    transferDialogOpen: false,
    transferBusy: false,
    transferProgress: { stage: '', processed: 0, total: 0, percent: 0 } as TransferProgress,
    lastPackage: null as ExportPackageInfo | null,
    activeTransfer: null as TransferInfo | null,
    shareImporting: false,
    shareChecked: false,
    btBusy: false,
    btStatus: '',
    btError: '',
    expandedIssueUrl: '',
    activeTab: 'results' as TabValue,
    detailPageId: '',
    searchQuery: '',
    debouncedSearch: '',
    resultsLoading: false,
    settingsModalOpen: false,
    notificationsEnabled: true,
    deletePendingId: null as string | null,
    deleteDialogOpen: false,
    initialized: false,
  }) as AppShell;

  state.projects = projects;

  // ==================== PERSISTENCE ====================

  // State is scoped per window: each project gets its own window (desktop),
  // so the UI state (seed URL, crawl config, active tab, results…) is stored
  // under a per-project key. The launcher uses its own key, and mobile (no
  // project windows) keeps the original shared key.
  const PERSIST_KEY = projectId
    ? `open-crawler:ui-state-v1:${projectId}`
    : isLauncher
      ? 'open-crawler:ui-state-v1:launcher'
      : 'open-crawler:ui-state-v1';

  function readPersisted(): Record<string, unknown> {
    try {
      if (typeof localStorage === 'undefined') return {};
      return JSON.parse(localStorage.getItem(PERSIST_KEY) || '{}') as Record<string, unknown>;
    } catch {
      return {};
    }
  }

  const persisted = readPersisted();
  if (projectId) {
    // A dedicated project window is pinned to its project.
    state.selectedProjectId = projectId;
  } else if (typeof persisted.selectedProjectId === 'string' && persisted.selectedProjectId) {
    state.selectedProjectId = persisted.selectedProjectId;
  }
  if (persisted.seedUrlsByProject && typeof persisted.seedUrlsByProject === 'object') {
    state.seedUrlsByProject = { ...(persisted.seedUrlsByProject as Record<string, string>) };
  }
  if (persisted.urlListByProject && typeof persisted.urlListByProject === 'object') {
    state.urlListByProject = { ...(persisted.urlListByProject as Record<string, string>) };
  }
  if (persisted.configByProject && typeof persisted.configByProject === 'object') {
    state.configByProject = { ...(persisted.configByProject as Record<string, CrawlFormConfig>) };
  }
  state.seedUrl =
    state.seedUrlsByProject[state.selectedProjectId] ??
    (typeof persisted.seedUrl === 'string' ? persisted.seedUrl : '');
  const initialConfig = state.configByProject[state.selectedProjectId];
  if (initialConfig) {
    applyFormConfig(initialConfig);
    state.seedUrl = initialConfig.seedUrl;
    state.urlList = initialConfig.urlList ?? state.urlListByProject[state.selectedProjectId] ?? '';
  } else {
    state.urlList = state.urlListByProject[state.selectedProjectId] ?? '';
  }
  if (typeof persisted.pageSize === 'number' && persisted.pageSize > 0)
    state.pageSize = persisted.pageSize;
  if (typeof persisted.maxDepth === 'number') state.maxDepth = persisted.maxDepth;
  if (typeof persisted.maxCrawlTime === 'number') state.maxCrawlTime = persisted.maxCrawlTime;
  if (typeof persisted.respectRobots === 'boolean') state.respectRobots = persisted.respectRobots;
  if (typeof persisted.checkSitemap === 'boolean') state.checkSitemap = persisted.checkSitemap;
  if (typeof persisted.checkSemantics === 'boolean')
    state.checkSemantics = persisted.checkSemantics;
  if (typeof persisted.renderJs === 'boolean') state.renderJs = persisted.renderJs;
  if (typeof persisted.renderWaitMs === 'number' && persisted.renderWaitMs >= 0)
    state.renderWaitMs = persisted.renderWaitMs;
  if (
    typeof persisted.activeTab === 'string' &&
    (TAB_IDS as readonly string[]).includes(persisted.activeTab)
  )
    state.activeTab = persisted.activeTab as TabValue;
  if (persisted.lastPackage && typeof persisted.lastPackage === 'object') {
    state.lastPackage = persisted.lastPackage as ExportPackageInfo;
  }
  const persistedActiveTransfer =
    persisted.activeTransfer && typeof persisted.activeTransfer === 'object'
      ? (persisted.activeTransfer as TransferInfo)
      : null;

  $effect(() => {
    const snapshot = {
      selectedProjectId: state.selectedProjectId,
      seedUrlsByProject: state.seedUrlsByProject,
      urlListByProject: state.urlListByProject,
      seedUrl: state.seedUrl,
      configByProject: state.configByProject,
      pageSize: state.pageSize,
      maxDepth: state.maxDepth,
      maxCrawlTime: state.maxCrawlTime,
      respectRobots: state.respectRobots,
      checkSitemap: state.checkSitemap,
      checkSemantics: state.checkSemantics,
      renderJs: state.renderJs,
      renderWaitMs: state.renderWaitMs,
      activeTab: state.activeTab,
      lastPackage: state.lastPackage,
      activeTransfer: state.activeTransfer,
    };
    try {
      localStorage.setItem(PERSIST_KEY, JSON.stringify(snapshot));
    } catch {
      // Storage may be unavailable (private mode, quota) — keep running in-memory.
    }
  });

  let exportHideTimer: ReturnType<typeof setTimeout> | null = null;
  let searchDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  let progressPollTimer: ReturnType<typeof setInterval> | null = null;
  let batchRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  let resultsRequestSeq = 0;
  let streamRefreshing = false;
  let streamRefreshQueued = false;
  let transferRestored = false;
  const unlistenFns: (() => void)[] = [];
  let disposed = false;

  $effect(() => {
    state.pageSizeSelect = String(state.pageSize);
  });

  $effect(() => {
    setupListeners();
    loadProjects();
    loadSettings();
    autoCheckUpdates();
    return () => {
      disposed = true;
      unlistenFns.forEach((fn) => fn());
      unlistenFns.length = 0;
      if (progressPollTimer) clearInterval(progressPollTimer);
      progressPollTimer = null;
      if (batchRefreshTimer) clearTimeout(batchRefreshTimer);
      batchRefreshTimer = null;
      if (searchDebounceTimer) clearTimeout(searchDebounceTimer);
      searchDebounceTimer = null;
      if (exportHideTimer) clearTimeout(exportHideTimer);
      exportHideTimer = null;
    };
  });

  async function setupListeners() {
    // Guard against listener leaks: `listen()` resolves asynchronously, so the
    // effect cleanup may run before the subscriptions are registered. Register
    // only while the shell is alive and immediately drop any that resolve after
    // it has been disposed (e.g. HMR / re-runs).
    const register = (p: Promise<() => void>) => {
      p.then((un) => {
        if (disposed) un();
        else unlistenFns.push(un);
      }).catch((e) => {
        console.error('[Crawler] Failed to subscribe:', e);
      });
    };

    // Catch up with pending refreshes when the window becomes visible again.
    document.addEventListener('visibilitychange', handleVisibilityChange);
    unlistenFns.push(() =>
      document.removeEventListener('visibilitychange', handleVisibilityChange)
    );

    // On Android, packages shared into the app are only available once the
    // webview is focused again — drain the share-target queue each time.
    register(
      listen<any>('tauri://focus', () => {
        checkIncomingShare();
      })
    );

    // Any window that creates, renames or deletes a project broadcasts this, so
    // the launcher and the per-project windows always show the same list.
    register(
      listen<any>('projects-changed', () => {
        refreshProjects();
      })
    );

    register(
      listen<any>('crawl-started', (event) => {
        console.log('[Crawler] crawl-started:', event.payload);
        if (state.notificationsEnabled) {
          notify(m['notifications.crawl_started'](), m['notifications.crawl_started_desc']());
        }
      })
    );

    register(
      listen<any>('crawl-progress', (event) => {
        const p = event.payload;
        if (p.project_id !== state.selectedProjectId) return;
        state.progress.crawled = p.urls_crawled;
        state.progress.queued = p.urls_queued;
        state.progress.current = p.current_url;
        state.progress.errors = p.errors;
      })
    );

    register(
      listen<any>('crawl-batch', (event) => {
        const p = event.payload;
        if (p.project_id !== state.selectedProjectId) return;
        if (p.count) state.streamedCount += p.count;
        scheduleResultsRefresh();
      })
    );

    register(
      listen<any>('crawl-complete', (event) => {
        const p = event.payload;
        if (p.project_id !== state.selectedProjectId) return;
        state.status = 'completed';
        state.resumableInfo = null;
        state.streamedCount = 0;
        loadResults(1);
        if (state.notificationsEnabled) {
          notify(m['notifications.crawl_complete'](), m['notifications.crawl_complete_desc']());
        }
      })
    );

    register(
      listen<any>('crawl-error', (event) => {
        const p = event.payload;
        if (p.project_id !== state.selectedProjectId) return;
        state.status = 'error';
        state.error = p.error || String(p);
        if (state.notificationsEnabled) {
          notify(m['notifications.crawl_error'](), p.error || String(p));
        }
      })
    );

    register(
      listen<any>('crawl-stopped', (event) => {
        const p = event.payload;
        if (p.project_id !== state.selectedProjectId) return;
        state.status = 'idle';
        state.streamedCount = 0;
        checkResumable();
        if (state.notificationsEnabled) {
          notify(m['notifications.crawl_stopped'](), m['notifications.crawl_stopped_desc']());
        }
      })
    );

    register(
      listen<any>('sitemap-discovered', (event) => {
        const p = event.payload;
        if (p.project_id && p.project_id !== state.selectedProjectId) return;
        state.sitemapInfo = p.fallback
          ? m['sitemap.fallback']()
          : m['sitemap.found']({
              count: String(p.urls_found),
              sitemaps: String(p.sitemaps_checked),
            });
      })
    );

    register(
      listen<{ job_id: string; project_id: string; catch_up?: boolean }>(
        'scheduled-job-ran',
        (event) => {
          if (event.payload.catch_up) {
            toast.info(m['schedule.catch_up_toast']());
          }
        }
      )
    );
  }

  // ==================== PROJECTS ====================

  // Launcher (main window, no pinned project): only lists projects so cards can
  // be opened in their own windows. No project is auto-selected.
  async function loadProjects() {
    try {
      const data = await api.projects.listProjects();
      projectsBase = data;
      if (isLauncher) {
        state.selectedProjectId = '';
      } else if (data.length > 0) {
        const id =
          state.selectedProjectId && data.some((p) => p.id === state.selectedProjectId)
            ? state.selectedProjectId
            : data[0].id;
        if (id !== state.selectedProjectId) {
          selectProject(id);
        } else if (state.results.items.length === 0) {
          // Selection was restored from localStorage: activate its content
          // without re-selecting (avoids the empty flash on reload).
          restoreProjectConfig(state.selectedProjectId);
          loadResults(1);
          checkResumable();
          checkRunningCrawl();
        }
      } else {
        state.selectedProjectId = '';
      }
    } catch (e) {
      console.error('[Projects] Failed to load:', e);
    } finally {
      state.initialized = true;
      if (!transferRestored) {
        transferRestored = true;
        restoreTransferServer();
      }
      checkIncomingShare();
    }
  }

  // Lightweight list refresh after a change made in another window. Unlike
  // `loadProjects`, it does not touch selection/results, so the launcher grid
  // and each project header (renames) update without disturbing open state.
  async function refreshProjects() {
    try {
      const data = await api.projects.listProjects();
      projectsBase = data;
      // If the project pinned to this window was deleted elsewhere, the
      // backend closes the window; keep a safe fallback just in case.
      if (!isLauncher && projectId && !data.some((p) => p.id === projectId)) {
        state.selectedProjectId = '';
      }
    } catch (e) {
      console.error('[Projects] Refresh failed:', e);
    }
  }

  let autoUpdateChecked = false;

  async function autoCheckUpdates() {
    // Only the launcher window checks for updates once per session; project
    // windows and mobile skip it (updates are managed per store there).
    if (!isLauncher || autoUpdateChecked) return;
    autoUpdateChecked = true;
    try {
      const result = await checkForUpdates();
      if (result.version) {
        await notify(m['updater.check'](), m['updater.available']({ version: result.version }));
      }
    } catch {
      // Silent: a manual check button is available in Settings.
    }
  }

  async function loadSettings() {
    try {
      const settings = await api.settings.getSettings();
      if (settings.page_size) {
        state.pageSize = parseInt(settings.page_size, 10);
      }
      if (settings.notifications_enabled !== undefined) {
        state.notificationsEnabled = settings.notifications_enabled === 'true';
      }
      if (settings.theme) {
        applyTheme(settings.theme);
      }
    } catch {
      // Settings may not exist yet, use defaults
    }
  }

  function captureFormConfig(): CrawlFormConfig {
    return {
      seedUrl: state.seedUrl,
      listMode: state.listMode,
      urlList: state.urlList,
      sitemapUrl: state.sitemapUrl,
      maxDepth: state.maxDepth,
      maxCrawlTime: state.maxCrawlTime,
      respectRobots: state.respectRobots,
      checkSitemap: state.checkSitemap,
      checkSemantics: state.checkSemantics,
      renderJs: state.renderJs,
      renderWaitMs: state.renderWaitMs,
      proxyUrl: state.proxyUrl,
      proxyUser: state.proxyUser,
      proxyPass: state.proxyPass,
      cookies: state.cookies,
      siteUser: state.siteUser,
      sitePass: state.sitePass,
    };
  }

  function applyFormConfig(cfg: CrawlFormConfig) {
    state.listMode = cfg.listMode ?? false;
    state.urlList = cfg.urlList ?? '';
    state.sitemapUrl = cfg.sitemapUrl ?? '';
    state.maxDepth = cfg.maxDepth ?? 10;
    state.maxCrawlTime = cfg.maxCrawlTime ?? 3600;
    state.respectRobots = cfg.respectRobots ?? true;
    state.checkSitemap = cfg.checkSitemap ?? true;
    state.checkSemantics = cfg.checkSemantics ?? true;
    state.renderJs = cfg.renderJs ?? false;
    state.renderWaitMs = cfg.renderWaitMs ?? 5000;
    state.proxyUrl = cfg.proxyUrl ?? '';
    state.proxyUser = cfg.proxyUser ?? '';
    state.proxyPass = cfg.proxyPass ?? '';
    state.cookies = cfg.cookies ?? '';
    state.siteUser = cfg.siteUser ?? '';
    state.sitePass = cfg.sitePass ?? '';
  }

  // Restores the last crawl's settings from the backend when there is no local
  // snapshot for the project yet (first time opening it after a reload).
  function restoreProjectConfig(id: string) {
    if (state.configByProject[id] || !id) return;
    api.crawl
      .getLastCrawlConfig(id)
      .then((cfg) => {
        if (!cfg || disposed) return;
        const restored: CrawlFormConfig = {
          seedUrl: cfg.seed_urls?.[0] ?? '',
          listMode: (cfg.url_list?.length ?? 0) > 0,
          urlList: cfg.url_list?.join('\n') ?? '',
          sitemapUrl: cfg.sitemap_url ?? '',
          maxDepth: cfg.max_depth ?? 10,
          maxCrawlTime: cfg.max_crawl_time_secs ?? 3600,
          respectRobots: cfg.respect_robots ?? true,
          checkSitemap: cfg.check_sitemap ?? true,
          checkSemantics: cfg.check_semantics ?? true,
          renderJs: cfg.render_js ?? false,
          renderWaitMs: cfg.render_wait_ms ?? 5000,
          proxyUrl: cfg.proxy?.url ?? '',
          proxyUser: cfg.proxy?.username ?? '',
          proxyPass: cfg.proxy?.password ?? '',
          cookies: cfg.cookies?.join('\n') ?? '',
          siteUser: cfg.site_auth?.username ?? '',
          sitePass: cfg.site_auth?.password ?? '',
        };
        state.configByProject[id] = restored;
        if (state.selectedProjectId === id) {
          applyFormConfig(restored);
          if (!state.seedUrl) state.seedUrl = restored.seedUrl;
        }
      })
      .catch((e) => console.error('[Crawler] Failed to restore last crawl config:', e));
  }

  function selectProject(id: string) {
    if (state.selectedProjectId && state.selectedProjectId !== id) {
      state.seedUrlsByProject[state.selectedProjectId] = state.seedUrl;
      state.urlListByProject[state.selectedProjectId] = state.urlList;
      state.configByProject[state.selectedProjectId] = captureFormConfig();
    }
    state.selectedProjectId = id;
    const local = state.configByProject[id];
    if (local) {
      applyFormConfig(local);
      state.seedUrl = local.seedUrl;
      state.urlList = local.urlList;
    } else {
      state.seedUrl = state.seedUrlsByProject[id] ?? '';
      state.urlList = state.urlListByProject[id] ?? '';
    }
    state.status = 'idle';
    state.progress = { crawled: 0, queued: 0, current: '', errors: 0 };
    state.results = { items: [], total: 0, page: 1, page_size: 50 };
    state.filterOptions = null;
    state.currentPage = 1;
    state.error = '';
    state.sitemapInfo = '';
    state.resumableInfo = null;
    state.showResumeDialog = false;
    state.streamedCount = 0;
    state.expandedIssueUrl = '';
    state.activeFilters.issueType = '';
    state.activeTab = 'results';
    state.detailPageId = '';
    restoreProjectConfig(id);
    loadResults(1);
    checkResumable();
    checkRunningCrawl();
  }

  async function checkRunningCrawl() {
    if (!state.selectedProjectId || disposed) return;
    try {
      const runningIds = await api.crawl.getRunningCrawls();
      if (disposed) return;
      if (runningIds.includes(state.selectedProjectId)) {
        state.status = 'running';
        pollCrawlProgress();
      }
    } catch (e) {
      console.error('[Crawler] Failed to check running crawls:', e);
    }
  }

  async function pollCrawlProgress() {
    if (disposed) return;
    if (progressPollTimer) clearInterval(progressPollTimer);
    progressPollTimer = setInterval(async () => {
      if (disposed || state.status !== 'running' || !state.selectedProjectId) {
        clearInterval(progressPollTimer!);
        progressPollTimer = null;
        return;
      }
      try {
        const p = await api.crawl.getCrawlStatus(state.selectedProjectId);
        if (p) {
          state.progress.crawled = p.urls_crawled;
          state.progress.queued = p.urls_queued;
          state.progress.current = p.current_url;
          state.progress.errors = p.errors;
        } else {
          state.status = 'completed';
          clearInterval(progressPollTimer!);
          progressPollTimer = null;
          loadResults(1);
        }
      } catch (e) {
        console.error('[Crawler] Failed to poll progress:', e);
      }
    }, 1000);
  }

  async function checkResumable() {
    if (!state.selectedProjectId) return;
    try {
      const info = await api.crawl.checkResumableCrawl(state.selectedProjectId);
      state.resumableInfo = info;
    } catch (e) {
      console.error('[Crawler] Failed to check resumable:', e);
    }
  }

  async function createProject() {
    if (!state.newProjectName.trim()) return;
    try {
      const project = await api.projects.createProject(state.newProjectName.trim());
      state.newProjectName = '';
      await loadProjects();
      selectProject(project.id);
    } catch (e) {
      state.error = String(e);
    }
  }

  async function startRename(id: string, currentName: string) {
    state.renamingProjectId = id;
    state.renamingName = currentName;
  }

  async function confirmRename() {
    if (!state.renamingName.trim()) return;
    try {
      await api.projects.renameProject(state.renamingProjectId, state.renamingName.trim());
      state.renamingProjectId = '';
      state.renamingName = '';
      await loadProjects();
    } catch (e) {
      state.error = String(e);
    }
  }

  async function cancelRename() {
    state.renamingProjectId = '';
    state.renamingName = '';
  }

  function requestDelete(id: string) {
    state.deletePendingId = id;
    state.deleteDialogOpen = true;
  }

  function closeDelete() {
    state.deleteDialogOpen = false;
    state.deletePendingId = null;
  }

  async function deleteProject(id: string) {
    closeDelete();
    const wasSelected = state.selectedProjectId === id;
    const prevSelected = state.selectedProjectId;
    const prevResults = state.results;
    const prevStatus = state.status;
    const prevProgress = state.progress;

    const action: OptimisticAction<Project> = { id, type: 'delete' };

    if (wasSelected) {
      state.selectedProjectId = '';
      state.results = { items: [], total: 0, page: 1, page_size: 50 };
      state.status = 'idle';
      state.progress = { crawled: 0, queued: 0, current: '', errors: 0 };
    }
    projects.add(action);

    try {
      await api.projects.deleteProject(id);
      projectsBase = projectsBase.filter((p) => p.id !== id);
    } catch (e) {
      if (wasSelected) {
        state.selectedProjectId = prevSelected;
        state.results = prevResults;
        state.status = prevStatus;
        state.progress = prevProgress;
        loadResults(1);
        checkResumable();
      }
      state.error = String(e);
      toast.error(m['errors.delete_failed']());
    } finally {
      projects.settle(action);
    }
  }

  // ==================== CRAWL ====================

  async function startCrawl(resume: boolean = false) {
    if (!state.selectedProjectId) return;
    state.configByProject[state.selectedProjectId] = captureFormConfig();
    state.seedUrlsByProject[state.selectedProjectId] = state.seedUrl;
    state.urlListByProject[state.selectedProjectId] = state.urlList;
    const listedUrls = state.listMode ? parseUrlList(state.urlList) : [];
    try {
      state.status = 'running';
      state.error = '';
      state.sitemapInfo = '';
      state.showResumeDialog = false;
      state.resumableInfo = null;
      state.streamedCount = 0;
      state.currentPage = 1;
      state.results = { items: [], total: 0, page: 1, page_size: state.pageSize };
      api.crawl
        .getFavicon((listedUrls[0] ?? state.seedUrl).trim())
        .then((icon) => {
          if (icon) state.siteFavicon = icon;
        })
        .catch(() => {
          state.siteFavicon = '';
        });
      await api.crawl.startCrawl(
        state.selectedProjectId,
        {
          seed_urls: state.listMode ? [] : [state.seedUrl],
          url_list: listedUrls,
          sitemap_url: state.listMode && state.sitemapUrl.trim() ? state.sitemapUrl.trim() : null,
          max_depth: state.maxDepth,
          respect_robots: state.respectRobots,
          check_sitemap: state.checkSitemap,
          check_semantics: state.checkSemantics,
          render_js: state.renderJs,
          render_wait_ms: state.renderWaitMs,
          max_crawl_time_secs: state.maxCrawlTime,
          cookies: state.cookies
            .split('\n')
            .map((c) => c.trim())
            .filter((c) => c.length > 0),
          site_auth:
            state.siteUser.trim() || state.sitePass
              ? { username: state.siteUser, password: state.sitePass }
              : null,
          proxy: state.proxyUrl.trim()
            ? {
                url: state.proxyUrl.trim(),
                username: state.proxyUser.trim() || null,
                password: state.proxyPass || null,
              }
            : null,
        },
        resume
      );
    } catch (e) {
      state.status = 'error';
      state.error = String(e);
      toast.error(String(e));
    }
  }

  function handleStartCrawl() {
    if (state.resumableInfo) {
      state.showResumeDialog = true;
    } else {
      startCrawl(false);
    }
  }

  async function stopCrawl() {
    if (!state.selectedProjectId) return;
    try {
      await api.crawl.stopCrawl(state.selectedProjectId);
      toast.info(m['notifications.crawl_stopped']());
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
    }
  }

  // ==================== RESULTS ====================

  function scheduleResultsRefresh() {
    if (state.activeTab !== 'results') return;
    // Skip polling while the window is hidden: the backend only emits
    // crawl-batch while a crawl is active, so nothing is missed by batching
    // the refresh into a single catch-up call when the tab becomes visible.
    if (document.visibilityState === 'hidden') return;
    if (batchRefreshTimer) return;
    batchRefreshTimer = setTimeout(() => {
      batchRefreshTimer = null;
      runStreamRefresh();
    }, 1000);
  }

  function handleVisibilityChange() {
    if (document.visibilityState === 'visible') {
      scheduleResultsRefresh();
    }
  }

  async function runStreamRefresh() {
    if (streamRefreshing) {
      streamRefreshQueued = true;
      return;
    }
    streamRefreshing = true;
    try {
      await loadResults(state.currentPage, { silent: true });
    } finally {
      streamRefreshing = false;
      if (streamRefreshQueued) {
        streamRefreshQueued = false;
        scheduleResultsRefresh();
      }
    }
  }

  async function loadResults(page: number = 1, opts: { silent?: boolean } = {}) {
    if (!state.selectedProjectId) return;
    const seq = ++resultsRequestSeq;
    state.currentPage = page;
    if (!opts.silent) state.resultsLoading = true;
    try {
      const data = await api.results.getResults({
        projectId: state.selectedProjectId,
        page,
        pageSize: state.pageSize,
        semanticIssueType: state.activeFilters.issueType || null,
        search: state.debouncedSearch || null,
        statusFilter:
          state.activeFilters.statusCodes.length > 0 ? state.activeFilters.statusCodes : null,
        severityFilter:
          state.activeFilters.severities.length > 0 ? state.activeFilters.severities : null,
        depthFilter: state.activeFilters.depth,
        missingTitle: state.activeFilters.missingTitle || null,
        duplicateTitle: state.activeFilters.duplicateTitle || null,
        noindexOnly: state.activeFilters.noindexOnly || null,
        is404: state.activeFilters.is404 || null,
      });
      if (seq !== resultsRequestSeq) return;
      if (
        page === state.results.page &&
        data.total === state.results.total &&
        data.items.length === state.results.items.length
      ) {
        return;
      }
      state.results = data;
      // Refresh the project-wide filter options whenever the result set
      // changed (new crawl data can add statuses/severities/issue types).
      // Fire-and-forget: the filter bar keeps its page-derived fallback
      // until the endpoint answers.
      const pid = state.selectedProjectId;
      api.results
        .getFilterOptions(pid)
        .then((opts) => {
          if (!disposed && state.selectedProjectId === pid) state.filterOptions = opts;
        })
        .catch(() => {
          // Keep the page-derived fallback.
        });
    } catch (e) {
      if (seq === resultsRequestSeq) console.error('[Crawler] Failed to load results:', e);
    } finally {
      // Always clear the spinner for the latest request, even a silent one: a
      // silent stream-refresh superseding an explicit load otherwise leaves
      // `resultsLoading` stuck forever (its `finally` never runs the reset).
      if (seq === resultsRequestSeq) state.resultsLoading = false;
    }
  }

  function handleFilterChange(filters: FilterState) {
    state.activeFilters = filters;
    loadResults(1);
  }

  function goToPage(page: number) {
    if (page < 1 || page > state.totalPages()) return;
    loadResults(page);
  }

  function changePageSize(newSize: number) {
    state.pageSize = newSize;
    state.currentPage = 1;
    loadResults(1);
  }

  function handleFilterIssueType(issueType: string | null) {
    const type = issueType || '';
    if (type) {
      // Clicking an issue from the dashboard resets the remaining filters so
      // the results list matches the dashboard counts, and navigates there.
      state.activeFilters = {
        statusCodes: [],
        severities: [],
        depth: undefined,
        missingTitle: false,
        duplicateTitle: false,
        noindexOnly: false,
        is404: false,
        issueType: type,
      };
      state.activeTab = 'results';
      state.searchQuery = '';
      state.debouncedSearch = '';
    } else {
      state.activeFilters.issueType = '';
    }
    state.currentPage = 1;
    loadResults(1);
  }

  function openDetail(pageId: string) {
    state.detailPageId = pageId;
  }

  function onSearchInput(query: string) {
    state.searchQuery = query;
    if (searchDebounceTimer) clearTimeout(searchDebounceTimer);
    searchDebounceTimer = setTimeout(() => {
      state.debouncedSearch = query;
      state.currentPage = 1;
      loadResults(1);
    }, 400);
  }

  // ==================== EXPORT ====================

  async function exportFull(format: 'xlsx' | 'csv' | 'sitemap') {
    if (!state.selectedProjectId || state.exportProgress.running) return;
    if (format === 'sitemap') {
      await exportSitemap();
      return;
    }
    try {
      const mobile = await api.crawl.isMobile();
      const ext = format === 'xlsx' ? 'xlsx' : 'csv';
      const defaultName = `crawl-results-${state.selectedProjectId}.${ext}`;

      // Show the native save dialog on every platform. On Android this opens the
      // SAF picker (ACTION_CREATE_DOCUMENT) so the user can choose the destination.
      const { save } = await import('@tauri-apps/plugin-dialog');
      const picked = await save({
        defaultPath: defaultName,
        filters: [
          {
            name: format === 'xlsx' ? 'Excel' : 'CSV',
            extensions: [ext],
          },
        ],
      });
      if (!picked) return;
      const path = mobile || picked.toLowerCase().endsWith(`.${ext}`) ? picked : `${picked}.${ext}`;

      state.exportProgress = { running: true, percent: 0, stage: '' };
      const unlisten = await listen<{ stage: string; percent: number }>(
        'export-progress',
        (event) => {
          state.exportProgress = {
            running: true,
            percent: Math.min(event.payload.percent, 100),
            stage: event.payload.stage,
          };
        }
      );

      try {
        await api.exportApi.exportFull(state.selectedProjectId, path, format);
        state.exportProgress = { running: false, percent: 100, stage: '' };
        toast.success(mobile ? m['export.shared']() : `Exported to ${path.split(/[/\\]/).pop()}`);
        if (state.notificationsEnabled) {
          notify(m['notifications.export_complete'](), m['notifications.export_complete_desc']());
        }
        if (exportHideTimer) clearTimeout(exportHideTimer);
        exportHideTimer = setTimeout(() => {
          state.exportProgress = { running: false, percent: 0, stage: '' };
        }, 1500);
      } finally {
        unlisten();
      }
    } catch (e) {
      state.exportProgress = { running: false, percent: 0, stage: '' };
      state.error = String(e);
      toast.error(String(e));
    }
  }

  async function exportSitemap() {
    if (!state.selectedProjectId || state.exportProgress.running) return;
    try {
      const { save } = await import('@tauri-apps/plugin-dialog');
      const picked = await save({
        defaultPath: 'sitemap.xml',
        filters: [{ name: 'XML', extensions: ['xml'] }],
      });
      if (!picked) return;
      const path = picked.toLowerCase().endsWith('.xml') ? picked : `${picked}.xml`;
      state.exportProgress = { running: true, percent: 0, stage: '' };
      try {
        const result = await api.exportApi.exportSitemap(state.selectedProjectId, path);
        state.exportProgress = { running: false, percent: 100, stage: '' };
        toast.success(
          m['export.sitemap_done']({
            count: String(result.total_urls),
            files: String(result.files.length),
          })
        );
      } finally {
        state.exportProgress = { running: false, percent: 0, stage: '' };
      }
    } catch (e) {
      state.exportProgress = { running: false, percent: 0, stage: '' };
      state.error = String(e);
      toast.error(String(e));
    }
  }

  // ==================== TRANSFER (package export / import / WiFi) ====================

  async function exportPackage(
    includeCredentials: boolean,
    lightweight: boolean,
    shareAfter: boolean
  ) {
    if (!state.selectedProjectId || state.transferBusy) return null;
    state.transferBusy = true;
    try {
      const projectId = state.selectedProjectId;
      const mobile = await api.crawl.isMobile();
      const defaultName = `open-crawler-${projectId}.ocproj`;

      let filePath: string;
      if (mobile) {
        filePath = defaultName;
      } else {
        const { save } = await import('@tauri-apps/plugin-dialog');
        const picked = await save({
          defaultPath: defaultName,
          filters: [{ name: 'Open Crawler Package', extensions: ['ocproj'] }],
        });
        if (!picked) return null;
        filePath = picked.toLowerCase().endsWith('.ocproj') ? picked : `${picked}.ocproj`;
      }

      const info = await api.transferApi.exportPackage(
        [projectId],
        filePath,
        lightweight,
        includeCredentials,
        shareAfter,
        false
      );
      state.lastPackage = info;
      toast.success(m['transfer.exported']({ name: info.file_name }));
      return info;
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
      return null;
    } finally {
      state.transferBusy = false;
    }
  }

  // Direct share: export to a managed transfers dir (no save dialog / share
  // sheet) and immediately start the LAN WiFi server so it can be scanned.
  async function exportAndStartWifi(
    includeCredentials: boolean,
    lightweight: boolean,
    minutes?: number
  ) {
    if (!state.selectedProjectId || state.transferBusy) return;
    state.transferBusy = true;
    try {
      const projectId = state.selectedProjectId;
      const name = `open-crawler-${projectId}.ocproj`;
      const info = await api.transferApi.exportPackage(
        [projectId],
        name,
        lightweight,
        includeCredentials,
        false,
        true
      );
      state.lastPackage = info;
      const transfer = await api.transferApi.startTransferServer(info.path, minutes ?? 15);
      state.activeTransfer = transfer;
      toast.success(m['transfer.exported']({ name: info.file_name }));
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
    } finally {
      state.transferBusy = false;
    }
  }

  // Direct share to a nearby device: on mobile this uses the system share
  // sheet (Bluetooth / Nearby); on macOS it opens the native share sheet
  // (AirDrop). Desktop exports silently to the transfers dir first so there
  // is no save dialog.
  async function exportAndShare(includeCredentials: boolean, lightweight: boolean) {
    if (!state.selectedProjectId || state.transferBusy) return;
    const mobile = await api.crawl.isMobile();
    if (mobile) {
      // Mobile: exportPackage handles the busy flag and opens the native
      // share sheet (shareAfter=true) after writing the package.
      await exportPackage(includeCredentials, lightweight, true);
      return;
    }
    state.transferBusy = true;
    try {
      const projectId = state.selectedProjectId;
      const name = `open-crawler-${projectId}.ocproj`;
      const info = await api.transferApi.exportPackage(
        [projectId],
        name,
        lightweight,
        includeCredentials,
        false,
        true
      );
      state.lastPackage = info;
      await api.transferApi.openShareSheet(info.path);
      toast.success(m['transfer.exported']({ name: info.file_name }));
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
    } finally {
      state.transferBusy = false;
    }
  }

  // OBEX Object Push over Bluetooth (Windows/Linux). Silent export, then the
  // package is streamed to the given device address over RFCOMM.
  async function sendViaObex(addr: string, includeCredentials: boolean, lightweight: boolean) {
    if (!state.selectedProjectId || state.btBusy || !addr.trim()) return;
    state.btBusy = true;
    state.btStatus = 'exporting';
    state.btError = '';
    try {
      const projectId = state.selectedProjectId;
      const name = `open-crawler-${projectId}.ocproj`;
      const info = await api.transferApi.exportPackage(
        [projectId],
        name,
        lightweight,
        includeCredentials,
        false,
        true
      );
      state.lastPackage = info;
      state.btStatus = 'sending';
      const unlisten = await listen<TransferProgress>('transfer-progress', (event) => {
        if (event.payload.stage !== 'bluetooth') return;
        state.transferProgress = {
          stage: event.payload.stage,
          processed: event.payload.processed,
          total: event.payload.total,
          percent: Math.min(event.payload.percent, 100),
        };
      });
      try {
        await api.transferApi.btSend(addr.trim(), info.path);
      } finally {
        unlisten();
      }
      state.btStatus = 'complete';
      toast.success(m['transfer.bt.sent']({ name: info.file_name }));
    } catch (e) {
      state.btError = String(e);
      state.btStatus = 'error';
      toast.error(String(e));
    } finally {
      state.btBusy = false;
    }
  }

  async function importPackage(filePath: string, mode: ImportConflictMode) {
    if (state.transferBusy) return { imported: [], skipped: [], warnings: [] } as ImportSummary;
    state.transferBusy = true;
    try {
      const summary = await api.transferApi.importPackage(filePath, mode);
      await loadProjects();
      if (summary.imported.length > 0 && !state.selectedProjectId) {
        selectProject(summary.imported[0].id);
      }
      toast.success(
        m['transfer.imported']({ count: summary.imported.length, skipped: summary.skipped.length })
      );
      for (const w of summary.warnings) toast.warning(w);
      return summary;
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
      return { imported: [], skipped: [], warnings: [] } as ImportSummary;
    } finally {
      state.transferBusy = false;
    }
  }

  // Imports a package received through the system share sheet (Bluetooth /
  // Nearby / files) on mobile. Returns null when the queue is empty.
  async function importSharedIntent(mode: ImportConflictMode) {
    if (state.shareImporting) return null;
    state.shareImporting = true;
    try {
      const summary = await api.transferApi.importSharedIntent(mode);
      if (!summary) return null;
      await loadProjects();
      if (summary.imported.length > 0 && !state.selectedProjectId) {
        selectProject(summary.imported[0].id);
      }
      toast.success(
        m['transfer.imported']({ count: summary.imported.length, skipped: summary.skipped.length })
      );
      for (const w of summary.warnings) toast.warning(w);
      return summary;
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
      return null;
    } finally {
      state.shareImporting = false;
    }
  }

  // Polls the share-target queue once per focus (and once at startup). The
  // intent may be queued before the webview is ready, so this drains any that
  // arrived while the app was closed or in the background.
  function checkIncomingShare() {
    if (!state.initialized || state.shareChecked) return;
    state.shareChecked = true;
    importSharedIntent('skip');
  }

  async function startTransferServer(filePath: string, minutes?: number) {
    if (state.transferBusy) return null;
    state.transferBusy = true;
    try {
      const info = await api.transferApi.startTransferServer(filePath, minutes);
      state.activeTransfer = info;
      return info;
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
      return null;
    } finally {
      state.transferBusy = false;
    }
  }

  async function stopTransferServer() {
    try {
      await api.transferApi.stopTransferServer();
      state.activeTransfer = null;
    } catch (e) {
      state.error = String(e);
      toast.error(String(e));
    }
  }

  // Re-open the WiFi server that was active when the app closed, so a transfer
  // still works after a restart (no need to export again).
  async function restoreTransferServer() {
    if (!state.lastPackage || !persistedActiveTransfer) return;
    try {
      const minutes = Math.max(1, Math.round(persistedActiveTransfer.expires_in_secs / 60));
      const info = await api.transferApi.startTransferServer(state.lastPackage.path, minutes);
      state.activeTransfer = info;
    } catch (e) {
      console.warn('[Transfer] Could not restore active WiFi server:', e);
    }
  }

  async function downloadTransfer(url: string, dest: string) {
    if (state.transferBusy) return;
    state.transferBusy = true;
    state.transferProgress = { stage: 'download', processed: 0, total: 0, percent: 0 };
    const unlisten = await listen<TransferProgress>('transfer-progress', (event) => {
      state.transferProgress = {
        stage: event.payload.stage,
        processed: event.payload.processed,
        total: event.payload.total,
        percent: Math.min(event.payload.percent, 100),
      };
    });
    try {
      await api.transferApi.downloadTransfer(url, dest);
    } finally {
      unlisten();
      state.transferBusy = false;
    }
  }

  // ==================== SELECTORS ====================

  function getSelectedProject() {
    return state.projects.optimistic.find((p) => p.id === state.selectedProjectId);
  }

  state.getSelectedProject = getSelectedProject;
  state.totalPages = () => Math.ceil(state.results.total / state.pageSize);
  state.formatDuration = formatDuration;
  state.selectProject = selectProject;
  state.createProject = createProject;
  state.startRename = startRename;
  state.confirmRename = confirmRename;
  state.cancelRename = cancelRename;
  state.requestDelete = requestDelete;
  state.closeDelete = closeDelete;
  state.deleteProject = deleteProject;
  state.handleStartCrawl = handleStartCrawl;
  state.startCrawl = startCrawl;
  state.stopCrawl = stopCrawl;
  state.loadResults = loadResults;
  state.handleFilterChange = handleFilterChange;
  state.goToPage = goToPage;
  state.changePageSize = changePageSize;
  state.handleFilterIssueType = handleFilterIssueType;
  state.openDetail = openDetail;
  state.onSearchInput = onSearchInput;
  state.exportFull = exportFull;
  state.exportPackage = exportPackage;
  state.exportAndStartWifi = exportAndStartWifi;
  state.exportAndShare = exportAndShare;
  state.sendViaObex = sendViaObex;
  state.importPackage = importPackage;
  state.importSharedIntent = importSharedIntent;
  state.startTransferServer = startTransferServer;
  state.stopTransferServer = stopTransferServer;
  state.downloadTransfer = downloadTransfer;

  return state;
}

export function setAppShell(projectId: string | null = null, isLauncher = false) {
  return setContext(APP_SHELL_KEY, createAppShell(projectId, isLauncher));
}

export function getAppShell() {
  return getContext<AppShell>(APP_SHELL_KEY);
}
