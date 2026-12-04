<script lang="ts">
  import { getSemanticIssueCounts } from '#lib/api/results.ts';
  import type { IssueCount } from '#lib/api/types.ts';
  import { m } from '#lib/paraglide/messages.js';
  import { translateIssueName } from '#lib/i18n-issues.ts';
  import {
    ImageOff,
    FileText,
    Text,
    Link2,
    Unlink,
    Heading1,
    List,
    Globe,
    Bot,
    Blocks,
    Monitor,
    Copy,
    Accessibility,
    LayoutGrid,
    TextCursorInput,
    TriangleAlert,
    ChevronRight,
  } from '@lucide/svelte';
  import EmptyState from '#lib/components/EmptyState.svelte';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Skeleton } from '#lib/components/ui/skeleton/index.js';
  import SeverityBadge from '#lib/components/SeverityBadge.svelte';
  import { severityMeta } from '#lib/severity-ui.ts';
  import { cn } from '#lib/utils.js';

  let {
    projectId,
    onFilterIssueType,
    activeFilter = '',
  }: {
    projectId: string;
    onFilterIssueType: (issueType: string | null) => void;
    activeFilter: string;
  } = $props();

  let issueCounts = $state<IssueCount[]>([]);
  let loading = $state(false);
  let error = $state('');
  let countsSeq = 0;

  type Icon = typeof ImageOff;

  const ISSUE_ICONS: Record<string, Icon> = {
    missing_alt: ImageOff,
    image_without_alt: ImageOff,
    missing_title: FileText,
    missing_meta_desc: Text,
    missing_canonical: Link2,
    empty_link: Unlink,
    link_empty: Unlink,
    missing_label: TextCursorInput,
    form_without_label: TextCursorInput,
    missing_h1: Heading1,
    multiple_h1: Heading1,
    heading_skip: List,
    skip_from_h1: List,
    missing_lang: Globe,
    missing_robots: Bot,
    invalid_nesting: Blocks,
    missing_viewport: Monitor,
    duplicate_id: Copy,
    missing_aria: Accessibility,
    missing_main: LayoutGrid,
    missing_header: LayoutGrid,
    missing_footer: LayoutGrid,
    missing_nav: LayoutGrid,
  };

  const DEFAULT_ICON: Icon = TriangleAlert;

  $effect(() => {
    if (projectId) loadCounts();
    else {
      issueCounts = [];
    }
  });

  async function loadCounts() {
    const seq = ++countsSeq;
    loading = true;
    error = '';
    try {
      const data = await getSemanticIssueCounts(projectId);
      if (seq !== countsSeq) return;
      issueCounts = data;
    } catch (e) {
      if (seq === countsSeq) error = String(e);
    } finally {
      if (seq === countsSeq) loading = false;
    }
  }

  function toggleFilter(issueType: string) {
    // Clicking an issue card navigates to the results list filtered by this
    // issue type (handled in the app).
    onFilterIssueType(issueType === activeFilter ? null : issueType);
  }

  function clearFilter() {
    onFilterIssueType(null);
  }

  function formatIssueType(type: string): string {
    return translateIssueName(type);
  }

  function getIcon(issueType: string): Icon {
    return ISSUE_ICONS[issueType] || DEFAULT_ICON;
  }

  function getDominantSeverity(item: { error: number; warning: number; info: number }): string {
    if (item.error > 0) return 'error';
    if (item.warning > 0) return 'warning';
    if (item.info > 0) return 'info';
    return 'neutral';
  }

  let severityTotals = $derived.by(() => {
    const totals: Record<string, number> = { error: 0, warning: 0, info: 0 };
    for (const item of issueCounts) {
      totals[item.severity] = (totals[item.severity] || 0) + item.count;
    }
    return totals;
  });

  let totalIssues = $derived.by(() => {
    const t = severityTotals;
    return t.error + t.warning + t.info;
  });

  let groupedIssues = $derived.by(() => {
    const map = new Map<
      string,
      { issue_type: string; error: number; warning: number; info: number; total: number }
    >();
    for (const item of issueCounts) {
      const existing = map.get(item.issue_type) || {
        issue_type: item.issue_type,
        error: 0,
        warning: 0,
        info: 0,
        total: 0,
      };
      existing[item.severity as 'error' | 'warning' | 'info'] = item.count;
      existing.total += item.count;
      map.set(item.issue_type, existing);
    }
    return Array.from(map.values()).sort((a, b) => b.total - a.total);
  });
</script>

