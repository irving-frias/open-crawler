<script lang="ts">
  import { m } from '#lib/paraglide/messages.js';
  import {
    CalendarClock,
    Files,
    Gauge,
    GitCompare,
    KeyRound,
    LayoutGrid,
    Link2,
    List,
    Network,
    PanelLeftClose,
    PanelLeftOpen,
    Plus,
    Repeat,
    ScanSearch,
    Settings,
    TriangleAlert,
  } from '@lucide/svelte';
  import { NAV_ZONES, type NavZoneId } from '#lib/nav.ts';
  import type { TabValue } from '#lib/app.svelte.ts';

  /**
   * Primary sidebar (UI-011/UI-013).
   *
   * Navigation only: it never loads data itself. The active item uses
   * `aria-current="page"`; when collapsed each item keeps an accessible name
   * through `aria-label` + native tooltip.
   */
  let {
    activeTab,
    resultsTotal = 0,
    collapsed = $bindable(false),
    drawer = false,
    onSelect,
    onNewCrawl,
    onOpenSettings,
  }: {
    activeTab: TabValue;
    resultsTotal?: number;
    collapsed?: boolean;
    drawer?: boolean;
    onSelect: (tab: TabValue) => void;
    onNewCrawl: () => void;
    onOpenSettings: () => void;
  } = $props();

  type Icon = typeof List;

  const ICONS: Record<TabValue, Icon> = {
    results: List,
    overview: LayoutGrid,
    dashboard: TriangleAlert,
    site_tree: Network,
    comparator: GitCompare,
    duplicates: Files,
    keywords: KeyRound,
    redirects: Repeat,
    schedule: CalendarClock,
    seo: Gauge,
    links: Link2,
    extraction: ScanSearch,
  };

  function zoneLabel(id: NavZoneId): string {
    switch (id) {
      case 'crawl':
        return m['sidebar.zone_crawl']();
      case 'analyze':
        return m['sidebar.zone_analyze']();
      case 'advanced':
        return m['sidebar.zone_advanced']();
    }
  }

  function tabLabel(id: TabValue, count: string): string {
    switch (id) {
      case 'results':
        return m['tabs.results']({ count });
      case 'overview':
        return m['tabs.overview']();
      case 'dashboard':
        return m['tabs.issues_dashboard']();
      case 'site_tree':
        return m['tabs.site_tree']();
      case 'comparator':
        return m['tabs.comparator']();
      case 'duplicates':
        return m['tabs.duplicates']();
      case 'keywords':
        return m['tabs.keywords']();
      case 'redirects':
        return m['tabs.redirects']();
      case 'schedule':
        return m['tabs.schedule']();
      case 'seo':
        return m['tabs.seo']();
      case 'links':
        return m['tabs.links']();
      case 'extraction':
        return m['tabs.extraction']();
    }
  }

  const countLabel = $derived(resultsTotal.toLocaleString());
</script>

<nav class="sidebar" class:collapsed class:drawer aria-label={m['sidebar.primary']()}>
  <div class="sidebar-scroll">
    {#each NAV_ZONES as zone (zone.id)}
      <div class="zone">
        {#if !collapsed}
          <h2 class="zone-title">{zoneLabel(zone.id)}</h2>
        {/if}
        <ul class="zone-list">
          {#each zone.tabs as tab (tab)}
            {@const Icon = ICONS[tab]}
            {@const label = tabLabel(tab, countLabel)}
            <li>
              <button
                type="button"
                class="nav-item"
                class:active={activeTab === tab}
                aria-current={activeTab === tab ? 'page' : undefined}
                aria-label={collapsed ? label : undefined}
                title={collapsed ? label : undefined}
                onclick={() => onSelect(tab)}
              >
                <Icon class="nav-icon" />
                {#if !collapsed}
                  <span class="nav-label">{label}</span>
                {/if}
                {#if tab === 'results' && resultsTotal > 0}
                  <span class="nav-badge" class:rail={collapsed}>{countLabel}</span>
                {/if}
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  </div>

  <div class="sidebar-footer">
    <button
      type="button"
      class="nav-item"
      aria-label={collapsed ? m['sidebar.new_crawl']() : undefined}
      title={collapsed ? m['sidebar.new_crawl']() : undefined}
      onclick={onNewCrawl}
    >
      <Plus class="nav-icon" />
      {#if !collapsed}<span class="nav-label">{m['sidebar.new_crawl']()}</span>{/if}
    </button>
    <button
      type="button"
      class="nav-item"
      aria-label={collapsed ? m['settings.title']() : undefined}
      title={collapsed ? m['settings.title']() : undefined}
      onclick={onOpenSettings}
    >
      <Settings class="nav-icon" />
      {#if !collapsed}<span class="nav-label">{m['settings.title']()}</span>{/if}
    </button>
    {#if !drawer}
      <button
        type="button"
        class="nav-item collapse-btn"
        aria-label={collapsed ? m['sidebar.expand']() : m['sidebar.collapse']()}
        aria-expanded={!collapsed}
        title={collapsed ? m['sidebar.expand']() : m['sidebar.collapse']()}
        onclick={() => (collapsed = !collapsed)}
      >
        {#if collapsed}
          <PanelLeftOpen class="nav-icon" />
        {:else}
          <PanelLeftClose class="nav-icon" />
          <span class="nav-label">{m['sidebar.collapse']()}</span>
        {/if}
      </button>
    {/if}
  </div>
</nav>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .sidebar-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: var(--space-sm);
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
  }

  .zone-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .zone-title {
    margin: 0 0 4px;
    padding: 0 var(--space-sm);
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px var(--space-sm);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.85rem;
    font-weight: 500;
    text-align: left;
    text-decoration: none;
    cursor: pointer;
    transition:
      background var(--transition-fast),
      color var(--transition-fast);
  }

  .nav-item:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .nav-item:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .nav-item.active {
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
    background: var(--accent-subtle);
    color: var(--accent);
    font-weight: 600;
  }

  /* Iconos: componentes (lucide) — el compilador no rastrea clases en
     componentes, así que el selector es global con nombre propio. */
  :global(.nav-icon) {
    width: 18px;
    height: 18px;
    flex-shrink: 0;
  }

  .nav-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav-badge {
    flex-shrink: 0;
    padding: 0 6px;
    border-radius: var(--radius-pill);
    background: var(--bg-hover);
    color: var(--text-muted);
    font-size: 0.7rem;
    font-variant-numeric: tabular-nums;
  }

  .nav-item.active .nav-badge {
    background: var(--accent-solid);
    color: var(--accent-foreground);
  }

  .nav-badge.rail {
    display: none;
  }

  .sidebar-footer {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  .collapsed .sidebar-scroll,
  .collapsed .sidebar-footer {
    padding-inline: 6px;
  }

  .collapsed .nav-item {
    justify-content: center;
    padding-inline: 0;
  }

  .drawer .nav-item {
    min-height: 44px;
    padding-block: 10px;
  }

  .drawer .sidebar-footer {
    padding-bottom: calc(var(--space-sm) + var(--safe-bottom));
  }

  /* Tablet keeps a rail; the phone drawer explicitly opts out. */
  @media (max-width: 1023px) {
    .sidebar:not(.drawer) .zone-title,
    .sidebar:not(.drawer) .nav-label,
    .sidebar:not(.drawer) .collapse-btn {
      display: none;
    }

    .sidebar:not(.drawer) .nav-item {
      justify-content: center;
      min-height: 44px;
      padding-inline: 0;
    }

    .sidebar:not(.drawer) .nav-badge {
      display: none;
    }
  }
</style>
