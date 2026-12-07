<script lang="ts">
  import { listen } from '@tauri-apps/api/event';
  import { RefreshCw, Loader2, Globe, Square, ChevronDown, Copy, FileText } from '@lucide/svelte';
  import { m } from '#lib/paraglide/messages.js';
  import {
    getSeoOverview,
    getSeoCategoryIssues,
    getSeoIssuePages,
    getHealthScore,
    runSeoAuditAll,
    getSeoAuditStatus,
    stopSeoAudit,
  } from '#lib/api/seo.ts';
  import type {
    SeoOverview,
    HealthScore,
    SeoAuditProgress,
    SeoIssueCount,
    SeoIssuePage,
  } from '#lib/api/types.ts';
  import { localizeSeoCheck } from '#lib/seo-checks.ts';
  import { seoScoreColor } from '#lib/seo-ui.ts';
  import { cn } from '#lib/utils.js';
  import SeverityBadge from '#lib/components/SeverityBadge.svelte';
  import SeoScoreRing from '#lib/features/seo/SeoScoreRing.svelte';
  import ReportDialog from '#lib/features/seo/ReportDialog.svelte';
  import { navigation } from '#lib/navigation.svelte.ts';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Card, CardContent, CardHeader, CardTitle } from '#lib/components/ui/card/index.js';
  import { Skeleton } from '#lib/components/ui/skeleton/index.js';
  import { Progress } from '#lib/components/ui/progress/index.js';

  let {
    projectId,
  }: {
    projectId: string;
  } = $props();

  let overview = $state<SeoOverview | null>(null);
  let health = $state<HealthScore | null>(null);
  let loading = $state(false);
  let error = $state('');
  let overviewSeq = 0;

  let rerunning = $state(false);
  let rerunProgress = $state<SeoAuditProgress | null>(null);
  let reportOpen = $state(false);
  let progressUnlisten: (() => void) | null = null;

  const CATEGORY_LABELS: Record<string, () => string> = {
    meta: m['seo.category.meta'],
    technical: m['seo.category.technical'],
    social: m['seo.category.social'],
    accessibility: m['seo.category.accessibility'],
    semantic_html: m['seo.category.semantic_html'],
    performance: m['seo.category.performance'],
    ai_readability: m['seo.category.ai_readability'],
    sxo: m['seo.category.sxo'],
    security: m['seo.category.security'],
    compliance: m['seo.category.compliance'],
    links: m['seo.category.links'],
    ai_visibility: m['seo.category.ai_visibility'],
  };

  function categoryLabel(category: string): string {
    return CATEGORY_LABELS[category]?.() ?? category;
  }

  /** The selected category loads its own complete aggregate, not the global top 15. */
  let selectedCategory = $state<string | null>(null);
  let categoryIssues = $state<SeoIssueCount[] | null>(null);
  let categoryIssuesLoading = $state(false);
  let categoryIssuesError = $state('');
  let categoryIssuesSeq = 0;

  const visibleIssues = $derived(
    selectedCategory ? (categoryIssues ?? []) : (overview?.top_issues ?? [])
  );

  async function loadCategoryIssues(category: string) {
    const seq = ++categoryIssuesSeq;
    categoryIssuesLoading = true;
    categoryIssuesError = '';
    try {
      const rows = await getSeoCategoryIssues(projectId, category);
      if (seq !== categoryIssuesSeq || selectedCategory !== category) return;
      categoryIssues = rows;
    } catch (e) {
      if (seq === categoryIssuesSeq && selectedCategory === category) {
        categoryIssuesError = String(e);
      }
    } finally {
      if (seq === categoryIssuesSeq) categoryIssuesLoading = false;
    }
  }

  function clearCategory() {
    selectedCategory = null;
    categoryIssues = null;
    categoryIssuesError = '';
    categoryIssuesSeq++;
  }

  function toggleCategory(category: string): void {
    if (selectedCategory === category) {
      clearCategory();
      return;
    }
    selectedCategory = category;
    categoryIssues = null;
    void loadCategoryIssues(category);
  }

  function scoreColor(score: number): string {
    return seoScoreColor(score);
  }

  /** Health Score band label (E1.3). */
  const HEALTH_BAND_LABELS: Record<string, () => string> = {
    excellent: m['health.excellent'],
    good: m['health.good'],
    fair: m['health.fair'],
    poor: m['health.poor'],
  };

  function healthBandLabel(band: string | null | undefined): string {
    return (band && HEALTH_BAND_LABELS[band]?.()) ?? '';
  }

  /** History points with a score, oldest first. */
  const healthHistory = $derived((health?.history ?? []).filter((p) => p.score != null));

  /** Delta vs. the previous snapshot with a score, null on the first one. */
  const healthDelta = $derived(
    healthHistory.length >= 2
      ? (healthHistory[healthHistory.length - 1].score ?? 0) -
          (healthHistory[healthHistory.length - 2].score ?? 0)
      : null
  );

  const healthDeltaText = $derived.by(() => {
    if (healthDelta == null) return m['health.first_snapshot']();
    if (Math.abs(healthDelta) < 0.05) return m['health.vs_previous_same']();
    if (healthDelta > 0) return m['health.vs_previous_up']({ delta: healthDelta.toFixed(1) });
    return m['health.vs_previous_down']({ delta: healthDelta.toFixed(1) });
  });

  $effect(() => {
    if (!projectId) {
      overview = null;
      health = null;
      error = '';
      rerunning = false;
      rerunProgress = null;
      return;
    }
    const seq = ++overviewSeq;
    clearCategory();
    expandedIssues = new Set();
    issuePages = {};
    issuePageRequests = {};
    rerunning = false;
    rerunProgress = null;
    loading = true;

    let disposed = false;
    const cleanupListeners = () => {
      if (progressUnlisten) {
        progressUnlisten();
        progressUnlisten = null;
      }
    };
    cleanupListeners();

    loadOverview(seq);
    checkRunningAudit(seq);

    (async () => {
      const unProgress = await listen<SeoAuditProgress>('seo-audit-progress', (event) => {
        if (event.payload.project_id !== projectId) return;
        rerunProgress = event.payload;
      });
      const unComplete = await listen<{ project_id: string; cancelled: boolean }>(
        'seo-audit-complete',
        (event) => {
          if (event.payload.project_id !== projectId) return;
          rerunning = false;
          setTimeout(() => {
            rerunProgress = null;
          }, 800);
          loadOverview(++overviewSeq);
        }
      );
      if (disposed) {
        unProgress();
        unComplete();
      } else {
        progressUnlisten = () => {
          unProgress();
          unComplete();
        };
      }
    })().catch((e) => console.error('[Seo] Failed to subscribe:', e));

    return () => {
      disposed = true;
      cleanupListeners();
    };
  });

  async function loadOverview(seq?: number) {
    const current = seq ?? ++overviewSeq;
    loading = true;
    error = '';
    try {
      const data = await getSeoOverview(projectId);
      if (current !== overviewSeq) return;
      overview = data;
      expandedIssues = new Set();
      issuePages = {};
      issuePageRequests = {};
      if (selectedCategory) void loadCategoryIssues(selectedCategory);
      // Health loads independently: a failure here must not blank the overview.
      loadHealth(current);
    } catch (e) {
      if (current === overviewSeq) error = String(e);
    } finally {
      if (current === overviewSeq) loading = false;
    }
  }

  async function loadHealth(seq?: number) {
    const current = seq ?? overviewSeq;
    try {
      const data = await getHealthScore(projectId);
      if (current !== overviewSeq) return;
      health = data;
    } catch (e) {
      console.error('[Seo] Failed to load health score:', e);
    }
  }

  // Re-attach to an audit that is already running in another window or that
  // was started before this panel mounted, so the progress bar stays live.
  async function checkRunningAudit(seq: number) {
    try {
      const status = await getSeoAuditStatus(projectId);
      if (seq !== overviewSeq) return;
      if (status) {
        rerunning = true;
        rerunProgress = status;
      }
    } catch (e) {
      console.error('[Seo] Failed to check running audit:', e);
    }
  }

  async function onReauditAll() {
    if (rerunning) return;
    rerunning = true;
    rerunProgress = { project_id: projectId, processed: 0, total: 0, errors: 0, percent: 0 };
    try {
      await runSeoAuditAll(projectId);
    } catch (e) {
      error = String(e);
    } finally {
      rerunning = false;
      setTimeout(() => {
        rerunProgress = null;
      }, 1200);
      loadOverview();
    }
  }

  async function onCancelAudit() {
    try {
      await stopSeoAudit(projectId);
    } catch (e) {
      console.error('[Seo] Failed to stop audit:', e);
    }
  }

  interface IssuePagesState {
    items: SeoIssuePage[];
    total: number;
    page: number;
    loading: boolean;
    error: string;
  }

  let expandedIssues = $state<Set<string>>(new Set());
  let issuePages = $state<Record<string, IssuePagesState>>({});
  let issuePageRequests: Record<string, symbol> = {};

  async function loadIssuePages(id: string, page: number) {
    const request = Symbol(id);
    issuePageRequests[id] = request;
    const requestedProject = projectId;
    const previous = issuePages[id];
    issuePages[id] = {
      items: previous?.items ?? [],
      total: previous?.total ?? 0,
      page: previous?.page ?? 0,
      loading: true,
      error: '',
    };
    try {
      const result = await getSeoIssuePages(requestedProject, id, page, 10);
      if (issuePageRequests[id] !== request || requestedProject !== projectId) return;
      const current = issuePages[id];
      const merged = page === 1 ? result.pages : [...(current?.items ?? []), ...result.pages];
      const unique = [...new Map(merged.map((item) => [item.page_id, item])).values()];
      issuePages[id] = {
        items: unique,
        total: result.total,
        page: result.page,
        loading: false,
        error: '',
      };
    } catch (e) {
      if (issuePageRequests[id] !== request || requestedProject !== projectId) return;
      issuePages[id] = {
        items: previous?.items ?? [],
        total: previous?.total ?? 0,
        page: previous?.page ?? 0,
        loading: false,
        error: String(e),
      };
    }
  }

  function toggleIssue(id: string) {
    const next = new Set(expandedIssues);
    if (next.has(id)) {
      next.delete(id);
    } else {
      next.add(id);
      if (!issuePages[id]) void loadIssuePages(id, 1);
    }
    expandedIssues = next;
  }

  async function copyToClipboard(text: string) {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.left = '-9999px';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
      }
    } catch {
      // Clipboard unavailable
    }
  }
