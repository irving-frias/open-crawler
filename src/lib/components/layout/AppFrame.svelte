<script lang="ts">
  import type { Snippet } from 'svelte';
  import { m } from '#lib/paraglide/messages.js';
  import { phone } from '#lib/responsive.svelte.ts';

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
    mobileNavigation,
    collapsed = false,
    children,
  }: {
    header?: Snippet;
    sidebar?: Snippet;
    overlays?: Snippet;
    mobileNavigation?: Snippet;
    /** Rail mode for the sidebar (UI-013). No effect when there is no sidebar. */
    collapsed?: boolean;
    children: Snippet;
  } = $props();
</script>

<a class="skip-link" href="#main-content">{m['app.skip_to_content']()}</a>
<div class="app-frame" class:has-mobile-navigation={phone.current && !!mobileNavigation}>
  {#if sidebar && !phone.current}
    <aside class="app-sidebar" class:collapsed>{@render sidebar()}</aside>
  {/if}

  <div class="app-frame-column">
    {#if header}
      {@render header()}
    {/if}
    <main id="main-content" class="app-content" tabindex="-1">
      <div class="app-content-inner">{@render children()}</div>
    </main>
  </div>
</div>

{#if phone.current && mobileNavigation}
  {@render mobileNavigation()}
{/if}

{#if overlays}
  {@render overlays()}
{/if}

<style>
  .skip-link {
    position: fixed;
    z-index: calc(var(--z-modal) + 1);
    top: calc(8px + var(--safe-top));
    left: calc(8px + var(--safe-left));
    transform: translateY(-200%);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    padding: 10px 16px;
    color: var(--text);
    box-shadow: var(--neu-float);
  }

  .skip-link:focus {
    transform: translateY(0);
  }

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
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-md);
    padding-right: max(var(--space-md), var(--safe-right));
    padding-bottom: calc(var(--space-md) + var(--safe-bottom));
    padding-left: max(var(--space-md), var(--safe-left));
    overscroll-behavior: contain;
    scroll-padding-top: var(--space-md);
  }

  .app-content-inner {
    width: 100%;
    max-width: var(--content-max-width);
    min-width: 0;
    margin-inline: auto;
  }

  .app-content:focus {
    outline: none;
  }

  .has-mobile-navigation .app-content {
    padding-bottom: calc(var(--space-lg) + var(--mobile-nav-offset));
    scroll-padding-bottom: var(--mobile-nav-offset);
  }

  /* Tablet keeps a compact rail; phones use the modal drawer and bottom nav. */
  @media (min-width: 768px) and (max-width: 1023px) {
    .app-sidebar {
      width: var(--sidebar-width-rail);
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