<div class="semantic-dashboard">
  <div class="dashboard-head">
    <h2>{m['dashboard.title']()}</h2>
    {#if activeFilter}
      <Button variant="outline" size="sm" onclick={clearFilter}>
        {m['dashboard.clear_filter']({ type: formatIssueType(activeFilter) })} &times;
      </Button>
    {/if}
  </div>

  <div class="dashboard-body">
    {#if loading}
      <div class="flex flex-col gap-2">
        <Skeleton class="h-12 w-full" />
        <Skeleton class="h-12 w-full" />
        <Skeleton class="h-12 w-3/4" />
      </div>
    {:else if error}
      <div class="dashboard-error">{error}</div>
    {:else if issueCounts.length === 0}
      <EmptyState compact title={m['dashboard.no_issues']()} />
    {:else}
      <!-- Severity Summary Bar -->
      <div class="severity-bar">
        {#if severityTotals.error > 0}
          <div
            class="severity-segment error"
            style="flex: {severityTotals.error}"
            title="{severityTotals.error} errors"
          >
            {severityTotals.error}
          </div>
        {/if}
        {#if severityTotals.warning > 0}
          <div
            class="severity-segment warning"
            style="flex: {severityTotals.warning}"
            title="{severityTotals.warning} warnings"
          >
            {severityTotals.warning}
          </div>
        {/if}
        {#if severityTotals.info > 0}
          <div
            class="severity-segment info"
            style="flex: {severityTotals.info}"
            title="{severityTotals.info} info"
          >
            {severityTotals.info}
          </div>
        {/if}
      </div>
      <div class="severity-legend">
        {#if severityTotals.error > 0}
          <SeverityBadge severity="error" count={severityTotals.error} />
        {/if}
        {#if severityTotals.warning > 0}
          <SeverityBadge severity="warning" count={severityTotals.warning} />
        {/if}
        {#if severityTotals.info > 0}
          <SeverityBadge severity="info" count={severityTotals.info} />
        {/if}
        <span class="legend-total">
          {m['dashboard.total_issues']({ count: totalIssues.toString() })}
        </span>
      </div>

      <!-- Issue Type Cards -->
      <div class="issue-cards">
        {#each groupedIssues as item (item.issue_type)}
          {@const sev = getDominantSeverity(item)}
          {@const Icon = getIcon(item.issue_type)}
          <Button
            variant="ghost"
            class={cn(
              'h-auto w-full justify-start gap-3 rounded-xl border px-4 py-3 text-left transition-all',
              activeFilter === item.issue_type
                ? 'border-primary bg-card ring-1 ring-primary neu-pressed-sm'
                : 'border-transparent bg-background hover:bg-muted hover:text-foreground neu-raised-sm'
            )}
            onclick={() => toggleFilter(item.issue_type)}
          >
            <Icon class="card-icon sev-{sev}" />
            <span class="card-content">
              <span class="card-type">{formatIssueType(item.issue_type)}</span>
              <span class="card-counts">
                {#if item.error > 0}
                  <span class="count-badge error">{severityMeta('error').icon} {item.error}</span>
                {/if}
                {#if item.warning > 0}
                  <span class="count-badge warning">
                    {severityMeta('warning').icon}
                    {item.warning}
                  </span>
                {/if}
                {#if item.info > 0}
                  <span class="count-badge info">{severityMeta('info').icon} {item.info}</span>
                {/if}
                <span class="count-total">{item.total}</span>
              </span>
              <span class="card-hint">{m['dashboard.view_in_results']()}</span>
            </span>
            <ChevronRight class="card-arrow size-4" />
          </Button>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .semantic-dashboard {
    display: flex;
    flex-direction: column;
  }

  .dashboard-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 16px;
  }

  .dashboard-head h2 {
    font-size: 1.15rem;
    color: var(--text);
    margin: 0;
  }

  .dashboard-body {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .dashboard-error {
    padding: 24px;
    text-align: center;
    color: var(--danger);
    font-size: 0.9rem;
  }

  /* Severity Bar */
  .severity-bar {
    display: flex;
    height: 32px;
    border-radius: 8px;
    overflow: hidden;
    gap: 2px;
  }

  .severity-segment {
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 0.75rem;
    font-weight: 700;
    color: white;
    min-width: 28px;
    transition: flex 0.3s ease;
  }
  .severity-segment.error {
    background: var(--danger);
  }
  .severity-segment.warning {
    background: var(--warning);
    color: var(--bg-deep);
  }
  .severity-segment.info {
    background: var(--info);
    color: var(--bg-deep);
  }

  .severity-legend {
    display: flex;
    align-items: center;
    gap: 16px;
    font-size: 0.8rem;
    color: var(--text-secondary);
    flex-wrap: wrap;
  }

  .legend-total {
    margin-left: auto;
    color: var(--text-muted);
    font-style: italic;
  }

  /* Issue Cards */
  .issue-cards {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  :global(.card-icon) {
    width: 36px;
    height: 36px;
    padding: 7px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-card);
    box-shadow: var(--neu-raised-sm);
    border-radius: 12px;
    flex-shrink: 0;
    color: var(--text-secondary);
  }
  :global(.card-icon.sev-error) {
    background: var(--bg-issue-error);
    color: var(--danger);
  }
  :global(.card-icon.sev-warning) {
    background: var(--bg-issue-warning);
    color: var(--warning);
  }
  :global(.card-icon.sev-info) {
    background: var(--bg-issue-info);
    color: var(--info);
  }

  .card-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .card-type {
    font-size: 0.85rem;
    color: var(--text);
    font-weight: 500;
    margin-bottom: 4px;
  }

  .card-counts {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .count-badge {
    font-size: 0.7rem;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 4px;
  }
  .count-badge.error {
    background: var(--bg-issue-error);
    color: var(--danger);
  }
  .count-badge.warning {
    background: var(--bg-issue-warning);
    color: var(--warning);
  }
  .count-badge.info {
    background: var(--bg-issue-info);
    color: var(--info);
  }

  .count-total {
    font-size: 0.75rem;
    color: var(--text-muted);
    margin-left: 4px;
  }

  .card-hint {
    font-size: 0.72rem;
    color: var(--text-muted);
    margin-top: 4px;
  }

  :global(.card-arrow) {
    color: var(--text-muted);
    flex-shrink: 0;
    transition: transform var(--transition-fast);
  }

  :global(.issue-cards Button:hover .card-arrow) {
    transform: translateX(2px);
  }

  @media (max-width: 767px) {
    .dashboard-head {
      align-items: flex-start;
      flex-wrap: wrap;
    }

    .dashboard-head,
    .dashboard-body,
    .card-content {
      min-width: 0;
    }

    .severity-legend {
      gap: 8px 12px;
    }

    .legend-total {
      width: 100%;
      margin-left: 0;
    }

    .card-type {
      overflow-wrap: anywhere;
    }

    .card-counts {
      flex-wrap: wrap;
    }

    :global(.issue-cards > button) {
      min-height: 64px;
      padding: 10px;
    }
  }
</style>
