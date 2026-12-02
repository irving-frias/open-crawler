<script lang="ts">
  import type { Component, Snippet } from 'svelte';

  /**
   * EmptyState (UI-044) — shared empty/zero state.
   *
   * Centralises the icon + title + description + action pattern that used to be
   * duplicated inline (results table, launcher, problems dashboard, duplicates,
   * keywords). The action is a real focusable element supplied by the caller,
   * so keyboard and screen-reader behaviour stays correct.
   */
  let {
    icon,
    title,
    description = '',
    action,
    compact = false,
  }: {
    icon?: Component<{ class?: string }>;
    title: string;
    description?: string;
    action?: Snippet;
    /** Less vertical padding, for empty states inside panels/cards. */
    compact?: boolean;
  } = $props();
</script>

<div class="empty-state" class:compact>
  {#if icon}
    {@const Icon = icon}
    <Icon class="empty-icon" />
  {/if}
  <p class="empty-title">{title}</p>
  {#if description}
    <p class="empty-desc">{description}</p>
  {/if}
  {#if action}
    <div class="empty-action">{@render action()}</div>
  {/if}
</div>

<style>
  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 48px 20px;
    text-align: center;
    color: var(--text-muted);
  }

  .empty-state.compact {
    padding: 24px 16px;
  }

  /* El icono es un componente dinámico: el compilador no puede rastrear la
     clase, así que se aplica como selector global (nombre propio). */
  :global(.empty-icon) {
    width: 36px;
    height: 36px;
    color: var(--border-muted);
    margin-bottom: 4px;
  }

  .empty-title {
    margin: 0;
    font-size: 0.95rem;
    font-weight: 600;
    color: var(--text-secondary);
    max-width: 460px;
    overflow-wrap: break-word;
  }

  .empty-desc {
    margin: 0;
    font-size: 0.85rem;
    max-width: 460px;
    overflow-wrap: break-word;
  }

  .empty-action {
    margin-top: 6px;
  }
</style>
