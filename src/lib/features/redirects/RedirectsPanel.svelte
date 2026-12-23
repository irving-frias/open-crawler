<script lang="ts">
  import { getRedirectChainsPage, getRedirectSummary } from '#lib/api/links.ts';
  import type { RedirectChain, RedirectSummary } from '#lib/api/types.ts';
  import { m } from '#lib/paraglide/messages.js';
  import { ChevronDown, CornerDownRight, RefreshCw, Repeat, TriangleAlert } from '@lucide/svelte';
  import EmptyState from '#lib/components/EmptyState.svelte';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Badge } from '#lib/components/ui/badge/index.js';
  import { Skeleton } from '#lib/components/ui/skeleton/index.js';
  import { cn } from '#lib/utils.js';

  const PAGE_SIZE = 50;

  type Filter = 'all' | 'chain' | 'loop' | 'temporary' | 'broken';
  const FILTERS: readonly Filter[] = ['all', 'chain', 'loop', 'temporary', 'broken'];

  let {
    projectId,
    onOpenDetail,
  }: {
    projectId: string;
    onOpenDetail?: (pageId: string) => void;
  } = $props();

  let summary = $state<RedirectSummary | null>(null);
  let chains = $state<RedirectChain[]>([]);
  let total = $state(0);
  let filter = $state<Filter>('all');
  let loading = $state(false);
  let loadingMore = $state(false);
  let error = $state('');
  let seq = 0;

  const emptySummary: RedirectSummary = {
    total_redirected: 0,
    total_hops: 0,
    permanent: 0,
    temporary: 0,
    chains: 0,
    loops: 0,
    broken_targets: 0,
  };

  async function loadChains() {
    if (!projectId) return;
    const current = ++seq;
    loading = true;
    error = '';
    try {
      const [data, t] = await getRedirectChainsPage(projectId, filter, 1, PAGE_SIZE);
      if (current !== seq) return;
      chains = data;
      total = t;
    } catch (e) {
      if (current === seq) error = String(e);
    } finally {
      if (current === seq) loading = false;
    }
  }

  async function loadAll() {
    if (!projectId) return;
    loading = true;
    error = '';
    const current = ++seq;
    try {
      const [[data, t], sum] = await Promise.all([
        getRedirectChainsPage(projectId, filter, 1, PAGE_SIZE),
        getRedirectSummary(projectId),
      ]);
      if (current !== seq) return;
      chains = data;
      total = t;
      summary = sum;
    } catch (e) {
      if (current === seq) error = String(e);
    } finally {
      if (current === seq) loading = false;
    }
  }

  async function showMore() {
    if (!projectId || loadingMore) return;
    const current = seq;
    loadingMore = true;
    error = '';
    try {
      const page = Math.floor(chains.length / PAGE_SIZE) + 1;
      const [data, t] = await getRedirectChainsPage(projectId, filter, page, PAGE_SIZE);
      if (current !== seq) return;
      const seen = new Set(chains.map((c) => c.page_id));
      chains = [...chains, ...data.filter((c) => !seen.has(c.page_id))];
      total = t;
    } catch (e) {
      if (current === seq) error = String(e);
    } finally {
      if (current === seq) loadingMore = false;
    }
  }

  function setFilter(next: Filter) {
    if (filter === next) return;
    filter = next;
    loadChains();
  }

  const hasMore = $derived(chains.length > 0 && chains.length < total);
  const stats = $derived(summary ?? emptySummary);

  $effect(() => {
    if (projectId) loadAll();
    else {
      summary = null;
      chains = [];
      total = 0;
    }
  });

  function filterLabel(id: Filter): string {
    switch (id) {
      case 'all':
        return m['redirects.filter_all']();
      case 'chain':
        return m['redirects.filter_chain']();
      case 'loop':
        return m['redirects.filter_loop']();
      case 'temporary':
        return m['redirects.filter_temporary']();
      case 'broken':
        return m['redirects.filter_broken']();
    }
  }

  function statusClass(code: number): string {
    if (code >= 400) return 'status-error';
    if (code === 301 || code === 308) return 'status-permanent';
    return 'status-temporary';
  }
</script>

