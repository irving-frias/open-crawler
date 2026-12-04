<script lang="ts">
  import { m } from '#lib/paraglide/messages.js';
  import { SlidersHorizontal, ChevronDown, CircleX, TriangleAlert, Info } from '@lucide/svelte';
  import * as Popover from '#lib/components/ui/popover/index.js';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Badge } from '#lib/components/ui/badge/index.js';
  import { cn } from '#lib/utils.js';
  import { translateIssueName } from '#lib/i18n-issues.ts';
  import { parseIssues } from '#lib/features/results/issue-cache.ts';
  import type { FilterOptions } from '#lib/api/types.ts';
  import * as Sheet from '#lib/components/ui/sheet/index.js';
  import { phone } from '#lib/responsive.svelte.ts';

  let {
    items,
    filters,
    onFilter,
    options = null,
  }: {
    items: any[];
    filters: FilterState;
    onFilter: (filters: FilterState) => void;
    // Distinct values across the whole project (backend endpoint). When
    // null, the options fall back to the current page's rows.
    options?: FilterOptions | null;
  } = $props();

  export type FilterState = {
    statusCodes: number[];
    severities: string[];
    depth: number | undefined;
    missingTitle: boolean;
    duplicateTitle: boolean;
    noindexOnly: boolean;
    is404: boolean;
    issueType: string;
  };

  let filtersOpen = $state(false);

  const selectedStatuses = $derived(filters.statusCodes);
  const selectedSeverities = $derived(filters.severities);
  const maxDepth = $derived(filters.depth);
  const missingTitle = $derived(filters.missingTitle);
  const duplicateTitle = $derived(filters.duplicateTitle);
  const noindexOnly = $derived(filters.noindexOnly);
  const is404 = $derived(filters.is404);
  const issueType = $derived(filters.issueType);

  const pageStatuses = $derived.by(() => {
    let statusCount: Record<number, number> = {};
    for (const page of items) {
      if (page.status_code) {
        statusCount[page.status_code] = (statusCount[page.status_code] || 0) + 1;
      }
    }
    return Object.entries(statusCount)
      .map(([code, _]) => parseInt(code))
      .sort((a, b) => a - b);
  });

  const pageSeverities = $derived.by(() => {
    let sevCount: Record<string, number> = {};
    for (const page of items) {
      for (const issue of parseIssues(page.semantic_issues_json)) {
        if (issue.severity) {
          sevCount[issue.severity] = (sevCount[issue.severity] || 0) + 1;
        }
      }
    }
    return Object.keys(sevCount).sort();
  });

  const pageIssueTypes = $derived.by(() => {
    const types = new Set<string>();
    for (const page of items) {
      for (const issue of parseIssues(page.semantic_issues_json)) {
        if (issue.issue_type) types.add(issue.issue_type);
      }
    }
    return [...types].sort();
  });

  // Project-wide options from the backend when available; the page-derived
  // values above are only a fallback (e.g. before the endpoint responds).
  const AVAILABLE_STATUSES = $derived(options ? options.status_codes : pageStatuses);
  const availableSeverities = $derived(options ? options.severities : pageSeverities);
  const availableIssueTypes = $derived(options ? options.issue_types : pageIssueTypes);

  const activeFilterCount = $derived(
    selectedStatuses.length +
      selectedSeverities.length +
      (maxDepth !== undefined ? 1 : 0) +
      (missingTitle ? 1 : 0) +
      (duplicateTitle ? 1 : 0) +
      (noindexOnly ? 1 : 0) +
      (is404 ? 1 : 0) +
      (issueType ? 1 : 0)
  );

  const sliderPct = $derived(((maxDepth ?? 10) / 10) * 100);

  function toggleStatus(code: number) {
    const next = selectedStatuses.includes(code)
      ? selectedStatuses.filter((s) => s !== code)
      : [...selectedStatuses, code];
    onFilter({ ...filters, statusCodes: next });
  }

  function toggleSeverity(severity: string) {
    const next = selectedSeverities.includes(severity)
      ? selectedSeverities.filter((s) => s !== severity)
      : [...selectedSeverities, severity];
    onFilter({ ...filters, severities: next });
  }

  function handleDepthChange(e: Event) {
    const val = parseInt((e.target as HTMLInputElement).value);
    onFilter({ ...filters, depth: isNaN(val) ? undefined : val });
  }

  function clearAll() {
    onFilter({
      statusCodes: [],
      severities: [],
      depth: undefined,
      missingTitle: false,
      duplicateTitle: false,
      noindexOnly: false,
      is404: false,
      issueType: '',
    });
  }

  const seoChips = $derived([
    {
      key: 'missingTitle',
      label: m['filter.missing_title'](),
      state: missingTitle,
      toggle: () => onFilter({ ...filters, missingTitle: !missingTitle }),
    },
    {
      key: 'duplicateTitle',
      label: m['filter.duplicate_title'](),
      state: duplicateTitle,
      toggle: () => onFilter({ ...filters, duplicateTitle: !duplicateTitle }),
    },
    {
      key: 'noindexOnly',
      label: m['filter.noindex'](),
      state: noindexOnly,
      toggle: () => onFilter({ ...filters, noindexOnly: !noindexOnly }),
    },
    {
      key: 'is404',
      label: m['filter.is_404'](),
      state: is404,
      toggle: () => onFilter({ ...filters, is404: !is404 }),
    },
  ]);
