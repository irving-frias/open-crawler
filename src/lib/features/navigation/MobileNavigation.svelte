<script lang="ts">
  import { Gauge, LayoutGrid, List, Menu } from '@lucide/svelte';
  import { m } from '#lib/paraglide/messages.js';
  import type { TabValue } from '#lib/app.svelte.ts';

  let {
    activeTab,
    resultsTotal = 0,
    onSelect,
    onMenu,
  }: {
    activeTab: TabValue;
    resultsTotal?: number;
    onSelect: (tab: TabValue) => void;
    onMenu: () => void;
  } = $props();

  const destinations = $derived([
    { id: 'results' as const, label: m['mobile.results'](), icon: List },
    { id: 'overview' as const, label: m['mobile.overview'](), icon: LayoutGrid },
    { id: 'seo' as const, label: m['tabs.seo'](), icon: Gauge },
  ]);
  const inPrimaryDestination = $derived(
    destinations.some((destination) => destination.id === activeTab)
  );
</script>

<nav class="mobile-navigation" aria-label={m['mobile.primary']()}>
  {#each destinations as destination (destination.id)}
    {@const Icon = destination.icon}
    <button
      type="button"
      class:active={activeTab === destination.id}
      aria-current={activeTab === destination.id ? 'page' : undefined}
      aria-label={destination.id === 'results' && resultsTotal > 0
        ? `${destination.label}, ${resultsTotal.toLocaleString()}`
        : destination.label}
      onclick={() => onSelect(destination.id)}
    >
      <span class="icon-wrap">
        <Icon aria-hidden="true" />
        {#if destination.id === 'results' && resultsTotal > 0}
          <span class="result-dot" aria-hidden="true"></span>
        {/if}
      </span>
      <span>{destination.label}</span>
    </button>
  {/each}
  <button
    type="button"
    class:active={!inPrimaryDestination}
    aria-current={!inPrimaryDestination ? 'page' : undefined}
    aria-label={m['mobile.menu']()}
    onclick={onMenu}
  >
    <Menu aria-hidden="true" />
    <span>{m['mobile.menu']()}</span>
  </button>
</nav>

<style>
  .mobile-navigation {
    position: fixed;
    z-index: var(--z-header);
    inset: auto 0 0;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    padding: 4px max(8px, var(--safe-right)) var(--safe-bottom) max(8px, var(--safe-left));
    border-top: 1px solid var(--border);
    background: var(--bg-sidebar);
    box-shadow: 0 -4px 20px rgb(0 0 0 / 12%);
  }

  button {
    position: relative;
    display: flex;
    min-width: 0;
    min-height: 52px;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.68rem;
    line-height: 1.2;
  }

  button.active {
    background: var(--accent-subtle);
    color: var(--accent);
    font-weight: 600;
  }

  button:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }

  :global(.mobile-navigation svg) {
    width: 21px;
    height: 21px;
  }

  .icon-wrap {
    position: relative;
    display: inline-flex;
  }

  .result-dot {
    position: absolute;
    top: -2px;
    right: -4px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }

  @media (min-width: 768px) {
    .mobile-navigation {
      display: none;
    }
  }
</style>
