<script lang="ts">
  import { Check, FolderOpen, Plus } from '@lucide/svelte';
  import { m } from '#lib/paraglide/messages.js';
  import * as Sheet from '#lib/components/ui/sheet/index.js';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Input } from '#lib/components/ui/input/index.js';
  import type { ProjectsStore } from '#lib/app.svelte.ts';

  let {
    open = $bindable(false),
    projects,
    selectedProjectId,
    newProjectName = $bindable(),
    onSelect,
    onCreate,
  }: {
    open: boolean;
    projects: ProjectsStore;
    selectedProjectId: string;
    newProjectName: string;
    onSelect: (id: string) => void;
    onCreate: () => void;
  } = $props();

  function createProject() {
    if (!newProjectName.trim()) return;
    onCreate();
    open = false;
  }
</script>

<Sheet.Root bind:open>
  <Sheet.Content side="bottom" class="max-h-[85dvh] gap-0 overflow-hidden p-0">
    <Sheet.Header class="border-b border-border px-5 py-4 pr-14 text-left">
      <Sheet.Title>{m['mobile.projects']()}</Sheet.Title>
      <Sheet.Description>{m['app.select_project_hint']()}</Sheet.Description>
    </Sheet.Header>
    <div class="project-sheet-scroll">
      <div class="create-row">
        <label class="sr-only" for="mobile-project-name">
          {m['sidebar.new_project_placeholder']()}
        </label>
        <Input
          id="mobile-project-name"
          bind:value={newProjectName}
          placeholder={m['sidebar.new_project_placeholder']()}
          onkeydown={(event) => event.key === 'Enter' && createProject()}
        />
        <Button
          size="icon"
          class="size-11 shrink-0"
          disabled={!newProjectName.trim()}
          onclick={createProject}
          aria-label={m['sidebar.new_project_placeholder']()}
        >
          <Plus />
        </Button>
      </div>
      <div class="project-options">
        {#each projects.optimistic as project (project.id)}
          <button
            type="button"
            class="project-option"
            class:selected={project.id === selectedProjectId}
            aria-current={project.id === selectedProjectId ? 'true' : undefined}
            onclick={() => {
              onSelect(project.id);
              open = false;
            }}
          >
            <FolderOpen aria-hidden="true" />
            <span>{project.name}</span>
            {#if project.id === selectedProjectId}<Check aria-hidden="true" />{/if}
          </button>
        {:else}
          <p class="empty">{m['sidebar.no_projects']()}</p>
        {/each}
      </div>
    </div>
  </Sheet.Content>
</Sheet.Root>

<style>
  .project-sheet-scroll {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 16px max(20px, var(--safe-right)) calc(20px + var(--safe-bottom))
      max(20px, var(--safe-left));
  }

  .create-row {
    display: flex;
    gap: 8px;
    margin-bottom: 16px;
  }

  .project-options {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .project-option {
    display: flex;
    min-height: 48px;
    align-items: center;
    gap: 12px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    padding: 10px 12px;
    color: var(--text);
    text-align: left;
  }

  .project-option.selected {
    background: var(--accent-subtle);
    color: var(--accent);
  }

  .project-option span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  :global(.project-option svg) {
    width: 20px;
    flex-shrink: 0;
  }

  .empty {
    color: var(--text-muted);
    text-align: center;
  }
</style>
