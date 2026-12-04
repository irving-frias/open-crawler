<script lang="ts">
  import type { Snippet } from 'svelte';
  import { getLocale } from '#lib/paraglide/runtime.js';
  import { resolveTheme, resolveDensity } from '#lib/theme.js';
  import { Toaster } from '#lib/components/ui/sonner/index.js';
  import '../lib/tokens.css';
  import '../app.css';

  let { children }: { children: Snippet } = $props();

  $effect(() => {
    document.documentElement.lang = getLocale();

    function apply() {
      document.documentElement.setAttribute(
        'data-theme',
        resolveTheme(localStorage.getItem('theme') || 'system')
      );
      document.documentElement.setAttribute(
        'data-density',
        resolveDensity(localStorage.getItem('density') || 'comfortable')
      );
    }

    apply();
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    mq.addEventListener('change', apply);
    return () => mq.removeEventListener('change', apply);
  });
</script>

<div class="app">
  {@render children()}
</div>

<Toaster
  richColors
  closeButton
  position="bottom-right"
  class="app-toaster"
  toastOptions={{ class: 'bg-card border-border' }}
/>

<style>
  :global(body) {
    font-family: var(--font-sans);
    font-size: var(--text-base);
    line-height: var(--leading-normal);
    background: var(--bg-deep);
    color: var(--text);
    min-height: 100vh;
    min-height: 100dvh;
    overscroll-behavior: none;
    -webkit-font-smoothing: antialiased;
    -webkit-tap-highlight-color: transparent;
  }

  :global(a) {
    color: var(--accent);
    text-decoration: none;
    -webkit-tap-highlight-color: transparent;
  }
  :global(a:hover) {
    color: var(--accent-hover);
  }

  :global(.app-toaster) {
    right: max(12px, var(--safe-right));
    bottom: calc(12px + var(--safe-bottom));
    left: max(12px, var(--safe-left));
    width: auto;
    max-width: 420px;
    margin-left: auto;
  }

  @media (max-width: 767px) {
    :global(.app-toaster) {
      bottom: calc(12px + var(--mobile-nav-offset));
      width: auto;
    }
  }

  :global(button) {
    font-family: inherit;
    cursor: pointer;
    touch-action: manipulation;
  }

  :global(input),
  :global(textarea),
  :global(select) {
    font-family: inherit;
    font-size: inherit;
  }

  :global(input),
  :global(textarea) {
    font-size: 16px;
  }

  @media (min-width: 768px) {
    :global(input),
    :global(textarea) {
      font-size: inherit;
    }
  }

  .app {
    max-width: 1920px;
    margin: 0 auto;
  }
</style>
