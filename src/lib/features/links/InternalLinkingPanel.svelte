<script lang="ts">
  import { Network, RefreshCw } from '@lucide/svelte';
  import { m } from '#lib/paraglide/messages.js';
  import { getInternalLinking } from '#lib/api/links.ts';
  import type { BrokenInternalLink, InternalLinking } from '#lib/api/types.ts';
  import { navigation } from '#lib/navigation.svelte.ts';
  import { cn } from '#lib/utils.js';
  import { Badge } from '#lib/components/ui/badge/index.js';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Card, CardContent, CardHeader, CardTitle } from '#lib/components/ui/card/index.js';
  import { Skeleton } from '#lib/components/ui/skeleton/index.js';
  import { Progress } from '#lib/components/ui/progress/index.js';

  let {
    projectId,
  }: {
    projectId: string;
  } = $props();

  let data = $state<InternalLinking | null>(null);
  let loading = $state(false);
  let error = $state('');
  let seq = 0;

  let depthTotal = $derived(data?.depth_distribution.reduce((sum, b) => sum + b.pages, 0) ?? 0);

  async function load() {
    if (!projectId) return;
    const mySeq = ++seq;
    loading = true;
    error = '';
    try {
      const view = await getInternalLinking(projectId);
      if (mySeq !== seq) return;
      data = view;
    } catch (e) {
      if (mySeq !== seq) return;
      error = e instanceof Error ? e.message : String(e);
    } finally {
      if (mySeq === seq) loading = false;
    }
  }

  $effect(() => {
    void load();
  });

  function pct(part: number, total: number): number {
    return total > 0 ? Math.round((part / total) * 100) : 0;
  }

  function hasData(d: InternalLinking): boolean {
    return d.total_internal_links > 0 || d.urls_with_inlinks > 0 || d.orphan_count > 0;
  }

  function statusVariant(
    status: number | null
  ): 'default' | 'secondary' | 'warning' | 'destructive' {
    if (status == null) return 'secondary';
    if (status === 404) return 'destructive';
    if (status >= 300 && status < 400) return 'warning';
    if (status >= 200 && status < 300) return 'default';
    return 'secondary';
  }

  function brokenVariant(b: BrokenInternalLink): 'warning' | 'destructive' {
    return b.status_code === 404 ? 'destructive' : 'warning';
  }
</script>

