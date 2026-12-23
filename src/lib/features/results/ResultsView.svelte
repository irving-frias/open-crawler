<script lang="ts">
  import { m } from '#lib/paraglide/messages.js';
  import { RefreshCw, Square, X } from '@lucide/svelte';
  import { listen } from '@tauri-apps/api/event';
  import { toast } from 'svelte-sonner';
  import {
    countFailedPages,
    getRecrawlStatus,
    startBulkRecrawl,
    stopRecrawl,
  } from '#lib/api/results.ts';
  import type { RecrawlComplete, RecrawlProgress } from '#lib/api/types.ts';
  import { Button } from '#lib/components/ui/button/index.js';
  import { cn } from '#lib/utils.js';
  import { Label } from '#lib/components/ui/label/index.js';
  import { Badge } from '#lib/components/ui/badge/index.js';
  import { Skeleton } from '#lib/components/ui/skeleton/index.js';
  import * as Select from '#lib/components/ui/select/index.js';
  import FilterBar, { type FilterState } from '#lib/features/results/FilterBar.svelte';
  import ResultsTable from '#lib/features/results/ResultsTable.svelte';
  import Pagination from '#lib/features/results/Pagination.svelte';
  import { translateIssueName } from '#lib/i18n-issues.ts';
  import { loadTabComponent, type LazyTabId } from '#lib/tabs.ts';
  import type { ResultsState, TabValue } from '#lib/app.svelte.ts';
  import type { FilterOptions } from '#lib/api/types.ts';
  import Breadcrumbs from '#lib/features/navigation/Breadcrumbs.svelte';
  import { navigation } from '#lib/navigation.svelte.ts';

  let {
    activeTab = $bindable('results' as TabValue),
    results,
    resultsLoading,
    currentPage,
    pageSize,
    pageSizeSelect = $bindable(),
    filters,
    filterOptions,
    debouncedSearch,
    expandedIssueUrl = $bindable(),
    selectedProjectId,
    projectName,
    onPageSizeChange,
    onGoToPage,
    onOpenDetail,
    onSearch,
    onFilterChange,
    onFilterIssueType,
    onClearFilter,
    onRecrawlDone,
  }: {
    activeTab: TabValue;
    results: ResultsState;
    resultsLoading: boolean;
    currentPage: number;
    pageSize: number;
    pageSizeSelect: string;
    filters: FilterState;
    filterOptions: FilterOptions | null;
    debouncedSearch: string;
    expandedIssueUrl: string;
    selectedProjectId: string;
    projectName: string;
    onPageSizeChange: (size: number) => void;
    onGoToPage: (page: number) => void;
    onOpenDetail: (pageId: string) => void;
    onSearch: (query: string) => void;
    onFilterChange: (filters: FilterState) => void;
    onFilterIssueType: (issueType: string | null) => void;
    onClearFilter: () => void;
    onRecrawlDone?: () => void;
  } = $props();

  let selectedIds = $state<string[]>([]);
  let failedCount = $state(0);
  let recrawl = $state<RecrawlProgress | null>(null);
  let recrawlStarting = $state(false);
  let recrawlStopping = $state(false);
  let failedSeq = 0;
  let statusSeq = 0;

  async function refreshFailedCount(pid = selectedProjectId) {
    if (!pid) {
      failedCount = 0;
      return;
    }
    const seq = ++failedSeq;
    try {
      const count = await countFailedPages(pid);
      if (seq === failedSeq && pid === selectedProjectId) failedCount = count;
    } catch {
      // The button simply stays hidden; the results table still works.
    }
  }

  $effect(() => {
    const pid = selectedProjectId;
    selectedIds = [];
    recrawl = null;
    recrawlStopping = false;
    failedCount = 0;
    if (!pid) return;
    const seq = ++statusSeq;
    getRecrawlStatus(pid)
      .then((progress) => {
        if (seq === statusSeq && pid === selectedProjectId) recrawl = progress;
      })
      .catch(() => {
        // No running recrawl reported.
      });
    refreshFailedCount(pid);
  });

  $effect(() => {
    let disposed = false;
    let unlistenProgress: (() => void) | undefined;
    let unlistenComplete: (() => void) | undefined;
    Promise.all([
      listen<RecrawlProgress>('recrawl-progress', (event) => {
        if (event.payload.project_id === selectedProjectId) recrawl = event.payload;
      }),
      listen<RecrawlComplete>('recrawl-complete', (event) => {
        if (event.payload.project_id !== selectedProjectId) return;
        recrawl = null;
        recrawlStopping = false;
        if (event.payload.cancelled) {
          toast.warning(
            m['recrawl.cancelled']({
              processed: event.payload.processed.toLocaleString(),
              total: event.payload.total.toLocaleString(),
            })
          );
        } else {
          toast.success(
            m['recrawl.done']({
              succeeded: event.payload.succeeded.toLocaleString(),
              failed: event.payload.failed.toLocaleString(),
            })
          );
        }
        selectedIds = [];
        refreshFailedCount();
        onRecrawlDone?.();
      }),
    ])
      .then(([progress, complete]) => {
        if (disposed) {
          progress();
          complete();
        } else {
          unlistenProgress = progress;
          unlistenComplete = complete;
        }
      })
      .catch(() => {
        // Event bridge unavailable (non-Tauri test/runtime): the bulk actions
        // still report their initial progress state.
      });
    return () => {
      disposed = true;
      unlistenProgress?.();
      unlistenComplete?.();
    };
  });

  async function startBulkRecrawlScope(scope: 'failed' | 'selected') {
    if (!selectedProjectId || recrawlStarting || recrawl) return;
    recrawlStarting = true;
    try {
      const initial = await startBulkRecrawl(
        selectedProjectId,
        scope,
        scope === 'selected' ? selectedIds : null
      );
      if (initial.total === 0) {
        toast.info(m['recrawl.nothing']());
        return;
      }
      // An event may have arrived before the command resolved; keep the most
      // advanced snapshot (cast because TS narrowed `recrawl` before the await
      // and cannot see the event handler mutating it).
      const current = recrawl as RecrawlProgress | null;
      if (!current || initial.processed > current.processed) recrawl = initial;
    } catch (e) {
      toast.error(String(e));
    } finally {
      recrawlStarting = false;
    }
  }

  async function stopBulkRecrawl() {
    if (!selectedProjectId || !recrawl || recrawlStopping) return;
    recrawlStopping = true;
    try {
      await stopRecrawl(selectedProjectId);
    } catch (e) {
      toast.error(String(e));
      recrawlStopping = false;
    }
  }

  // Record tab switches made from the tab UI in the navigation history
  // (T17 §4.2); programmatic switches already record themselves.
  let prevTab = $state<TabValue>(activeTab);
  $effect(() => {
    const t = activeTab;
    if (t !== prevTab) {
      navigation.noteTabChange(prevTab, t);
      prevTab = t;
    }
  });

  // Filter/search/page edits keep the persisted context current (T17 §4.2).
  function handleFilterChangeWrapped(f: FilterState) {
    onFilterChange(f);
    navigation.noteContextChange();
  }

  function handleSearchWrapped(query: string) {
    onSearch(query);
    navigation.noteContextChange();
  }

  function handleGoToPageWrapped(page: number) {
    onGoToPage(page);
    navigation.noteContextChange();
  }

  const totalPages = $derived(Math.ceil(results.total / pageSize));

  const components = $state<Partial<Record<LazyTabId, any>>>({});

  $effect(() => {
    const id = activeTab;
    if (id !== 'results' && !components[id]) {
      loadTabComponent(id).then((c) => (components[id] = c));
    }
  });