</script>

{#snippet filterFields()}
  <div class="filter-fields">
    <fieldset>
      <legend>{m['filter.status']()}</legend>
      <div class="filter-options">
        {#each AVAILABLE_STATUSES as code (code)}
          <Button
            variant="ghost"
            size="sm"
            class={cn(
              'rounded-full px-3',
              selectedStatuses.includes(code)
                ? 'border-primary bg-primary text-primary-foreground hover:bg-primary/80'
                : 'border-transparent bg-muted/70 text-muted-foreground hover:bg-muted hover:text-muted-foreground'
            )}
            aria-pressed={selectedStatuses.includes(code)}
            onclick={() => toggleStatus(code)}
          >
            {code}
          </Button>
        {/each}
        {#if AVAILABLE_STATUSES.length === 0}
          <span class="empty-option">{m['filter.no_options']()}</span>
        {/if}
      </div>
    </fieldset>

    <fieldset>
      <legend>{m['filter.severity']()}</legend>
      <div class="filter-options">
        {#each availableSeverities as severity (severity)}
          <Button
            variant="ghost"
            size="sm"
            class={cn(
              'gap-1.5 rounded-full border px-3 capitalize',
              selectedSeverities.includes(severity)
                ? 'chip-sev-active sev-{severity}'
                : 'border-transparent bg-muted/70 text-muted-foreground hover:bg-muted hover:text-muted-foreground'
            )}
            aria-pressed={selectedSeverities.includes(severity)}
            onclick={() => toggleSeverity(severity)}
          >
            {#if severity === 'error'}
              <CircleX class="size-3.5" />
            {:else if severity === 'warning'}
              <TriangleAlert class="size-3.5" />
            {:else}
              <Info class="size-3.5" />
            {/if}
            {severity === 'error'
              ? m['filter.error']()
              : severity === 'warning'
                ? m['filter.warning']()
                : m['filter.info']()}
          </Button>
        {/each}
        {#if availableSeverities.length === 0}
          <span class="empty-option">{m['filter.no_options']()}</span>
        {/if}
      </div>
    </fieldset>

    <fieldset>
      <legend>{m['filter.issue_type']()}</legend>
      <div class="filter-options issue-options">
        {#each availableIssueTypes as type (type)}
          <Button
            variant="ghost"
            size="sm"
            class={cn(
              'rounded-full px-3',
              issueType === type
                ? 'border-primary bg-primary text-primary-foreground hover:bg-primary/80'
                : 'border-transparent bg-muted/70 text-muted-foreground hover:bg-muted hover:text-muted-foreground'
            )}
            aria-pressed={issueType === type}
            onclick={() => onFilter({ ...filters, issueType: issueType === type ? '' : type })}
          >
            {translateIssueName(type)}
          </Button>
        {/each}
        {#if availableIssueTypes.length === 0}
          <span class="empty-option">{m['filter.no_options']()}</span>
        {/if}
      </div>
    </fieldset>

    <fieldset>
      <legend>{m['filter.depth']()}</legend>
      <div class="depth-slider">
        <input
          id="result-depth-filter"
          type="range"
          min="0"
          max="10"
          value={maxDepth ?? 10}
          aria-valuetext={maxDepth !== undefined ? String(maxDepth) : m['filter.depth_any']()}
          aria-describedby="result-depth-value"
          oninput={handleDepthChange}
          style="background: linear-gradient(to right, var(--accent) {sliderPct}%, var(--border) {sliderPct}%)"
        />
        <output id="result-depth-value" class="depth-value" for="result-depth-filter">
          {maxDepth !== undefined ? maxDepth : m['filter.depth_any']()}
        </output>
      </div>
      {#if maxDepth !== undefined}
        <Button
          variant="ghost"
          size="sm"
          class="mt-2"
          onclick={() => onFilter({ ...filters, depth: undefined })}
        >
          {m['filter.depth_any']()}
        </Button>
      {/if}
    </fieldset>
  </div>
{/snippet}

<div class="filter-bar">
  <div class="quick-chips" aria-label={m['filter.filters']()}>
    {#each seoChips as chip (chip.key)}
      <Button
        variant="ghost"
        size="sm"
        class={cn(
          'gap-1.5 rounded-full px-3',
          chip.state
            ? 'border-primary bg-primary text-primary-foreground hover:bg-primary/80'
            : 'border-transparent bg-muted/70 text-muted-foreground hover:bg-muted hover:text-muted-foreground'
        )}
        aria-pressed={chip.state}
        onclick={chip.toggle}
      >
        {chip.label}
      </Button>
    {/each}
  </div>

  {#if phone.current}
    <Button
      variant="outline"
      size="sm"
      class="filter-trigger gap-1.5"
      aria-label={`${m['filter.filters']()}${activeFilterCount ? ` (${activeFilterCount})` : ''}`}
      onclick={() => (filtersOpen = true)}
    >
      <SlidersHorizontal class="size-4" />
      {m['filter.filters']()}
      {#if activeFilterCount > 0}
        <Badge variant="default" class="size-5 justify-center rounded-full px-1">
          {activeFilterCount}
        </Badge>
      {/if}
      <ChevronDown class="size-3.5 opacity-60" />
    </Button>
  {/if}

  {#if activeFilterCount > 0}
    <Button
      variant="ghost"
      size="sm"
      class="clear-filters"
      onclick={clearAll}
      aria-label={`${m['filter.clear_all']()} (${activeFilterCount})`}
    >
      {m['filter.clear_all']()}
    </Button>
  {/if}
</div>

{#if phone.current}
  <Sheet.Root bind:open={filtersOpen}>
    <Sheet.Content side="bottom" class="max-h-[88dvh] gap-0 overflow-hidden p-0">
      <Sheet.Header class="border-b border-border px-5 py-4 pr-14 text-left">
        <Sheet.Title>{m['filter.advanced_title']()}</Sheet.Title>
        <Sheet.Description>{m['filter.advanced_description']()}</Sheet.Description>
      </Sheet.Header>
      <div class="mobile-filter-scroll">{@render filterFields()}</div>
      <Sheet.Footer class="filter-sheet-footer">
        <Button class="min-h-11 flex-1" onclick={() => (filtersOpen = false)}>
          {m['filter.apply']()}
        </Button>
        {#if activeFilterCount > 0}
          <Button variant="outline" class="min-h-11" onclick={clearAll}>
            {m['filter.clear_all']()} ({activeFilterCount})
          </Button>
        {/if}
      </Sheet.Footer>
    </Sheet.Content>
  </Sheet.Root>
{:else}
  <Popover.Root bind:open={filtersOpen}>
    <Popover.Trigger>
      {#snippet child({ props })}
        <Button variant="outline" size="sm" class="filter-trigger gap-1.5" {...props}>
          <SlidersHorizontal class="size-4" />
          {m['filter.filters']()}
          {#if activeFilterCount > 0}
            <Badge variant="default" class="size-5 justify-center rounded-full px-1">
              {activeFilterCount}
            </Badge>
          {/if}
          <ChevronDown class="size-3.5 opacity-60" />
        </Button>
      {/snippet}
    </Popover.Trigger>
    <Popover.Content class="filter-popover w-96 max-w-[calc(100vw-2rem)]" align="end">
      {@render filterFields()}
    </Popover.Content>
  </Popover.Root>
{/if}

<style>
  .filter-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }

  .quick-chips {
    display: flex;
    min-width: 0;
    flex: 1;
    flex-wrap: wrap;
    gap: 6px;
  }

  :global(.filter-trigger),
  :global(.clear-filters) {
    flex-shrink: 0;
  }

  .filter-fields {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  fieldset {
    min-width: 0;
    margin: 0;
    border: 0;
    padding: 0;
  }

  legend {
    margin-bottom: 8px;
    padding: 0;
    color: var(--text-muted);
    font-size: 0.75rem;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }

  .filter-options {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .issue-options {
    max-height: 180px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .empty-option {
    color: var(--text-muted);
    font-size: 0.75rem;
  }

  :global(.filter-popover) {
    max-height: min(70dvh, 560px);
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .mobile-filter-scroll {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 16px max(20px, var(--safe-right)) 16px max(20px, var(--safe-left));
  }

  :global(.filter-sheet-footer) {
    flex-direction: row;
    border-top: 1px solid var(--border);
    padding: 12px max(20px, var(--safe-right)) calc(12px + var(--safe-bottom))
      max(20px, var(--safe-left));
    background: var(--bg-card);
  }

  @media (max-width: 767px) {
    .quick-chips {
      flex-basis: 100%;
      flex-wrap: nowrap;
      overflow-x: auto;
      padding: 2px;
      scroll-snap-type: x proximity;
      scrollbar-width: none;
    }

    .quick-chips :global(button) {
      flex-shrink: 0;
      scroll-snap-align: start;
    }

    :global(.clear-filters) {
      margin-left: auto;
    }
  }

  :global(.chip-sev-active.sev-error) {
    background: var(--danger-subtle);
    border-color: var(--danger);
    color: var(--danger);
  }
  :global(.chip-sev-active.sev-warning) {
    background: var(--warning-subtle);
    border-color: var(--warning);
    color: var(--warning);
  }
  :global(.chip-sev-active.sev-info) {
    background: var(--info-subtle);
    border-color: var(--info);
    color: var(--info);
  }

  .depth-slider {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .depth-slider input[type='range'] {
    flex: 1;
    height: 6px;
    -webkit-appearance: none;
    appearance: none;
    background: var(--border);
    border-radius: 3px;
    outline: none;
    cursor: pointer;
  }

  .depth-slider input[type='range']::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent);
    border: 2px solid var(--bg-card);
    box-shadow: var(--neu-raised-sm);
    cursor: pointer;
    transition: transform var(--transition-fast);
  }

  .depth-slider input[type='range']::-webkit-slider-thumb:hover {
    transform: scale(1.15);
  }

  .depth-slider input[type='range']::-moz-range-thumb {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent);
    border: 2px solid var(--bg-card);
    box-shadow: var(--neu-raised-sm);
    cursor: pointer;
  }

  .depth-slider input[type='range']:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .depth-value {
    min-width: 24px;
    text-align: center;
    font-size: 0.82rem;
    color: var(--text-secondary);
    font-weight: 500;
  }
</style>
