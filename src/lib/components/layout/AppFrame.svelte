<script lang="ts">
  import type { Snippet } from 'svelte';

  /**
   * AppFrame (UI-010) — the application shell.
   *
   * Named `AppFrame` (not `AppShell`) because `AppShell` is the type of the
   * global store in `src/lib/app.svelte.ts`.
   *
   * Layout: an optional full-height sidebar on the left and a column with the
   * header on top and the scrollable main content below. Without a sidebar the
   * result is identical to the previous `+page.svelte` layout, which keeps the
   * refactor risk-free.
   */
  let {
    header,
    sidebar,
    overlays,
    collapsed = false,
    children,
  }: {
    header?: Snippet;
    sidebar?: Snippet;
    overlays?: Snippet;
    /** Rail mode for the sidebar (UI-013). No effect when there is no sidebar. */
    collapsed?: boolean;
    children: Snippet;
  } = $props();
</script>

<div class="app-frame">
  {#if sidebar}
    <aside class="app-sidebar" class:collapsed>{@render sidebar()}</aside>
  {/if}

  <div class="app-frame-column">
    {#if header}
      {@render header()}
    {/if}
    <main class="app-content">{@render children()}</main>
  </div>
</div>

{#if overlays}
  {@render overlays()}
{/if}

<style>
  .app-frame {
    display: flex;
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
  }

  .app-sidebar {
    flex-shrink: 0;
    width: var(--sidebar-width-normal);
    overflow-y: auto;
    overscroll-behavior: contain;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border);
    transition: width var(--transition-base);
  }

  .app-sidebar.collapsed {
    width: var(--sidebar-width-rail);
  }

  .app-frame-column {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .app-content {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-md);
    padding-bottom: calc(var(--space-md) + env(safe-area-inset-bottom));
    overscroll-behavior: contain;
  }

  /* Interim: below 1024px the sidebar becomes a rail (UI-045 turns it into a
     drawer). Navigation must never disappear on small screens. */
  @media (max-width: 1023px) {
    .app-sidebar {
      width: var(--sidebar-width-rail);
    }
  }

  @media (max-width: 767px) {
    .app-content {
      padding: var(--space-md);
      padding-bottom: calc(var(--space-md) + env(safe-area-inset-bottom));
    }
  }

  @media (min-width: 768px) {
    .app-content {
      padding: var(--space-lg);
    }
  }

  @media (min-width: 1024px) {
    .app-content {
      padding: var(--space-lg);
      padding-bottom: calc(var(--space-lg) + env(safe-area-inset-bottom));
    }
  }

  @media (min-width: 1440px) {
    .app-content {
      padding: var(--space-lg) var(--space-xl);
      padding-bottom: calc(var(--space-lg) + env(safe-area-inset-bottom));
    }
  }
</style>