</script>

<section id="results-view" class="results-section">
  <Breadcrumbs {projectName} />

  {#if activeTab === 'results'}
    <div class="results-toolbar">
      <div class="page-size-selector">
        <Label for="pageSizeSelect">{m['results.page_size_show']()}</Label>
        <Select.Root
          type="single"
          bind:value={pageSizeSelect}
          onValueChange={(v) => {
            if (v) onPageSizeChange(parseInt(v, 10));
          }}
        >
          <Select.Trigger id="pageSizeSelect" class="w-20">
            {pageSizeSelect}
          </Select.Trigger>
          <Select.Content>
            {#each ['25', '50', '100', '200'] as size (size)}
              <Select.Item value={size}>{size}</Select.Item>
            {/each}
          </Select.Content>
        </Select.Root>
      </div>
      <div class="toolbar-actions">
        {#if filters.issueType}
          <Badge variant="secondary" class="gap-1.5 px-3 py-1">
            {m['results.filtered_by']({ type: translateIssueName(filters.issueType) })}
            <Button
              variant="ghost"
              size="xs"
              class="btn-clear-filter size-5"
              onclick={onClearFilter}
              aria-label={m['results.clear_filter']()}
              title={m['results.clear_filter']()}
            >
              <X class="size-3" />
            </Button>
          </Badge>
        {/if}
        {#if failedCount > 0}
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={() => startBulkRecrawlScope('failed')}
            disabled={recrawl !== null || recrawlStarting}
            title={m['recrawl.failed_hint']()}
          >
            <RefreshCw class={cn('size-3.5', recrawlStarting && 'animate-spin')} />
            {m['recrawl.failed']({ count: failedCount.toLocaleString() })}
          </Button>
        {/if}
        {#if selectedIds.length > 0}
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={() => startBulkRecrawlScope('selected')}
            disabled={recrawl !== null || recrawlStarting}
          >
            <RefreshCw class="size-3.5" />
            {m['recrawl.selected']({ count: selectedIds.length.toLocaleString() })}
          </Button>
        {/if}
      </div>
    </div>

    {#if recrawl}
      <div class="recrawl-banner" role="status" aria-live="polite">
        <div class="recrawl-info">
          <RefreshCw class="size-4 animate-spin" />
          <span>
            {m['recrawl.progress']({
              processed: recrawl.processed.toLocaleString(),
              total: recrawl.total.toLocaleString(),
            })}
          </span>
        </div>
        <div class="recrawl-track" aria-hidden="true">
          <div
            class="recrawl-fill"
            style={`width: ${Math.min(100, Math.max(0, Math.round(recrawl.percent)))}%`}
          ></div>
        </div>
        <Button
          variant="outline"
          size="xs"
          class="gap-1.5"
          onclick={stopBulkRecrawl}
          disabled={recrawlStopping}
        >
          <Square class="size-3" />
          {m['recrawl.stop']()}
        </Button>
      </div>
    {/if}

    <FilterBar
      items={results.items}
      {filters}
      options={filterOptions}
      onFilter={handleFilterChangeWrapped}
    />

    {#if resultsLoading}
      <div class="results-skeleton">
        <Skeleton class="h-10 w-full" />
        <Skeleton class="h-10 w-full" />
        <Skeleton class="h-10 w-full" />
        <Skeleton class="h-10 w-full" />
        <Skeleton class="h-10 w-3/4" />
      </div>
    {:else}
      <ResultsTable
        bind:expandedUrl={expandedIssueUrl}
        bind:selectedIds
        items={results.items}
        onDetail={onOpenDetail}
        searchQuery={debouncedSearch}
        onSearch={handleSearchWrapped}
      />

      {#if totalPages > 1}
        <Pagination
          {currentPage}
          {totalPages}
          total={results.total}
          {pageSize}
          onGoToPage={handleGoToPageWrapped}
        />
      {/if}
    {/if}
  {/if}

  <!-- Lazy tab panels are kept mounted once loaded (keep-alive) and only
       hidden, so switching tabs preserves each tab's scroll/filter state. -->
  <div class="tab-panel" hidden={activeTab !== 'overview'}>
    {#if components.overview}
      {@const Overview = components.overview}
      <Overview projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'dashboard'}>
    {#if components.dashboard}
      {@const IssuesDashboard = components.dashboard}
      <IssuesDashboard
        projectId={selectedProjectId}
        {onFilterIssueType}
        activeFilter={filters.issueType}
      />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'site_tree'}>
    {#if components.site_tree}
      {@const Tree = components.site_tree}
      <Tree projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'comparator'}>
    {#if components.comparator}
      {@const Comparator = components.comparator}
      <Comparator projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'duplicates'}>
    {#if components.duplicates}
      {@const Duplicates = components.duplicates}
      <Duplicates projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'keywords'}>
    {#if components.keywords}
      {@const Keywords = components.keywords}
      <Keywords projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'redirects'}>
    {#if components.redirects}
      {@const Redirects = components.redirects}
      <Redirects projectId={selectedProjectId} {onOpenDetail} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'schedule'}>
    {#if components.schedule}
      {@const SchedulePanel = components.schedule}
      <SchedulePanel projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'seo'}>
    {#if components.seo}
      {@const SiteSeo = components.seo}
      <SiteSeo projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'links'}>
    {#if components.links}
      {@const LinkPanel = components.links}
      <LinkPanel projectId={selectedProjectId} />
    {/if}
  </div>
  <div class="tab-panel" hidden={activeTab !== 'extraction'}>
    {#if components.extraction}
      {@const ExtractionPanel = components.extraction}
      <ExtractionPanel projectId={selectedProjectId} />
    {/if}
  </div>
</section>

<style>
  section {
    background: var(--bg-card);
    border: none;
    border-radius: var(--radius-xl);
    padding: var(--space-lg);
    box-shadow: var(--neu-raised-md);
  }

  .results-toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 12px;
  }

  .page-size-selector {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 0.9rem;
    color: var(--text-secondary);
  }

  .toolbar-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .recrawl-banner {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-bottom: 12px;
    padding: 8px 12px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--accent);
    background: var(--accent-subtle);
    font-size: 0.85rem;
    color: var(--text);
  }

  .recrawl-info {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .recrawl-track {
    flex: 1 1 120px;
    height: 6px;
    border-radius: 999px;
    background: var(--bg-hover);
    overflow: hidden;
  }

  .recrawl-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
    transition: width var(--transition-base);
  }

  .results-skeleton {
    display: flex;
    flex-direction: column;
    gap: 8px;
    border-radius: var(--radius-lg);
    border: none;
    padding: 12px;
    box-shadow: var(--neu-pressed-sm);
  }

  .tab-panel {
    border-radius: var(--radius-lg);
    border: none;
    padding: 12px;
    box-shadow: var(--neu-pressed-sm);
  }

  .tab-panel[hidden] {
    display: none !important;
  }

  @media (max-width: 767px) {
    section {
      padding: var(--section-padding);
      border-radius: var(--radius-lg);
    }

    .results-toolbar {
      flex-direction: column;
      align-items: flex-start;
      gap: var(--space-sm);
    }
  }

  @media (min-width: 768px) {
    .results-toolbar {
      flex-direction: row;
      justify-content: space-between;
    }
  }
</style>