<div class="redirects">
  <div class="redirects-head">
    <div class="flex items-center gap-2 text-sm font-semibold">
      <Repeat class="size-4" />
      {m['redirects.title']()}
      {#if stats.total_redirected > 0}
        <Badge variant="secondary" class="ml-1">{stats.total_redirected.toLocaleString()}</Badge>
      {/if}
    </div>
    <Button
      variant="ghost"
      size="icon"
      class="size-7"
      onclick={loadAll}
      aria-label={m['config.refresh']()}
      title={m['config.refresh']()}
      disabled={loading}
    >
      <RefreshCw class={cn('size-3.5', loading && 'animate-spin')} />
    </Button>
  </div>

  {#if summary && summary.total_redirected > 0}
    <div class="redirect-stats">
      <div class="stat">
        <span class="stat-value">{stats.total_redirected.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.total']()}</span>
      </div>
      <div class="stat">
        <span class="stat-value">{stats.total_hops.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.hops']()}</span>
      </div>
      <div class="stat">
        <span class="stat-value">{stats.permanent.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.permanent']()}</span>
      </div>
      <div class="stat" class:warn={stats.temporary > 0}>
        <span class="stat-value">{stats.temporary.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.temporary']()}</span>
      </div>
      <div class="stat" class:warn={stats.chains > 0}>
        <span class="stat-value">{stats.chains.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.chains']()}</span>
      </div>
      <div class="stat" class:warn={stats.loops > 0}>
        <span class="stat-value">{stats.loops.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.loops']()}</span>
      </div>
      <div class="stat" class:error={stats.broken_targets > 0}>
        <span class="stat-value">{stats.broken_targets.toLocaleString()}</span>
        <span class="stat-label">{m['redirects.broken']()}</span>
      </div>
    </div>

    <div class="filter-chips" role="group" aria-label={m['redirects.filters']()}>
      {#each FILTERS as id (id)}
        <button
          type="button"
          class="chip"
          class:active={filter === id}
          aria-pressed={filter === id}
          onclick={() => setFilter(id)}
        >
          {filterLabel(id)}
        </button>
      {/each}
    </div>
  {/if}

  {#if loading && chains.length === 0}
    <div class="flex flex-col gap-2">
      <Skeleton class="h-16 w-full" />
      <Skeleton class="h-16 w-4/5" />
      <Skeleton class="h-16 w-3/5" />
    </div>
  {:else if error && chains.length === 0}
    <div class="flex items-center gap-2 p-3 text-sm text-destructive">
      <TriangleAlert class="size-4" />
      {error}
    </div>
  {:else if chains.length === 0}
    <EmptyState
      compact
      title={stats.total_redirected > 0 ? m['redirects.empty_filter']() : m['redirects.empty']()}
    />
  {:else}
    <div class="chain-list">
      {#each chains as chain (chain.page_id)}
        <article class="chain-card">
          <div class="chain-head">
            <button
              type="button"
              class="chain-url"
              title={chain.page_url}
              disabled={!onOpenDetail}
              onclick={() => onOpenDetail?.(chain.page_id)}
            >
              {chain.page_url}
            </button>
            {#if chain.final_status != null}
              <span class="status-pill {statusClass(chain.final_status)}">
                {chain.final_status}
              </span>
            {/if}
          </div>

          {#if chain.title}
            <div class="chain-title">{chain.title}</div>
          {/if}

          <div class="badges">
            {#if chain.is_chain}
              <Badge variant="secondary">{m['redirects.badge_chain']()}</Badge>
            {/if}
            {#if chain.is_loop}
              <Badge variant="destructive">{m['redirects.badge_loop']()}</Badge>
            {/if}
            {#if chain.is_temporary}
              <Badge variant="outline">{m['redirects.badge_temporary']()}</Badge>
            {/if}
            {#if chain.has_broken_target}
              <Badge variant="destructive">{m['redirects.badge_broken']()}</Badge>
            {/if}
          </div>

          <ol class="hops">
            {#each chain.hops as hop (hop.hop_index)}
              <li class="hop">
                <span class="hop-from" title={hop.from_url}>{hop.from_url}</span>
                <span class="status-pill {statusClass(hop.status_code)}">{hop.status_code}</span>
                <CornerDownRight class="size-3.5 shrink-0 text-muted-foreground" />
                <span class="hop-to" title={hop.to_url}>{hop.to_url}</span>
              </li>
            {/each}
          </ol>

          {#if chain.has_broken_target}
            <p class="chain-warning">
              <TriangleAlert class="size-3.5" />
              {m['redirects.broken_target']()}
            </p>
          {/if}
        </article>
      {/each}

      {#if loadingMore}
        <div class="flex flex-col gap-2" aria-hidden="true">
          <Skeleton class="h-16 w-full" />
          <Skeleton class="h-16 w-4/5" />
        </div>
      {/if}

      {#if hasMore}
        <Button variant="outline" class="gap-1.5" onclick={showMore} disabled={loadingMore}>
          <ChevronDown class={cn('size-4', loadingMore && 'animate-pulse')} />
          {m['comparator.show_more']()}
        </Button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .redirects {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .redirects-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 8px 0;
  }

  .redirect-stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(110px, 1fr));
    gap: 8px;
  }

  .stat {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    border-radius: var(--radius-lg);
    box-shadow: var(--neu-pressed-sm);
  }

  .stat-value {
    font-size: 1.15rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }

  .stat-label {
    font-size: 0.75rem;
    color: var(--text-muted);
  }

  .stat.warn .stat-value {
    color: var(--warning);
  }

  .stat.error .stat-value {
    color: var(--danger);
  }

  .filter-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip {
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 0.78rem;
    color: var(--text-secondary);
    background: var(--bg-hover);
    border: 1px solid transparent;
    cursor: pointer;
  }

  .chip.active {
    color: var(--text);
    background: var(--accent-subtle);
    border-color: var(--accent);
    font-weight: 600;
  }

  .chain-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .chain-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
    border-radius: var(--radius-lg);
    box-shadow: var(--neu-pressed-sm);
  }

  .chain-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .chain-url {
    flex: 1;
    min-width: 0;
    text-align: left;
    font-size: 0.85rem;
    font-weight: 500;
    color: var(--text);
    background: none;
    border: none;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chain-url:disabled {
    cursor: default;
  }

  .chain-url:not(:disabled):hover {
    text-decoration: underline;
  }

  .chain-title {
    font-size: 0.78rem;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .hops {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .hop {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 0.78rem;
  }

  .hop-from,
  .hop-to {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
  }

  .hop-from {
    flex: 1;
  }

  .hop-to {
    flex: 1;
    color: var(--text);
  }

  .status-pill {
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 0.7rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .status-permanent {
    color: var(--success);
    background: var(--success-subtle);
  }

  .status-temporary {
    color: var(--warning);
    background: var(--warning-subtle);
  }

  .status-error {
    color: var(--danger);
    background: var(--danger-subtle);
  }

  .chain-warning {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: 0.78rem;
    color: var(--danger);
  }

  @media (max-width: 767px) {
    .hop {
      flex-wrap: wrap;
    }

    .hop-from,
    .hop-to {
      flex-basis: 100%;
      white-space: normal;
      overflow-wrap: anywhere;
    }
  }
</style>
