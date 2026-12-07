<script lang="ts">
  /**
   * KpiCard (UI-041) — metric card used by the overview dashboard.
   *
   * Replaces the ad-hoc `.stat-card` markup. The value is already formatted by
   * the caller (locale, units, grades) so the component stays presentational.
   * When `href` is provided the whole card becomes a link (keyboard focusable).
   */
  let {
    label,
    value,
    tone = 'default',
    href,
    hint = '',
  }: {
    label: string;
    value: string;
    tone?: 'default' | 'warning' | 'danger' | 'success';
    /** Optional deep link; renders the card as an anchor. */
    href?: string;
    /** Optional secondary line (e.g. a delta or unit). */
    hint?: string;
  } = $props();
</script>

{#if href}
  <a class="kpi-card" data-tone={tone} {href}>
    <span class="kpi-label">{label}</span>
    <span class="kpi-value">{value}</span>
    {#if hint}<span class="kpi-hint">{hint}</span>{/if}
  </a>
{:else}
  <div class="kpi-card" data-tone={tone}>
    <span class="kpi-label">{label}</span>
    <span class="kpi-value">{value}</span>
    {#if hint}<span class="kpi-hint">{hint}</span>{/if}
  </div>
{/if}

<style>
  .kpi-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: var(--space-md);
    background: var(--bg-card);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-sm);
    color: inherit;
    text-decoration: none;
  }

  a.kpi-card:hover {
    border-color: var(--border-strong);
    box-shadow: var(--shadow-md);
  }

  a.kpi-card:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .kpi-label {
    font-size: 0.8rem;
    color: var(--text-muted);
  }

  .kpi-value {
    font-size: 1.5rem;
    font-weight: 700;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .kpi-hint {
    font-size: 0.75rem;
    color: var(--text-muted);
  }

  .kpi-card[data-tone='danger'] .kpi-value {
    color: var(--danger);
  }

  .kpi-card[data-tone='warning'] .kpi-value {
    color: var(--warning);
  }

  .kpi-card[data-tone='success'] .kpi-value {
    color: var(--success);
  }

  /* Densidad compacta: menos padding, misma rejilla. */
  :global(html[data-density='compact']) .kpi-card {
    padding: var(--space-sm);
    gap: 2px;
  }

  :global(html[data-density='compact']) .kpi-value {
    font-size: 1.25rem;
  }
</style>