{#if loading && !data}
  <div class="links-loading">
    <Skeleton class="h-24 w-full" />
    <Skeleton class="h-24 w-full" />
    <Skeleton class="h-24 w-full" />
  </div>
{:else if error && !data}
  <div class="links-error">{error}</div>
{:else if !data || !hasData(data)}
  <Card>
    <CardContent class="flex items-center justify-between gap-2">
      <p class="links-empty">{m['links.internal.empty']()}</p>
      <Button variant="outline" size="sm" class="gap-1.5" onclick={load} disabled={loading}>
        <RefreshCw class={cn('size-3.5', loading && 'animate-spin')} />
        {m['links.refresh']()}
      </Button>
    </CardContent>
  </Card>
{:else}
  <div class="links-panel">
    <Card>
      <CardHeader class="flex-row items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Network class="size-4" />
          <CardTitle>{m['links.internal.title']()}</CardTitle>
        </div>
        <Button variant="outline" size="sm" class="gap-1.5" onclick={load} disabled={loading}>
          <RefreshCw class={cn('size-3.5', loading && 'animate-spin')} />
          {m['links.refresh']()}
        </Button>
      </CardHeader>
      <CardContent>
        <p class="links-subtitle">{m['links.internal.subtitle']()}</p>

        <div class="links-stats">
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.total_links']()}</span>
            <span class="links-stat-value">{data.total_internal_links.toLocaleString()}</span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.urls_with_inlinks']()}</span>
            <span class="links-stat-value">{data.urls_with_inlinks.toLocaleString()}</span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.orphans']()}</span>
            <span class="links-stat-value">{data.orphan_count.toLocaleString()}</span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.avg_depth']()}</span>
            <span class="links-stat-value">
              {data.avg_depth != null ? data.avg_depth.toFixed(1) : '—'}
            </span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.max_depth']()}</span>
            <span class="links-stat-value">{data.max_depth}</span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.unreachable']()}</span>
            <span class="links-stat-value">{data.unreachable_pages.toLocaleString()}</span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.links_to_404']()}</span>
            <span class="links-stat-value">{data.links_to_404.toLocaleString()}</span>
          </div>
          <div class="links-stat">
            <span class="links-stat-label">{m['links.internal.links_to_redirects']()}</span>
            <span class="links-stat-value">{data.links_to_redirects.toLocaleString()}</span>
          </div>
        </div>

        <div class="links-grid">
          {#if data.depth_distribution.length > 0}
            <div class="links-section">
              <h4 class="links-section-title">{m['links.internal.depth_distribution']()}</h4>
              <div class="links-section-body">
                {#each data.depth_distribution as bucket (bucket.depth)}
                  <div class="links-quality-row">
                    <span class="links-quality-name">
                      {m['links.internal.depth_level']({ depth: bucket.depth })}
                    </span>
                    <Progress
                      value={pct(bucket.pages, depthTotal)}
                      max={100}
                      class="h-1.5 flex-1"
                    />
                    <span class="links-quality-value">{bucket.pages}</span>
                  </div>
                {/each}
              </div>
            </div>
          {/if}

          {#if data.generic_anchors.length > 0}
            <div class="links-section">
              <h4 class="links-section-title">{m['links.internal.generic_anchors']()}</h4>
              <div class="links-section-body">
                <ul class="links-list">
                  {#each data.generic_anchors as a (a.anchor)}
                    <li class="links-list-row">
                      <span class="links-anchor-text" title={a.anchor}>{a.anchor}</span>
                      <Badge variant="secondary">{a.count}</Badge>
                    </li>
                  {/each}
                </ul>
              </div>
            </div>
          {/if}
        </div>

        {#if data.orphans.length > 0}
          <div class="links-section">
            <h4 class="links-section-title">
              {m['links.internal.orphans']()}
              <span class="links-section-count">
                {m['links.sample']({ shown: data.orphans.length, total: data.orphan_count })}
              </span>
            </h4>
            <div class="links-section-body">
              <ul class="links-list">
                {#each data.orphans as o (o.url)}
                  <li class="links-list-row">
                    <button
                      type="button"
                      class="links-url"
                      title={o.url}
                      onclick={() => navigation.goToDetailByUrl(o.url)}
                    >
                      {o.url}
                    </button>
                    {#if o.score != null}
                      <Badge variant="secondary">{Math.round(o.score)}</Badge>
                    {/if}
                    {#if o.status_code != null}
                      <Badge variant={statusVariant(o.status_code)}>{o.status_code}</Badge>
                    {/if}
                  </li>
                {/each}
              </ul>
            </div>
          </div>
        {/if}

        {#if data.pagerank_top.length > 0}
          <div class="links-section">
            <h4 class="links-section-title">{m['links.internal.pagerank_top']()}</h4>
            <p class="links-subtitle">{m['links.internal.pagerank_note']()}</p>
            <div class="links-section-body">
              <ul class="links-list">
                {#each data.pagerank_top as r (r.url)}
                  <li class="links-list-row">
                    <span class="links-rank-value">{Math.round(r.rank)}</span>
                    <Progress value={r.rank} max={100} class="h-1.5 w-24 shrink-0" />
                    <button
                      type="button"
                      class="links-url"
                      title={r.url}
                      onclick={() => navigation.goToDetailByUrl(r.url)}
                    >
                      {r.url}
                    </button>
                    <Badge variant="secondary">
                      {m['links.internal.inlinks']({ count: r.inlinks })}
                    </Badge>
                  </li>
                {/each}
              </ul>
            </div>
          </div>
        {/if}

        {#if data.pagerank_bottom.length > 0}
          <div class="links-section">
            <h4 class="links-section-title">{m['links.internal.pagerank_bottom']()}</h4>
            <div class="links-section-body">
              <ul class="links-list">
                {#each data.pagerank_bottom as r (r.url)}
                  <li class="links-list-row">
                    <span class="links-rank-value">{Math.round(r.rank)}</span>
                    <Progress value={r.rank} max={100} class="h-1.5 w-24 shrink-0" />
                    <button
                      type="button"
                      class="links-url"
                      title={r.url}
                      onclick={() => navigation.goToDetailByUrl(r.url)}
                    >
                      {r.url}
                    </button>
                    <Badge variant="secondary">
                      {m['links.internal.inlinks']({ count: r.inlinks })}
                    </Badge>
                  </li>
                {/each}
              </ul>
            </div>
          </div>
        {/if}

        {#if data.broken_links.length > 0}
          <div class="links-section">
            <h4 class="links-section-title">{m['links.internal.broken_links']()}</h4>
            <div class="links-section-body">
              <ul class="links-list">
                {#each data.broken_links as b (b.url + String(b.status_code))}
                  <li class="links-list-row">
                    <button
                      type="button"
                      class="links-url"
                      title={b.url}
                      onclick={() => navigation.goToDetailByUrl(b.url)}
                    >
                      {b.url}
                    </button>
                    <Badge variant={brokenVariant(b)}>{b.status_code}</Badge>
                    <Badge variant="secondary">{b.links}</Badge>
                  </li>
                {/each}
              </ul>
            </div>
          </div>
        {/if}
      </CardContent>
    </Card>
  </div>
{/if}

<style>
  .links-loading {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .links-error {
    color: var(--danger);
    font-size: 0.85rem;
  }

  .links-panel {
    display: flex;
    flex-direction: column;
  }

  .links-subtitle {
    font-size: 0.78rem;
    color: var(--text-muted);
    margin: 0 0 12px;
  }

  .links-empty {
    font-size: 0.85rem;
    color: var(--text-muted);
    margin: 0;
  }

  .links-stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    gap: 12px;
    margin-bottom: 18px;
  }

  .links-stat {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 12px 14px;
    background: var(--bg-deep);
    border-radius: 12px;
    box-shadow: var(--neu-pressed-sm);
  }

  .links-stat-label {
    font-size: 0.7rem;
    color: var(--text-muted);
    text-transform: uppercase;
  }

  .links-stat-value {
    font-size: 1.15rem;
    font-weight: 700;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .links-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 14px;
    margin-bottom: 16px;
  }

  .links-section {
    margin-bottom: 16px;
  }

  .links-section-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--text);
    margin: 0 0 8px;
  }

  .links-section-count {
    font-size: 0.72rem;
    font-weight: 500;
    color: var(--text-muted);
  }

  .links-section-body {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .links-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .links-list-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 2px 0;
  }

  .links-url {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    font-size: 0.82rem;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .links-url:hover {
    color: var(--text);
    text-decoration: underline;
  }

  .links-anchor-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 0.82rem;
  }

  .links-quality-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .links-quality-name {
    font-size: 0.78rem;
    color: var(--text-secondary);
    min-width: 64px;
  }

  .links-quality-value {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .links-rank-value {
    font-size: 0.82rem;
    font-weight: 700;
    color: var(--text);
    font-variant-numeric: tabular-nums;
    min-width: 28px;
    text-align: right;
  }
</style>
