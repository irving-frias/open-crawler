<script lang="ts">
  import { m } from '#lib/paraglide/messages.js';
  import { ChevronDown, FolderOpen, Menu, Plus, Settings } from '@lucide/svelte';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Input } from '#lib/components/ui/input/index.js';
  import { phone } from '#lib/responsive.svelte.ts';
  import type { ProjectsStore } from '#lib/app.svelte.ts';

  let {
    projects,
    selectedProjectId,
    newProjectName = $bindable(),
    onSelect,
    onCreate,
    onOpenSettings,
    onOpenLauncher,
    onOpenNavigation,
    onOpenProjects,
    sectionLabel = '',
    compact = false,
    showSettings = true,
  }: {
    projects: ProjectsStore;
    selectedProjectId: string;
    newProjectName: string;
    onSelect: (id: string) => void;
    onCreate: () => void;
    onOpenSettings: () => void;
    onOpenLauncher?: () => void;
    onOpenNavigation?: () => void;
    onOpenProjects?: () => void;
    sectionLabel?: string;
    compact?: boolean;
    showSettings?: boolean;
  } = $props();

  const projectName = $derived(
    projects.optimistic.find((project) => project.id === selectedProjectId)?.name ?? ''
  );
</script>

<header class="app-header" class:compact class:mobile={phone.current}>
  {#if phone.current}
    <div class="mobile-header-row">
      <Button
        variant="ghost"
        size="icon"
        class="mobile-header-action"
        onclick={onOpenNavigation}
        aria-label={m['mobile.open_navigation']()}
      >
        <Menu />
      </Button>
      <div class="mobile-heading">
        <span class="mobile-project-name" title={projectName}>
          {projectName || m['app.title']()}
        </span>
        <strong>{sectionLabel}</strong>
      </div>
      <Button
        variant="ghost"
        size="icon"
        class="mobile-header-action"
        onclick={onOpenProjects}
        aria-label={m['mobile.switch_project']()}
        title={m['mobile.switch_project']()}
      >
        <FolderOpen />
      </Button>
      {#if showSettings}
        <Button
          variant="ghost"
          size="icon"
          class="mobile-header-action"
          onclick={onOpenSettings}
          aria-label={m['settings.title']()}
        >
          <Settings />
        </Button>
      {/if}
    </div>
  {:else}
    <div class="header-left">
      <button
        type="button"
        class="logo-btn"
        onclick={onOpenLauncher}
        title={m['app.all_projects']()}
        aria-label={m['app.all_projects']()}
      >
        <h1 class="logo">{m['app.title']()}</h1>
      </button>
      {#if compact}<span class="header-project-name">{projectName}</span>{/if}
      {#if showSettings}
        <Button
          variant="ghost"
          size="icon"
          class="btn-settings"
          onclick={onOpenSettings}
          aria-label={m['settings.title']()}
          title={m['settings.title']()}
        >
          <Settings class="size-4" />
        </Button>
      {/if}
    </div>

    {#if !compact}
      <div class="header-center">
        <div class="project-create">
          <label class="sr-only" for="desktop-project-name">
            {m['sidebar.new_project_placeholder']()}
          </label>
          <Input
            id="desktop-project-name"
            type="text"
            bind:value={newProjectName}
            placeholder={m['sidebar.new_project_placeholder']()}
            onkeydown={(event) => event.key === 'Enter' && newProjectName.trim() && onCreate()}
          />
          <Button
            size="icon"
            onclick={onCreate}
            disabled={!newProjectName.trim()}
            aria-label={m['sidebar.new_project_placeholder']()}
            title={m['sidebar.new_project_placeholder']()}
          >
            <Plus class="size-4" />
          </Button>
        </div>
      </div>

      <nav class="project-list-header" aria-label={m['mobile.projects']()}>
        {#each projects.optimistic as project (project.id)}
          <button
            type="button"
            class="project-chip"
            class:selected={project.id === selectedProjectId}
            aria-current={project.id === selectedProjectId ? 'true' : undefined}
            onclick={() => onSelect(project.id)}
          >
            <span class="project-avatar">
              {project.name.trim().charAt(0).toUpperCase() || '?'}
            </span>
            <span class="project-name">{project.name}</span>
            {#if project.id === selectedProjectId}<ChevronDown class="size-3" />{/if}
          </button>
        {/each}
        {#if projects.optimistic.length === 0}
          <div class="empty-projects">{m['sidebar.no_projects']()}</div>
        {/if}
      </nav>
    {/if}
  {/if}
</header>

<style>
  .app-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    padding: calc(10px + var(--safe-top)) max(12px, var(--safe-right)) 10px
      max(12px, var(--safe-left));
    border-bottom: 1px solid var(--border);
    background: var(--bg-sidebar);
    z-index: var(--z-header);
  }

  .mobile-header-row {
    display: flex;
    width: 100%;
    min-height: 48px;
    align-items: center;
    gap: 4px;
  }

  :global(.mobile-header-action) {
    width: 44px;
    height: 44px;
    flex-shrink: 0;
  }

  .mobile-heading {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    padding-inline: 6px;
    line-height: 1.3;
  }

  .mobile-heading strong,
  .mobile-project-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mobile-heading strong {
    font-size: 0.95rem;
  }

  .mobile-project-name {
    color: var(--text-muted);
    font-size: 0.7rem;
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .header-center {
    display: flex;
    flex: 1 1 100%;
    align-items: center;
    min-width: 180px;
  }

  .project-create {
    display: flex;
    gap: 6px;
    width: 100%;
    max-width: 420px;
  }

  .project-list-header {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 8px;
    overflow-x: auto;
    overflow-y: hidden;
    scroll-behavior: smooth;
    scroll-snap-type: x proximity;
    padding: 4px 2px;
    scrollbar-width: thin;
    scrollbar-color: var(--border-muted) transparent;
  }

  .project-chip {
    display: inline-flex;
    min-height: 44px;
    flex-shrink: 0;
    align-items: center;
    gap: 8px;
    scroll-snap-align: start;
    border: 1px solid transparent;
    border-radius: var(--radius-xl);
    background: var(--bg-card);
    padding: 8px 14px;
    box-shadow: var(--neu-raised-sm);
    color: var(--text);
    font-size: 0.85rem;
    transition:
      background var(--transition-base),
      transform var(--transition-fast),
      box-shadow var(--transition-base);
  }

  .project-chip.selected {
    border-left-color: var(--accent);
    background: var(--accent-subtle);
    box-shadow: var(--neu-pressed-sm);
  }

  .project-chip:focus-visible,
  .logo-btn:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }

  .project-name {
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }

  .project-avatar {
    display: flex;
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    background: var(--accent-gradient);
    color: #fff;
    font-size: 0.72rem;
    font-weight: 700;
    text-transform: uppercase;
  }

  .empty-projects {
    padding: 10px 12px;
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .logo {
    margin: 0;
    background: var(--accent-gradient);
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
    font-size: 1.1rem;
    white-space: nowrap;
  }

  .logo-btn {
    display: inline-flex;
    min-height: 40px;
    align-items: center;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    padding: 0;
  }

  .header-project-name {
    max-width: 240px;
    overflow: hidden;
    color: var(--text);
    font-size: 0.95rem;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (hover: hover) {
    .project-chip:hover {
      transform: translateY(-1px);
      background: var(--bg-hover);
      box-shadow: var(--neu-raised-md);
    }
  }

  @media (min-width: 768px) {
    .app-header {
      flex-wrap: nowrap;
      gap: 16px;
      padding: calc(12px + var(--safe-top)) max(20px, var(--safe-right)) 12px
        max(20px, var(--safe-left));
    }

    .header-center {
      flex: 0 1 420px;
    }

    .project-list-header {
      width: auto;
      min-width: 0;
      flex: 1;
    }

    .project-chip {
      padding: 10px 16px;
      font-size: 0.9rem;
    }

    .project-name {
      max-width: 180px;
    }
  }

  @media (min-width: 1024px) {
    .app-header {
      gap: 20px;
      padding: calc(14px + var(--safe-top)) max(24px, var(--safe-right)) 14px
        max(24px, var(--safe-left));
    }

    .header-center {
      flex: 0 1 520px;
    }

    .project-create {
      max-width: 520px;
    }
  }

  @media (min-width: 1440px) {
    .app-header {
      padding-inline: max(32px, var(--safe-left)) max(32px, var(--safe-right));
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .project-list-header {
      scroll-behavior: auto;
    }

    .project-chip {
      transition: none;
    }
  }
</style>
