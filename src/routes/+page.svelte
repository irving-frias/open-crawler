<script lang="ts">
  import { m } from '#lib/paraglide/messages.js';
  import { SearchX, Pencil, Trash2, Loader2 } from '@lucide/svelte';
  import { setAppShell } from '#lib/app.svelte.ts';
  import { navigation } from '#lib/navigation.svelte.ts';
  import * as api from '#lib/api/index.ts';
  import AppFrame from '#lib/components/layout/AppFrame.svelte';
  import Sidebar from '#lib/features/navigation/Sidebar.svelte';
  import EmptyState from '#lib/components/EmptyState.svelte';
  import AppHeader from '#lib/features/project/AppHeader.svelte';
  import ProjectLauncher from '#lib/features/project/ProjectLauncher.svelte';
  import DeleteProjectDialog from '#lib/features/project/DeleteProjectDialog.svelte';
  import CrawlControls from '#lib/features/crawl-controls/CrawlControls.svelte';
  import CrawlProgress from '#lib/features/crawl-controls/CrawlProgress.svelte';
  import ResumeDialog from '#lib/features/crawl-controls/ResumeDialog.svelte';
  import ResultsView from '#lib/features/results/ResultsView.svelte';
  import CommandPalette from '#lib/features/shortcuts/CommandPalette.svelte';
  import ShortcutsHelp from '#lib/features/shortcuts/ShortcutsHelp.svelte';
  import { installGlobalShortcuts } from '#lib/shortcuts.ts';
  import ExportProgressBar from '#lib/features/export/ExportProgressBar.svelte';
  import TransferDialog from '#lib/features/transfer/TransferDialog.svelte';
  import Splash from '#lib/features/splash/Splash.svelte';
  import { loadSidebarCollapsed, saveSidebarCollapsed } from '#lib/ui-prefs.ts';
  import { Input } from '#lib/components/ui/input/index.js';
  import { Button } from '#lib/components/ui/button/index.js';
  import * as Sheet from '#lib/components/ui/sheet/index.js';
  import MobileNavigation from '#lib/features/navigation/MobileNavigation.svelte';
  import ProjectSwitcherSheet from '#lib/features/project/ProjectSwitcherSheet.svelte';
  import { phone, motionBehavior, isAndroid } from '#lib/responsive.svelte.ts';
  import { MobileHistoryController } from '#lib/mobile-history.ts';
  import type { TabValue } from '#lib/app.svelte.ts';

  // The main window is the launcher on desktop (no `?project`); a dedicated
  // project window loads `index.html?project={id}` and is pinned to that
  // project. Mobile keeps the single-window app with the project switcher.
  const projectId =
    typeof window !== 'undefined'
      ? new URLSearchParams(window.location.search).get('project')
      : null;
  const mobileUA =
    typeof navigator !== 'undefined' && /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
  const isLauncher = !projectId && !mobileUA;

  const app = setAppShell(projectId, isLauncher);

  let PageDetailPanel = $state<
    typeof import('#lib/features/page-detail/PageDetailPanel.svelte').default | null
  >(null);
  let SettingsModal = $state<
    typeof import('#lib/features/settings/SettingsModal.svelte').default | null
  >(null);

  const splashMountTime = Date.now();
  let splashVisible = $state(true);
  let splashGone = $state(false);

  // Command palette + shortcuts help (T18 §2).
  let paletteOpen = $state(false);
  let helpOpen = $state(false);

  // Sidebar rail state (UI-013), persisted across reloads.
  let sidebarCollapsed = $state(loadSidebarCollapsed());
  let navigationOpen = $state(false);
  let projectsOpen = $state(false);
  $effect(() => saveSidebarCollapsed(sidebarCollapsed));
  $effect(() => {
    if (!phone.current) {
      navigationOpen = false;
      projectsOpen = false;
    }
  });

  function activeSectionLabel(tab: TabValue): string {
    if (tab === 'results') return m['mobile.results']();
    if (tab === 'overview') return m['tabs.overview']();
    if (tab === 'dashboard') return m['tabs.issues_dashboard']();
    if (tab === 'site_tree') return m['tabs.site_tree']();
    if (tab === 'comparator') return m['tabs.comparator']();
    if (tab === 'duplicates') return m['tabs.duplicates']();
    if (tab === 'keywords') return m['tabs.keywords']();
    if (tab === 'redirects') return m['tabs.redirects']();
    if (tab === 'schedule') return m['tabs.schedule']();
    if (tab === 'seo') return m['tabs.seo']();
    if (tab === 'links') return m['tabs.links']();
    return m['tabs.extraction']();
  }

  function selectMobileTab(tab: TabValue) {
    navigationOpen = false;
    navigation.goToTab(tab);
  }

  function handleNewCrawl() {
    navigationOpen = false;
    navigation.goToTab('results', { scroll: false });
    requestAnimationFrame(() => {
      document
        .getElementById('crawl-controls')
        ?.scrollIntoView({ behavior: motionBehavior(), block: 'start' });
      if (phone.current) {
        window.setTimeout(
          () => document.getElementById('seed')?.focus({ preventScroll: true }),
          250
        );
      }
    });
  }

  $effect(() => {
    if (!phone.current || !isAndroid) return;
    function handleBack() {
      const action = mobileHistory?.handlePop() ?? 'back';
      if (action === 'programmatic') return;
      if (action === 'navigation') navigationOpen = false;
      else if (action === 'projects') projectsOpen = false;
      else if (action === 'detail') navigation.closeDetail();
      else navigation.goBack();
    }
    window.addEventListener('popstate', handleBack);
    return () => window.removeEventListener('popstate', handleBack);
  });

  const mobileHistory =
    typeof window !== 'undefined' ? new MobileHistoryController(window.history) : null;

  $effect(() => {
    if (!isAndroid || !mobileHistory) return;
    if (navigationOpen) mobileHistory.open('navigation');
    else mobileHistory.close('navigation');
  });

  $effect(() => {
    if (!isAndroid || !mobileHistory) return;
    if (projectsOpen) mobileHistory.open('projects');
    else mobileHistory.close('projects');
  });

  $effect(() => {
    if (!isAndroid || !mobileHistory) return;
    if (app.detailPageId) mobileHistory.open('detail');
    else mobileHistory.close('detail');
  });

  $effect(() => {
    // Install once, after init, with cleanup on unmount.
    if (!app.initialized) return;
    return installGlobalShortcuts(app, {
      openPalette: () => (paletteOpen = true),
      closePalette: () => {
        if (!paletteOpen) return false;
        paletteOpen = false;
        return true;
      },
      openHelp: () => (helpOpen = true),
      closeHelp: () => {
        if (!helpOpen) return false;
        helpOpen = false;
        return true;
      },
    });
  });

  const resultsActive = $derived(
    app.results.items.length > 0 ||
      app.streamedCount > 0 ||
      app.resultsLoading ||
      app.activeFilters.statusCodes.length > 0 ||
      app.activeFilters.severities.length > 0 ||
      app.activeFilters.depth !== undefined ||
      app.activeFilters.missingTitle ||
      app.activeFilters.duplicateTitle ||
      app.activeFilters.noindexOnly ||
      app.activeFilters.is404 ||
      app.activeFilters.issueType !== '' ||
      app.searchQuery !== '' ||
      app.debouncedSearch !== ''
  );

  // Restore the persisted navigation context once the app is ready
  // (T17 §4.2); re-runs when the user switches projects.
  $effect(() => {
    if (app.initialized && app.selectedProjectId) {
      navigation.bind(app);
    }
  });

  $effect(() => {
    if (app.initialized && !splashGone) {
      const remaining = Math.max(0, 800 - (Date.now() - splashMountTime));
      const timer = setTimeout(() => {
        splashVisible = false;
        setTimeout(() => {
          splashGone = true;
        }, 450);
      }, remaining);
      return () => clearTimeout(timer);
    }
  });

  $effect(() => {
    if (app.detailPageId && !PageDetailPanel) {
      import('#lib/features/page-detail/PageDetailPanel.svelte').then(
        (m) => (PageDetailPanel = m.default)
      );
    }
  });

  $effect(() => {
    if (app.settingsModalOpen && !SettingsModal) {
      import('#lib/features/settings/SettingsModal.svelte').then(
        (m) => (SettingsModal = m.default)
      );
    }
  });

  // When the project pinned to a dedicated window is deleted, close that window.
  $effect(() => {
    if (projectId && app.initialized && !app.selectedProjectId) {
      api.windows.closeProjectWindow(projectId).catch(() => {});
    }
  });

  function openProject(id: string, name: string) {
    if (mobileUA) {
      app.selectProject(id);
      return;
    }
    api.windows
      .openProjectWindow(id, name)
      .catch((e) => console.error('[Launcher] Failed to open window:', e));
  }

  async function handleLauncherCreate() {
    await app.createProject();
    const id = app.selectedProjectId;
    const name = app.getSelectedProject()?.name ?? '';
    if (id) openProject(id, name);
  }

  function onBackToLauncher() {
    if (projectId) {
      api.windows.closeProjectWindow(projectId).catch(() => {});
    }
  }