</script>

{#if loading && !overview}
  <div class="seo-site-loading">
    <Skeleton class="h-24 w-full" />
    <Skeleton class="h-24 w-full" />
    <Skeleton class="h-24 w-full" />
  </div>
{:else if error && !overview}
  <div class="seo-site-error">{error}</div>
{:else if overview}
  <div class="seo-site">
    <Card>
      <CardHeader class="flex-row items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Globe class="size-4" />
          <CardTitle>{m['seo.site.title']()}</CardTitle>
        </div>
        <div class="flex items-center gap-2">
          <Button variant="outline" size="sm" class="gap-1.5" onclick={() => (reportOpen = true)}>
            <FileText class="size-3.5" />
            {m['report.open']()}
          </Button>
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={onReauditAll}
            disabled={rerunning}
          >
            {#if rerunning}
              <Loader2 class="size-3.5 animate-spin" />
            {:else}
              <RefreshCw class="size-3.5" />
            {/if}
            {m['seo.site.rerun_all']()}
          </Button>
        </div>
      </CardHeader>
      <CardContent>
        <div class="seo-concepts">
          <h4 class="seo-concepts-title">{m['seo.concepts.title']()}</h4>
          <p class="seo-concepts-subtitle">{m['seo.concepts.subtitle']()}</p>
          <div class="seo-concepts-grid">
            <div class="seo-concept">
              <span class="seo-concept-name">SEO</span>
              <span class="seo-concept-desc">{m['seo.concepts.seo']()}</span>
            </div>
            <div class="seo-concept">
              <span class="seo-concept-name">AEO</span>
              <span class="seo-concept-desc">{m['seo.concepts.aeo']()}</span>
            </div>
            <div class="seo-concept">
              <span class="seo-concept-name">GEO</span>
              <span class="seo-concept-desc">{m['seo.concepts.geo']()}</span>
            </div>
            <div class="seo-concept">
              <span class="seo-concept-name">SXO</span>
              <span class="seo-concept-desc">{m['seo.concepts.sxo']()}</span>
            </div>
            <div class="seo-concept">
              <span class="seo-concept-name">AIO</span>
              <span class="seo-concept-desc">{m['seo.concepts.aio']()}</span>
            </div>
          </div>
        </div>

        {#if rerunning && rerunProgress}
          <div class="seo-site-progress">
            <div class="seo-site-progress-row">
              <span class="seo-site-progress-label">
                {m['seo.site.rerun_all_running']({
                  processed: rerunProgress.processed,
                  total: rerunProgress.total,
                })}
              </span>
              <div class="seo-site-progress-actions">
                {#if rerunProgress.errors > 0}
                  <span class="seo-site-progress-errors">
                    {m['seo.site.progress_errors']({ errors: rerunProgress.errors })}
                  </span>
                {/if}
                <Button
                  variant="ghost"
                  size="xs"
                  class="gap-1 text-muted-foreground"
                  onclick={onCancelAudit}
                >
                  <Square class="size-3" />
                  {m['seo.site.cancel']()}
                </Button>
              </div>
            </div>
            <Progress value={rerunProgress.percent} max={100} />
          </div>
        {/if}

        {#if overview.audited_pages === 0}
          <p class="seo-site-empty">{m['seo.site.empty']()}</p>
        {:else}
          {#if health && health.score != null}
            <div class="seo-health">
              <div class="seo-health-main">
                <SeoScoreRing
                  score={health.score}
                  label={healthBandLabel(health.band)}
                  size={110}
                />
                <div class="seo-health-info">
                  <span class="seo-health-title">{m['health.title']()}</span>
                  <span class="seo-health-subtitle">{m['health.subtitle']()}</span>
                  <div class="seo-health-counts">
                    <span>{m['health.clean']({ count: health.clean_pages })}</span>
                    <span>
                      {m['health.warnings_only']({ count: health.pages_with_warnings_only })}
                    </span>
                    <span>{m['health.with_errors']({ count: health.pages_with_errors })}</span>
                  </div>
                  <span class="seo-health-delta">{healthDeltaText}</span>
                </div>
              </div>
              {#if healthHistory.length > 1}
                <div class="seo-health-history">
                  <span class="seo-health-history-title">{m['health.history']()}</span>
                  <div class="seo-health-bars">
                    {#each healthHistory.slice(-6) as point (point.snapshot_time)}
                      <div
                        class="seo-health-bar"
                        style="height: {Math.round(point.score ?? 0)}%"
                        title="{point.snapshot_time}: {point.score ?? '—'}"
                      ></div>
                    {/each}
                  </div>
                </div>
              {/if}
            </div>
          {/if}

          <div class="seo-site-grid">
            <div class="seo-site-stat seo-site-stat-ring">
              <span class="seo-site-stat-label">{m['seo.site.average']()}</span>
              <SeoScoreRing score={overview.avg_score ?? 0} grade={overview.avg_grade} size={110} />
            </div>
            <div class="seo-site-stat">
              <span class="seo-site-stat-label">{m['seo.site.audited']()}</span>
              <span class="seo-site-stat-value">{overview.audited_pages.toLocaleString()}</span>
            </div>
            <div class="seo-site-stat">
              <span class="seo-site-stat-label">{m['seo.site.coverage']()}</span>
              <span class="seo-site-stat-value">
                {Math.round((overview.audited_pages / Math.max(1, overview.total_pages)) * 100)}%
              </span>
              <Progress
                value={(overview.audited_pages / Math.max(1, overview.total_pages)) * 100}
                max={100}
                class="h-1.5 mt-1"
              />
            </div>
          </div>

          {#if overview.category_averages.length > 0}
            <div class="seo-site-section">
              <h4 class="seo-site-title">{m['seo.site.categories']()}</h4>
              <div class="seo-site-cats">
                {#each overview.category_averages as cat (cat.category)}
                  <button
                    type="button"
                    class="seo-site-cat"
                    class:selected={selectedCategory === cat.category}
                    onclick={() => toggleCategory(cat.category)}
                    aria-pressed={selectedCategory === cat.category}
                    title={m['seo.site.filter_category']({ category: categoryLabel(cat.category) })}
                  >
                    <div class="seo-site-cat-head">
                      <span class="seo-site-cat-name">{categoryLabel(cat.category)}</span>
                      <span class="seo-site-cat-score" style="color: {scoreColor(cat.avg_score)}">
                        {Math.round(cat.avg_score)}
                      </span>
                    </div>
                    <Progress value={cat.avg_score} max={100} class="h-1.5" />
                  </button>
                {/each}
              </div>
              {#if selectedCategory}
                <button type="button" class="seo-site-filter-clear" onclick={clearCategory}>
                  {m['seo.site.clear_filter']({ category: categoryLabel(selectedCategory) })}
                </button>
              {/if}
            </div>
          {/if}

          {#if selectedCategory || overview.top_issues.length > 0}
            <div class="seo-site-section">
              <h4 class="seo-site-title">
                {selectedCategory
                  ? m['seo.site.category_opportunities']({
                      category: categoryLabel(selectedCategory),
                    })
                  : m['seo.site.top_issues']()}
              </h4>
              <p class="seo-site-order-note">{m['seo.site.ordered_by_impact']()}</p>
              {#if selectedCategory && categoryIssuesLoading && !categoryIssues}
                <div class="seo-site-issues">
                  <Skeleton class="h-16 w-full" />
                  <Skeleton class="h-16 w-full" />
                </div>
              {:else if selectedCategory && categoryIssuesError}
                <p class="seo-site-error">{categoryIssuesError}</p>
              {:else if visibleIssues.length === 0}
                <p class="seo-site-empty">
                  {m['seo.site.no_issues_in_category']({
                    category: categoryLabel(selectedCategory ?? ''),
                  })}
                  <button type="button" class="seo-site-filter-clear" onclick={clearCategory}>
                    {m['seo.site.clear_filter_only']()}
                  </button>
                </p>
              {:else}
                <div class="seo-site-issues">
                  {#each visibleIssues as issue (issue.id)}
                    {@const localized = localizeSeoCheck(
                      issue.id,
                      issue.message,
                      issue.guidance,
                      issue.evidence
                    )}
                    {@const open = expandedIssues.has(issue.id)}
                    <div class="seo-site-issue">
                      <SeverityBadge severity={issue.severity} count={issue.occurrences} />
                      <span class="seo-site-impact" title={m['seo.site.ordered_by_impact']()}>
                        {m['seo.site.impact']({ score: issue.impact_score })}
                      </span>
                      <div class="seo-site-issue-body">
                        <span class="seo-site-issue-message">
                          {localized.message}
                          <span class="seo-site-issue-count">
                            · {m['seo.site.occurrences']({ count: issue.occurrences })}
                          </span>
                        </span>
                        <span class="seo-site-issue-guidance">{localized.guidance}</span>
                        <button
                          type="button"
                          class="seo-site-issue-toggle"
                          onclick={() => toggleIssue(issue.id)}
                          aria-expanded={open}
                        >
                          <ChevronDown
                            class={cn(
                              'size-3.5 transition-transform duration-200',
                              open && 'rotate-180'
                            )}
                          />
                          <span>{open ? m['seo.site.collapse']() : m['seo.site.expand']()}</span>
                        </button>
                        {#if open}
                          <div class="seo-site-issue-detail">
                            {#if localized.fix || localized.expected}
                              <div class="seo-fix-block">
                                {#if localized.fix}
                                  <div class="seo-fix-line">
                                    <span class="seo-fix-label">{m['seo.fix']()}</span>
                                    <span class="seo-fix-text">{localized.fix}</span>
                                  </div>
                                {/if}
                                {#if localized.expected}
                                  <div class="seo-fix-line">
                                    <span class="seo-fix-label">{m['seo.expected']()}</span>
                                    <pre class="seo-expected-code"><code>{localized.expected}</code
                                      ></pre>
                                  </div>
                                {/if}
                              </div>
                            {/if}
                            {#if localized.docs}
                              <div class="seo-fix-line">
                                <span class="seo-fix-label">{m['seo.docs']()}</span>
                                <a
                                  href={localized.docs}
                                  target="_blank"
                                  rel="noreferrer"
                                  class="seo-docs-link"
                                >
                                  {m['seo.docs_link']()}
                                </a>
                              </div>
                            {/if}
                            {#if issue.examples?.length}
                              <div class="seo-examples">
                                {#each issue.examples.slice(0, 3) as ex, i (i)}
                                  <div class="seo-example">
                                    {#if ex.element}
                                      <code class="seo-example-element">{ex.element}</code>
                                    {/if}
                                    {#if ex.snippet}
                                      <pre class="seo-example-snippet"><code>{ex.snippet}</code
                                        ></pre>
                                    {/if}
                                    {#if ex.xpath}
                                      <button
                                        type="button"
                                        class="seo-example-xpath"
                                        onclick={() => copyToClipboard(ex.xpath ?? '')}
                                      >
                                        <Copy class="size-3" />
                                        <code>{ex.xpath}</code>
                                      </button>
                                    {/if}
                                  </div>
                                {/each}
                              </div>
                            {/if}
                            <div class="seo-affected-pages">
                              <div class="seo-affected-head">
                                <span>{m['seo.site.affected_pages']()}</span>
                                {#if issuePages[issue.id]?.total}
                                  <span>
                                    {m['seo.site.pages_loaded']({
                                      loaded: issuePages[issue.id].items.length,
                                      total: issuePages[issue.id].total,
                                    })}
                                  </span>
                                {/if}
                              </div>
                              {#if issuePages[issue.id]?.error}
                                <p class="seo-site-error">{issuePages[issue.id].error}</p>
                              {/if}
                              {#each issuePages[issue.id]?.items ?? [] as affected (affected.page_id)}
                                <button
                                  type="button"
                                  class="seo-affected-page"
                                  onclick={() => navigation.goToDetail(affected.page_id)}
                                  title={m['seo.site.open_page']({ url: affected.url })}
                                >
                                  <span class="seo-affected-page-text">
                                    <strong>{affected.title || affected.url}</strong>
                                    <small>{affected.url}</small>
                                  </span>
                                  <span
                                    class="seo-affected-page-score"
                                    style="color: {scoreColor(affected.seo_score ?? 0)}"
                                  >
                                    {affected.seo_score == null
                                      ? '—'
                                      : Math.round(affected.seo_score)}
                                  </span>
                                </button>
                              {/each}
                              {#if issuePages[issue.id]?.loading}
                                <Skeleton class="h-9 w-full" />
                              {/if}
                              {#if (issuePages[issue.id]?.items.length ?? 0) < (issuePages[issue.id]?.total ?? 0)}
                                <Button
                                  variant="ghost"
                                  size="sm"
                                  onclick={() =>
                                    loadIssuePages(issue.id, (issuePages[issue.id]?.page ?? 0) + 1)}
                                  disabled={issuePages[issue.id]?.loading}
                                >
                                  {m['comparator.show_more']()}
                                </Button>
                              {/if}
                            </div>
                          </div>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          {:else}
            <p class="seo-site-empty">{m['seo.site.no_issues']()}</p>
          {/if}
        {/if}
      </CardContent>
    </Card>
  </div>

  <ReportDialog bind:open={reportOpen} {projectId} />
{/if}

<style>
  .seo-site-loading {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .seo-site-error {
    color: var(--danger);
    font-size: 0.85rem;
  }

  .seo-site {
    display: flex;
    flex-direction: column;
  }

  .seo-site-progress {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    margin-bottom: 14px;
    background: var(--bg-deep);
    border-radius: 10px;
  }

  .seo-concepts {
    margin-bottom: 18px;
  }

  .seo-concepts-title {
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--text);
    margin: 0;
  }

  .seo-concepts-subtitle {
    font-size: 0.75rem;
    color: var(--text-muted);
    margin: 2px 0 12px;
  }

  .seo-concepts-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 8px;
  }

  .seo-concept {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    background: var(--bg-deep);
    border-radius: 10px;
    box-shadow: var(--neu-pressed-sm);
  }

  .seo-concept-name {
    font-size: 0.82rem;
    font-weight: 700;
    color: var(--text);
  }

  .seo-concept-desc {
    font-size: 0.74rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .seo-site-progress-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .seo-site-progress-label {
    font-size: 0.8rem;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .seo-site-progress-errors {
    font-size: 0.72rem;
    color: var(--danger);
  }

  .seo-site-progress-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .seo-site-empty {
    font-size: 0.85rem;
    color: var(--text-muted);
    margin: 0;
  }

  .seo-health {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
    margin-bottom: 18px;
    background: var(--bg-deep);
    border-radius: 12px;
    box-shadow: var(--neu-pressed-sm);
  }

  .seo-health-main {
    display: flex;
    align-items: center;
    gap: 16px;
  }

  .seo-health-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .seo-health-title {
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--text);
  }

  .seo-health-subtitle {
    font-size: 0.74rem;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .seo-health-counts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    margin-top: 6px;
    font-size: 0.78rem;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .seo-health-delta {
    margin-top: 4px;
    font-size: 0.76rem;
    font-weight: 600;
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }

  .seo-health-history {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .seo-health-history-title {
    font-size: 0.72rem;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .seo-health-bars {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    height: 36px;
  }

  .seo-health-bar {
    width: 18px;
    min-height: 2px;
    background: var(--accent);
    border-radius: 3px 3px 0 0;
    opacity: 0.85;
  }

  .seo-site-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 12px;
    margin-bottom: 18px;
  }

  .seo-site-stat {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px 16px;
    background: var(--bg-deep);
    border-radius: 12px;
    box-shadow: var(--neu-pressed-sm);
  }

  .seo-site-stat-label {
    font-size: 0.72rem;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .seo-site-stat-value {
    font-size: 1.6rem;
    font-weight: 700;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .seo-site-section {
    margin-top: 4px;
  }

  .seo-site-title {
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--text);
    margin: 0 0 10px;
  }

  .seo-site-order-note {
    font-size: 0.72rem;
    color: var(--text-muted);
    margin: -6px 0 10px;
  }

  .seo-site-impact {
    flex-shrink: 0;
    font-size: 0.68rem;
    font-weight: 700;
    color: var(--accent);
    background: var(--bg-card);
    border-radius: 999px;
    padding: 2px 8px;
    margin-top: 2px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .seo-site-cats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 12px;
  }

  .seo-site-stat-ring {
    align-items: flex-start;
  }

  .seo-site-cat {
    display: flex;
    flex-direction: column;
    gap: 4px;
    /* The category row is a button (click filters the issues, T16). */
    background: none;
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 6px 8px;
    margin: -6px -8px;
    cursor: pointer;
    text-align: left;
    font: inherit;
    color: inherit;
  }

  .seo-site-cat:hover {
    background: var(--bg-deep);
  }

  .seo-site-cat.selected {
    border-color: var(--accent);
    background: var(--bg-deep);
  }

  .seo-site-filter-clear {
    background: none;
    border: none;
    padding: 0;
    margin-top: 10px;
    cursor: pointer;
    font: inherit;
    font-size: 0.8rem;
    color: var(--accent);
    text-decoration: underline;
  }

  .seo-site-cat-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .seo-site-cat-name {
    font-size: 0.78rem;
    color: var(--text-secondary);
  }

  .seo-site-cat-score {
    font-size: 0.82rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .seo-site-issues {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .seo-site-issue {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    background: var(--bg-deep);
    border-radius: 10px;
    box-shadow: var(--neu-pressed-sm);
  }

  .seo-site-issue-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .seo-site-issue-message {
    font-size: 0.82rem;
    font-weight: 500;
    color: var(--text);
  }

  .seo-site-issue-count {
    font-weight: 400;
    color: var(--text-muted);
  }

  .seo-site-issue-guidance {
    font-size: 0.75rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .seo-site-issue-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 4px;
    font-size: 0.7rem;
    font-weight: 600;
    color: var(--text-secondary);
    background: none;
    border: none;
    cursor: pointer;
    padding: 3px 6px;
    border-radius: 6px;
    width: fit-content;
    transition:
      color var(--transition-fast),
      background var(--transition-fast);
  }
  .seo-site-issue-toggle:hover {
    color: var(--accent);
    background: var(--bg-card);
  }

  .seo-site-issue-detail {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 8px;
    padding-top: 8px;
    border-top: 1px dashed var(--border, var(--bg-card));
  }

  .seo-affected-pages {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: min(100%, 420px);
    padding-top: 4px;
  }

  .seo-affected-head {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 0.7rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .seo-affected-page {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
    padding: 7px 9px;
    border: 1px solid var(--border, var(--bg-card));
    border-radius: 7px;
    background: var(--bg-card);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }

  .seo-affected-page:hover {
    border-color: var(--accent);
  }

  .seo-affected-page-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    font-size: 0.74rem;
  }

  .seo-affected-page-text strong,
  .seo-affected-page-text small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .seo-affected-page-text small {
    color: var(--text-muted);
    font-size: 0.66rem;
  }

  .seo-affected-page-score {
    flex-shrink: 0;
    font-size: 0.78rem;
    font-weight: 700;
  }

  .seo-fix-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    background: var(--bg-card);
    border-radius: 8px;
    border: 1px solid var(--border, var(--bg-deep));
  }

  .seo-fix-line {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .seo-fix-label {
    font-size: 0.66rem;
    text-transform: uppercase;
    font-weight: 700;
    color: var(--text-muted);
  }

  .seo-fix-text {
    font-size: 0.78rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .seo-expected-code {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 0.72rem;
    color: var(--success);
    background: var(--bg-deep);
    padding: 6px 8px;
    border-radius: 6px;
    overflow-x: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .seo-examples {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .seo-example {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 8px;
    background: var(--bg-card);
    border-radius: 8px;
    border: 1px solid var(--border, var(--bg-deep));
  }

  .seo-example-element {
    font-family: var(--font-mono);
    font-size: 0.72rem;
    color: var(--info);
  }

  .seo-example-snippet {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 0.7rem;
    color: var(--text-secondary);
    background: var(--bg-deep);
    padding: 6px 8px;
    border-radius: 6px;
    overflow-x: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .seo-example-xpath {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.68rem;
    color: var(--purple);
    background: none;
    border: none;
    cursor: pointer;
    padding: 2px 4px;
    border-radius: 4px;
    text-align: left;
    max-width: 100%;
  }
  .seo-example-xpath:hover {
    color: var(--text);
    background: var(--bg-deep);
  }
  .seo-example-xpath code {
    font-family: var(--font-mono);
    font-size: 0.68rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (max-width: 767px) {
    .seo-site-issue,
    .seo-fix-block,
    .seo-example,
    .seo-affected-pages {
      min-width: 0;
      max-width: 100%;
    }

    .seo-site-issue {
      flex-wrap: wrap;
      padding: 12px;
    }

    .seo-site-issue-body,
    .seo-site-issue-detail,
    .seo-fix-line {
      width: 100%;
      min-width: 0;
    }

    .seo-site-issue-message,
    .seo-site-issue-guidance,
    .seo-fix-text,
    .seo-example-element {
      overflow-wrap: anywhere;
    }

    .seo-site-issue-toggle,
    .seo-example-xpath {
      min-height: 44px;
      padding: 8px 4px;
    }

    .seo-affected-head {
      flex-wrap: wrap;
    }

    .seo-affected-page {
      min-height: 52px;
      align-items: flex-start;
    }

    .seo-affected-page-text strong,
    .seo-affected-page-text small {
      overflow: visible;
      text-overflow: clip;
      white-space: normal;
      overflow-wrap: anywhere;
    }

    .seo-expected-code,
    .seo-example-snippet {
      max-width: 100%;
      overflow-x: hidden;
      overflow-wrap: anywhere;
      word-break: break-word;
    }

    .seo-example-xpath {
      display: flex;
      width: 100%;
    }

    .seo-example-xpath code {
      overflow: visible;
      text-overflow: clip;
      white-space: normal;
      overflow-wrap: anywhere;
    }

    :global(.seo-site button) {
      min-height: 44px;
    }
  }
</style>