</script>

{#if isLauncher}
  <ProjectLauncher
    projects={app.projects.optimistic}
    bind:newProjectName={app.newProjectName}
    onCreate={handleLauncherCreate}
    onOpenProject={openProject}
    onOpenSettings={() => (app.settingsModalOpen = true)}
    onDeleteProject={app.requestDelete}
  />
{:else}
  <AppFrame collapsed={sidebarCollapsed}>
    {#snippet header()}
      <AppHeader
        projects={app.projects}
        selectedProjectId={app.selectedProjectId}
        bind:newProjectName={app.newProjectName}
        onSelect={app.selectProject}
        onCreate={app.createProject}
        onOpenSettings={() => (app.settingsModalOpen = true)}
        onOpenLauncher={projectId ? onBackToLauncher : undefined}
        onOpenNavigation={() => (navigationOpen = true)}
        onOpenProjects={() => (projectsOpen = true)}
        sectionLabel={activeSectionLabel(app.activeTab)}
        compact={!!projectId}
        showSettings={!projectId}
      />
    {/snippet}

    {#snippet sidebar()}
      <Sidebar
        activeTab={app.activeTab}
        resultsTotal={app.results.total}
        bind:collapsed={sidebarCollapsed}
        onSelect={(tab) => navigation.goToTab(tab)}
        onNewCrawl={handleNewCrawl}
        onOpenSettings={() => (app.settingsModalOpen = true)}
      />
    {/snippet}

    {#snippet mobileNavigation()}
      <MobileNavigation
        activeTab={app.activeTab}
        resultsTotal={app.results.total}
        onSelect={selectMobileTab}
        onMenu={() => (navigationOpen = true)}
      />
    {/snippet}

    {#snippet overlays()}
      <Sheet.Root bind:open={navigationOpen}>
        <Sheet.Content side="left" class="gap-0 overflow-hidden" showCloseButton={true}>
          <Sheet.Header class="sr-only">
            <Sheet.Title>{m['mobile.navigation_title']()}</Sheet.Title>
            <Sheet.Description>{m['mobile.navigation_description']()}</Sheet.Description>
          </Sheet.Header>
          <div class="mobile-drawer-nav">
            <Sidebar
              drawer
              activeTab={app.activeTab}
              resultsTotal={app.results.total}
              collapsed={false}
              onSelect={selectMobileTab}
              onNewCrawl={handleNewCrawl}
              onOpenSettings={() => {
                navigationOpen = false;
                app.settingsModalOpen = true;
              }}
            />
          </div>
        </Sheet.Content>
      </Sheet.Root>
      {#if !splashGone}
        <Splash visible={splashVisible} />
      {/if}
      {#if PageDetailPanel}
        <PageDetailPanel bind:pageId={app.detailPageId} onClose={() => navigation.closeDetail()} />
      {/if}
    {/snippet}

    {#if !app.initialized}
      <div class="boot-state">
        <Loader2 class="boot-spinner" />
        <span>{m['app.loading']()}</span>
      </div>
    {:else if !app.selectedProjectId}
      <div class="no-project">
        <EmptyState
          icon={SearchX}
          title={m['app.select_project']()}
          description={m['app.select_project_hint']()}
        />
      </div>
    {:else}
      <div class="project-header" class:phone-project-header={phone.current}>
        {#if app.renamingProjectId === app.selectedProjectId}
          <Input
            type="text"
            bind:value={app.renamingName}
            onkeydown={(e) => {
              if (e.key === 'Enter') app.confirmRename();
              if (e.key === 'Escape') app.cancelRename();
            }}
            onblur={app.confirmRename}
            class="h-9 max-w-xs text-base"
            placeholder={m['sidebar.new_project_placeholder']()}
          />
        {:else}
          <h2 class="project-title">
            {#if app.siteFavicon}
              <img src={app.siteFavicon} alt="" class="site-favicon" />
            {/if}
            <span>{app.getSelectedProject()?.name}</span>
          </h2>
          <div class="project-actions">
            <Button
              variant="ghost"
              size="sm"
              class="btn-project-action"
              title={m['sidebar.rename']()}
              aria-label={m['sidebar.rename']()}
              onclick={() => {
                const p = app.getSelectedProject();
                if (p) app.startRename(p.id, p.name);
              }}
            >
              <Pencil class="size-4" />
              <span>{m['sidebar.rename']()}</span>
            </Button>
            <Button
              variant="ghost"
              size="sm"
              class="btn-project-action hover:bg-destructive hover:text-white"
              title={m['sidebar.delete']()}
              aria-label={m['sidebar.delete']()}
              onclick={() => app.requestDelete(app.selectedProjectId)}
            >
              <Trash2 class="size-4" />
              <span>{m['sidebar.delete']()}</span>
            </Button>
          </div>
        {/if}
      </div>

      {#if app.error}
        <div class="error">{app.error}</div>
      {/if}

      <ResumeDialog
        bind:open={app.showResumeDialog}
        resumableInfo={app.resumableInfo}
        elapsedLabel={app.formatDuration(app.resumableInfo?.elapsed_secs ?? 0)}
        onFreshStart={() => {
          app.showResumeDialog = false;
          app.startCrawl(false);
        }}
        onResume={() => app.startCrawl(true)}
      />

      <section id="crawl-controls" class="crawl-anchor">
        <CrawlControls
          status={app.status}
          resumableInfo={app.resumableInfo}
          hasResults={app.results.items.length > 0}
          exporting={app.exportProgress.running}
          bind:seedUrl={app.seedUrl}
          bind:listMode={app.listMode}
          bind:urlList={app.urlList}
          bind:sitemapUrl={app.sitemapUrl}
          bind:maxDepth={app.maxDepth}
          bind:maxCrawlTime={app.maxCrawlTime}
          bind:proxyUrl={app.proxyUrl}
          bind:proxyUser={app.proxyUser}
          bind:proxyPass={app.proxyPass}
          bind:cookies={app.cookies}
          bind:siteUser={app.siteUser}
          bind:sitePass={app.sitePass}
          bind:respectRobots={app.respectRobots}
          bind:checkSitemap={app.checkSitemap}
          bind:checkSemantics={app.checkSemantics}
          bind:renderJs={app.renderJs}
          bind:renderWaitMs={app.renderWaitMs}
          onStart={app.handleStartCrawl}
          onStop={app.stopCrawl}
          onRefresh={() => app.loadResults(app.currentPage)}
          onExport={app.exportFull}
          onTransfer={() => (app.transferDialogOpen = true)}
        />
      </section>

      {#if app.status === 'running'}
        <CrawlProgress
          progress={app.progress}
          streamedCount={app.streamedCount}
          projectId={app.selectedProjectId ?? undefined}
          onStop={app.stopCrawl}
        />
      {/if}

      {#if app.sitemapInfo}
        <div class="sitemap-info">{app.sitemapInfo}</div>
      {/if}

      {#if resultsActive || app.activeTab !== 'results'}
        <ResultsView
          bind:activeTab={app.activeTab}
          results={app.results}
          resultsLoading={app.resultsLoading}
          currentPage={app.currentPage}
          pageSize={app.pageSize}
          bind:pageSizeSelect={app.pageSizeSelect}
          filters={app.activeFilters}
          filterOptions={app.filterOptions}
          debouncedSearch={app.debouncedSearch}
          bind:expandedIssueUrl={app.expandedIssueUrl}
          selectedProjectId={app.selectedProjectId}
          projectName={app.getSelectedProject()?.name ?? ''}
          onPageSizeChange={app.changePageSize}
          onGoToPage={app.goToPage}
          onOpenDetail={app.openDetail}
          onSearch={app.onSearchInput}
          onFilterChange={app.handleFilterChange}
          onFilterIssueType={(t) => navigation.filterByIssueType(t)}
          onClearFilter={() => navigation.clearIssueFilter()}
          onRecrawlDone={() => app.loadResults(app.currentPage)}
        />
      {/if}
    {/if}
  </AppFrame>
  <ProjectSwitcherSheet
    bind:open={projectsOpen}
    projects={app.projects}
    selectedProjectId={app.selectedProjectId}
    bind:newProjectName={app.newProjectName}
    onSelect={app.selectProject}
    onCreate={app.createProject}
  />
{/if}

{#if SettingsModal}
  <SettingsModal bind:open={app.settingsModalOpen} />
{/if}

<CommandPalette {app} bind:open={paletteOpen} />
<ShortcutsHelp bind:open={helpOpen} />

<ExportProgressBar exportProgress={app.exportProgress} />

<TransferDialog bind:open={app.transferDialogOpen} />

<DeleteProjectDialog
  bind:open={app.deleteDialogOpen}
  pendingId={app.deletePendingId}
  onDelete={app.deleteProject}
  onClose={app.closeDelete}
/>

<style>
  .crawl-anchor {
    scroll-margin-top: var(--space-md);
  }

  .no-project {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: var(--text-muted);
  }

  .project-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    margin-bottom: var(--space-md);
  }

  .phone-project-header {
    margin-bottom: 0;
  }

  .phone-project-header .project-title {
    display: none;
  }

  .phone-project-header .project-actions {
    width: 100%;
    justify-content: flex-end;
  }

  .mobile-drawer-nav {
    height: 100%;
    min-height: 0;
  }

  .project-header h2 {
    font-size: 1.4rem;
    color: var(--text);
    margin: 0;
  }

  .project-title {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .project-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .boot-state {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--text-muted);
    font-size: 0.9rem;
  }

  :global(.boot-spinner) {
    animation: spin 1s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .site-favicon {
    width: 20px;
    height: 20px;
    border-radius: 6px;
    object-fit: contain;
    background: var(--bg-card);
  }

  .error {
    background: var(--danger-subtle);
    border: none;
    box-shadow: var(--neu-raised-sm);
    color: var(--danger);
    padding: 12px 16px;
    border-radius: var(--radius-lg);
  }

  .sitemap-info {
    background: var(--success-subtle);
    border: none;
    box-shadow: var(--neu-raised-sm);
    color: var(--success);
    padding: 10px 16px;
    border-radius: var(--radius-lg);
    font-size: 0.9rem;
  }
</style>
